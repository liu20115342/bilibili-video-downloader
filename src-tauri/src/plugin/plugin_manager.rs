use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use eyre::eyre;
use parking_lot::RwLock;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tracing::instrument;

use crate::{
    events::PluginEvent,
    extensions::EyreReportToMessage,
    types::plugin_info::{PluginDescriptorInfo, PluginInfo, PluginMetadata, PluginRuntimeStatus},
};

use super::{
    hook_context::HookContext, host_api, plugin_executor, plugin_loader,
    plugin_types::PluginRuntime,
};

pub struct PluginManager {
    app: AppHandle,
    infos: RwLock<HashMap<String, PluginInfo>>,
    runtimes: RwLock<Vec<PluginRuntime>>,
}

impl PluginManager {
    #[instrument(level = "error", skip_all)]
    pub fn new(app: &AppHandle) -> eyre::Result<PluginManager> {
        host_api::init(app);

        let app_data_dir = app.path().app_data_dir()?;
        let plugin_json_path = app_data_dir.join("plugin.json");

        let mut infos = HashMap::new();
        if plugin_json_path.exists() {
            let json_string = std::fs::read_to_string(&plugin_json_path)?;

            let metadata_map: HashMap<String, PluginMetadata> =
                serde_json::from_str(&json_string).unwrap_or_default();

            for (plugin_path, metadata) in metadata_map {
                let status = PluginRuntimeStatus::Unknown;
                let info = PluginInfo::from_metadata(metadata, status);
                infos.insert(plugin_path, info);
            }
        }

        let mut runtimes = Vec::new();
        for info in infos.values_mut() {
            if !info.enabled {
                info.runtime_status = PluginRuntimeStatus::Disabled;
                continue;
            }

            match plugin_loader::load_plugin_from_path(&info.path, info.priority, true) {
                Ok(runtime) => {
                    tracing::info!(
                        "插件加载成功: plugin_name={}, plugin_path={}",
                        runtime.display_name(),
                        runtime.plugin_path.display()
                    );

                    info.runtime_status = PluginRuntimeStatus::Loaded;
                    info.descriptor = PluginDescriptorInfo::from_descriptor(&runtime.descriptor);

                    insert_runtime_by_priority(&mut runtimes, runtime);
                }
                Err(err) => {
                    let err_title = "某个插件加载失败，已跳过";
                    let message = err.to_message();
                    tracing::error!(err_title, message);

                    info.runtime_status = PluginRuntimeStatus::LoadFailed;
                }
            }
        }

        let plugin_manager = Self {
            app: app.clone(),
            infos: RwLock::new(infos),
            runtimes: RwLock::new(runtimes),
        };

        plugin_manager.save_metadata()?;

        Ok(plugin_manager)
    }

    #[instrument(level = "error", skip_all, fields(plugin_path = plugin_path))]
    pub fn add_plugin(&self, plugin_path: &str) -> eyre::Result<()> {
        let runtime = plugin_loader::load_plugin_from_path(&PathBuf::from(plugin_path), 0, true)?;

        let plugin_info = {
            let mut infos = self.infos.write();
            if infos.contains_key(plugin_path) {
                return Err(eyre!("插件已存在: {plugin_path}"));
            }
            let status = PluginRuntimeStatus::Loaded;
            let metadata = PluginMetadata::from_plugin_runtime(&runtime);
            let info = PluginInfo::from_metadata(metadata, status);
            infos.insert(plugin_path.to_string(), info.clone());
            info
        };

        {
            let mut runtimes = self.runtimes.write();
            insert_runtime_by_priority(&mut runtimes, runtime);
        }

        self.save_metadata()?;
        let _ = PluginEvent::Loaded { plugin_info }.emit(&self.app);

        Ok(())
    }

    #[instrument(level = "error", skip_all, fields(plugin_path = plugin_path))]
    pub fn uninstall_plugin(&self, plugin_path: &str) -> eyre::Result<()> {
        {
            let mut infos = self.infos.write();
            if !infos.contains_key(plugin_path) {
                return Err(eyre!("key中没有插件路径: {plugin_path}"));
            }
            infos.remove(plugin_path);
        }

        {
            let mut runtimes = self.runtimes.write();
            remove_runtime_by_path(&mut runtimes, Path::new(plugin_path));
        }

        let _ = PluginEvent::Uninstall {
            plugin_path: plugin_path.to_string(),
        }
        .emit(&self.app);

        self.save_metadata()?;

        Ok(())
    }

    #[instrument(level = "error", skip_all, fields(plugin_path = plugin_path, enabled = enabled))]
    pub fn set_plugin_enabled(&self, plugin_path: &str, enabled: bool) -> eyre::Result<()> {
        if !enabled {
            let plugin_info = {
                let mut infos = self.infos.write();
                let Some(info) = infos.get_mut(plugin_path) else {
                    return Err(eyre!("key中没有插件路径: {plugin_path}"));
                };
                if info.enabled == enabled {
                    return Ok(());
                }
                info.enabled = false;
                info.runtime_status = PluginRuntimeStatus::Disabled;
                info.clone()
            };

            {
                let mut runtimes = self.runtimes.write();
                remove_runtime_by_path(&mut runtimes, Path::new(plugin_path));
            }

            let _ = PluginEvent::Update { plugin_info }.emit(&self.app);

            self.save_metadata()?;

            return Ok(());
        }

        let (plugin_file_path, priority) = {
            let mut infos = self.infos.write();
            let Some(info) = infos.get_mut(plugin_path) else {
                return Err(eyre!("key中没有插件路径: {plugin_path}"));
            };
            if info.enabled == enabled {
                return Ok(());
            }
            info.enabled = true;
            (info.path.clone(), info.priority)
        };

        let plugin_info =
            match plugin_loader::load_plugin_from_path(&plugin_file_path, priority, true) {
                Ok(runtime) => {
                    {
                        let mut runtimes = self.runtimes.write();
                        remove_runtime_by_path(&mut runtimes, &plugin_file_path);
                        insert_runtime_by_priority(&mut runtimes, runtime.clone());
                    }

                    let mut infos = self.infos.write();
                    let Some(info) = infos.get_mut(plugin_path) else {
                        return Err(eyre!("key中没有插件路径: {plugin_path}"));
                    };
                    info.runtime_status = PluginRuntimeStatus::Loaded;
                    info.descriptor = PluginDescriptorInfo::from_descriptor(&runtime.descriptor);
                    info.clone()
                }
                Err(err) => {
                    let err_title = "启用插件时加载失败";
                    let message = err.to_message();
                    tracing::error!(err_title, message);

                    {
                        let mut runtimes = self.runtimes.write();
                        remove_runtime_by_path(&mut runtimes, &plugin_file_path);
                    }

                    let mut infos = self.infos.write();
                    let Some(info) = infos.get_mut(plugin_path) else {
                        return Err(eyre!("key中没有插件路径: {plugin_path}"));
                    };
                    info.runtime_status = PluginRuntimeStatus::LoadFailed;
                    info.clone()
                }
            };

        let _ = PluginEvent::Update { plugin_info }.emit(&self.app);

        self.save_metadata()?;

        Ok(())
    }

    #[instrument(
        level = "error",
        skip_all,
        fields(plugin_path = plugin_path, priority = priority)
    )]
    pub fn set_plugin_priority(&self, plugin_path: &str, priority: i32) -> eyre::Result<()> {
        let plugin_info = {
            let mut infos = self.infos.write();
            let Some(info) = infos.get_mut(plugin_path) else {
                return Err(eyre!("key中没有插件路径: {plugin_path}"));
            };
            if info.priority == priority {
                return Ok(());
            }
            info.priority = priority;
            info.clone()
        };

        {
            let mut runtimes = self.runtimes.write();
            if let Some(mut runtime) = remove_runtime_by_path(&mut runtimes, Path::new(plugin_path))
            {
                runtime.priority = priority;
                insert_runtime_by_priority(&mut runtimes, runtime);
            }
        }

        let _ = PluginEvent::Update { plugin_info }.emit(&self.app);

        self.save_metadata()?;

        Ok(())
    }

    pub fn get_plugin_infos(&self) -> Vec<PluginInfo> {
        self.infos.read().values().cloned().collect()
    }

    #[instrument(level = "error", skip_all)]
    pub async fn run_hook(&self, mut context: HookContext<'_>) -> eyre::Result<()> {
        let hook_point = context.hook_point();
        let runtimes = self.runtimes.read().clone();
        if runtimes.is_empty() {
            return Ok(());
        }

        let app_version = self.app.package_info().version.to_string();
        let is_audio_zone = context.is_audio_zone();

        for runtime in &runtimes {
            if !runtime.enabled || !runtime.should_run_hook(hook_point) {
                continue;
            }

            let input = context.to_input(&app_version)?;
            let output = match plugin_executor::execute_hook(runtime, &input).await {
                Ok(output) => output,
                Err(err) => {
                    match hook_exec_error_action(
                        is_audio_zone,
                        &err,
                        runtime.descriptor.failure_policy,
                    ) {
                        HookExecErrorAction::SkipLegacyAudioPlugin => {
                            tracing::warn!(
                                plugin_name = runtime.display_name(),
                                "旧版插件不支持 EpisodeType::Audio 反序列化，已跳过该插件以保证音频下载任务正常执行: {err:#}"
                            );
                            continue;
                        }
                        HookExecErrorAction::ContinueFailOpen => {
                            let err_title = "插件执行出错，按照 FailOpen 继续其他任务";
                            let message = err.to_message();
                            tracing::error!(err_title, message);
                            continue;
                        }
                        HookExecErrorAction::AbortFailClosed => {
                            let err = err.wrap_err("插件执行出错，按照 FailClosed 中断任务");
                            return Err(err);
                        }
                    }
                }
            };

            if let Err(err) = context.apply_output(output) {
                match runtime.descriptor.failure_policy {
                    bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy::FailOpen => {
                        let err_title = "插件输出无效，按照 FailOpen 继续其他任务";
                        let message = err.to_message();
                        tracing::error!(err_title, message);
                    }
                    bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy::FailClosed => {
                        let err = err.wrap_err("插件输出无效，按照 FailClosed 中断任务");
                        return Err(err);
                    }
                }
            }
        }

        Ok(())
    }

    #[instrument(level = "error", skip_all)]
    fn save_metadata(&self) -> eyre::Result<()> {
        let app_data_dir = self.app.path().app_data_dir()?;
        let plugin_json_path = app_data_dir.join("plugin.json");

        let metadata_by_path: HashMap<String, PluginMetadata> = self
            .infos
            .read()
            .clone()
            .into_iter()
            .map(|(plugin_path, info)| (plugin_path, info.into_metadata()))
            .collect();
        let json_string = serde_json::to_string_pretty(&metadata_by_path)?;

        std::fs::write(plugin_json_path, json_string)?;

        Ok(())
    }
}

fn insert_runtime_by_priority(runtimes: &mut Vec<PluginRuntime>, runtime: PluginRuntime) {
    let insert_idx = runtimes
        .iter()
        .position(|existing| existing.priority < runtime.priority)
        .unwrap_or(runtimes.len());
    runtimes.insert(insert_idx, runtime);
}

fn remove_runtime_by_path(
    runtimes: &mut Vec<PluginRuntime>,
    plugin_path: &Path,
) -> Option<PluginRuntime> {
    let remove_idx = runtimes
        .iter()
        .position(|runtime| runtime.plugin_path == plugin_path)?;
    Some(runtimes.remove(remove_idx))
}

/// Detects deserialization errors returned by legacy V1 plugin dylibs compiled before
/// `EpisodeTypeV1::Audio` was added (`rc=2` / `解析 hook 输入失败` / `unknown variant `Audio``).
/// Only this specific incompatibility is skipped; every other rc=2 parse failure follows
/// the plugin's own FailOpen / FailClosed policy.
pub(crate) fn is_legacy_audio_plugin_incompat_error(err: &eyre::Report) -> bool {
    let msg = format!("{err:#}");
    let is_input_parse_rc2 = msg.contains("code=2") && msg.contains("解析 hook 输入失败");
    // Match the rejected variant itself. A bare `Audio` substring would also hit
    // `AudioOnly` and expected-lists such as `Normal`, `Bangumi`, `Cheese`, `Audio`.
    let is_unknown_audio_variant =
        msg.contains("unknown variant `Audio`") || msg.contains("unknown variant 'Audio'");
    is_input_parse_rc2 && is_unknown_audio_variant
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HookExecErrorAction {
    SkipLegacyAudioPlugin,
    ContinueFailOpen,
    AbortFailClosed,
}

pub(crate) fn hook_exec_error_action(
    is_audio_zone: bool,
    err: &eyre::Report,
    policy: bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy,
) -> HookExecErrorAction {
    if is_audio_zone && is_legacy_audio_plugin_incompat_error(err) {
        return HookExecErrorAction::SkipLegacyAudioPlugin;
    }
    match policy {
        bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy::FailOpen => {
            HookExecErrorAction::ContinueFailOpen
        }
        bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy::FailClosed => {
            HookExecErrorAction::AbortFailClosed
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    #[allow(dead_code)]
    enum LegacyEpisodeTypeV1 {
        Normal,
        Bangumi,
        Cheese,
    }

    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct LegacyProgressStub {
        episode_type: LegacyEpisodeTypeV1,
    }

    #[test]
    fn detects_legacy_dylib_deserialization_failure_on_episode_type_audio() {
        let json = serde_json::json!({ "episode_type": "Audio" });
        let serde_err = serde_json::from_value::<LegacyProgressStub>(json)
            .err()
            .expect("legacy enum must reject Audio variant");

        let simulated_dylib_err =
            eyre!("插件返回错误码: code=2, detail=解析 hook 输入失败: {serde_err}");
        assert!(is_legacy_audio_plugin_incompat_error(&simulated_dylib_err));

        // Genuine plugin business failure (rc=3) should NOT be masked as legacy incompatibility
        let business_err = eyre!("插件返回错误码: code=3, detail=custom plugin failure");
        assert!(!is_legacy_audio_plugin_incompat_error(&business_err));
    }

    #[test]
    fn rc2_parse_failure_without_unknown_audio_variant_follows_plugin_failure_policy() {
        // A new plugin that fails to parse hook input for reasons other than EpisodeType::Audio
        // must NOT be skipped as a legacy plugin.
        let other_parse_err =
            eyre!("插件返回错误码: code=2, detail=解析 hook 输入失败: missing field `hook_point`");
        assert!(!is_legacy_audio_plugin_incompat_error(&other_parse_err));

        let unknown_other_variant = eyre!(
            "插件返回错误码: code=2, detail=解析 hook 输入失败: unknown variant `Foo`, expected one of `Normal`, `Bangumi`, `Cheese`"
        );
        assert!(!is_legacy_audio_plugin_incompat_error(
            &unknown_other_variant
        ));

        // `unknown variant` without `Audio` is not the legacy Audio incompatibility.
        let unknown_without_audio =
            eyre!("插件返回错误码: code=2, detail=解析 hook 输入失败: unknown variant `Bar`");
        assert!(!is_legacy_audio_plugin_incompat_error(
            &unknown_without_audio
        ));
    }

    #[test]
    fn unknown_variant_audio_is_skipped_as_legacy() {
        let err = eyre!(
            "插件返回错误码: code=2, detail=解析 hook 输入失败: unknown variant `Audio`, expected one of `Normal`, `Bangumi`, `Cheese`"
        );
        assert!(is_legacy_audio_plugin_incompat_error(&err));
        assert_eq!(
            hook_exec_error_action(
                true,
                &err,
                bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy::FailClosed
            ),
            HookExecErrorAction::SkipLegacyAudioPlugin
        );

        let single_quote_err = eyre!(
            "插件返回错误码: code=2, detail=解析 hook 输入失败: unknown variant 'Audio', expected one of `Normal`, `Bangumi`, `Cheese`"
        );
        assert!(is_legacy_audio_plugin_incompat_error(&single_quote_err));
    }

    #[test]
    fn unknown_variant_foo_with_audio_in_expected_list_fail_closed_blocks_task() {
        let err = eyre!(
            "插件返回错误码: code=2, detail=解析 hook 输入失败: unknown variant `Foo`, expected one of `Normal`, `Bangumi`, `Cheese`, `Audio`"
        );
        assert!(!is_legacy_audio_plugin_incompat_error(&err));
        assert_eq!(
            hook_exec_error_action(
                true,
                &err,
                bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy::FailClosed
            ),
            HookExecErrorAction::AbortFailClosed
        );
    }

    #[test]
    fn unknown_variant_audio_only_is_not_skipped_as_legacy() {
        let err = eyre!(
            "插件返回错误码: code=2, detail=解析 hook 输入失败: unknown variant `AudioOnly`, expected one of `Normal`, `Bangumi`, `Cheese`, `Audio`"
        );
        assert!(!is_legacy_audio_plugin_incompat_error(&err));
        assert_eq!(
            hook_exec_error_action(
                true,
                &err,
                bilibili_video_downloader_plugin_api::v1::PluginFailurePolicy::FailClosed
            ),
            HookExecErrorAction::AbortFailClosed
        );
    }
}
