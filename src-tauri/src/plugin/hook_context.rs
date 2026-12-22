use bilibili_video_downloader_plugin_api::v1::{
    AfterPreparePayloadV1, BeforeVideoProcessPayloadV1, DownloadProgressV1, HookInputV1,
    HookOutputV1, HookPayloadV1, HookPointV1, HookReadonlyMetaV1, OnCompletedPayloadV1,
};
use eyre::{WrapErr, eyre};
use serde::{Serialize, de::DeserializeOwned};

use crate::downloader::{download_progress::DownloadProgress, episode_type::EpisodeType};

pub struct BeforeVideoProcessContext<'a> {
    progress: &'a mut DownloadProgress,
}

impl<'a> BeforeVideoProcessContext<'a> {
    pub fn new(progress: &'a mut DownloadProgress) -> Self {
        Self { progress }
    }

    fn to_payload(&self) -> eyre::Result<BeforeVideoProcessPayloadV1> {
        Ok(BeforeVideoProcessPayloadV1 {
            progress: host_to_api_progress(self.progress)?,
        })
    }

    fn apply_payload(&mut self, payload: BeforeVideoProcessPayloadV1) -> eyre::Result<()> {
        validate_task_id_unchanged(self.progress, &payload.progress)?;

        *self.progress = merge_api_progress_into_host(self.progress, payload.progress)?;

        Ok(())
    }
}

pub struct OnCompletedContext<'a> {
    progress: &'a mut DownloadProgress,
}

impl<'a> OnCompletedContext<'a> {
    pub fn new(progress: &'a mut DownloadProgress) -> Self {
        Self { progress }
    }

    fn to_payload(&self) -> eyre::Result<OnCompletedPayloadV1> {
        Ok(OnCompletedPayloadV1 {
            progress: host_to_api_progress(self.progress)?,
        })
    }

    fn apply_payload(&mut self, payload: OnCompletedPayloadV1) -> eyre::Result<()> {
        validate_task_id_unchanged(self.progress, &payload.progress)?;

        *self.progress = merge_api_progress_into_host(self.progress, payload.progress)?;

        Ok(())
    }
}

pub struct AfterPrepareContext<'a> {
    progress: &'a mut DownloadProgress,
}

impl<'a> AfterPrepareContext<'a> {
    pub fn new(progress: &'a mut DownloadProgress) -> Self {
        Self { progress }
    }

    fn to_payload(&self) -> eyre::Result<AfterPreparePayloadV1> {
        Ok(AfterPreparePayloadV1 {
            progress: host_to_api_progress(self.progress)?,
        })
    }

    fn apply_payload(&mut self, payload: AfterPreparePayloadV1) -> eyre::Result<()> {
        validate_task_id_unchanged(self.progress, &payload.progress)?;

        *self.progress = merge_api_progress_into_host(self.progress, payload.progress)?;

        Ok(())
    }
}

pub enum HookContext<'a> {
    BeforeVideoProcess(BeforeVideoProcessContext<'a>),
    AfterPrepare(AfterPrepareContext<'a>),
    OnCompleted(OnCompletedContext<'a>),
}

impl HookContext<'_> {
    pub fn is_audio_zone(&self) -> bool {
        let episode_type = match self {
            HookContext::BeforeVideoProcess(ctx) => ctx.progress.episode_type,
            HookContext::AfterPrepare(ctx) => ctx.progress.episode_type,
            HookContext::OnCompleted(ctx) => ctx.progress.episode_type,
        };
        episode_type == EpisodeType::Audio
    }

    pub fn hook_point(&self) -> HookPointV1 {
        match self {
            HookContext::BeforeVideoProcess(_) => HookPointV1::BeforeVideoProcess,
            HookContext::AfterPrepare(_) => HookPointV1::AfterPrepare,
            HookContext::OnCompleted(_) => HookPointV1::OnCompleted,
        }
    }

    pub fn to_input(&self, app_version: &str) -> eyre::Result<HookInputV1> {
        let hook_point = self.hook_point();
        let payload = match self {
            HookContext::BeforeVideoProcess(context) => {
                HookPayloadV1::BeforeVideoProcess(context.to_payload()?)
            }
            HookContext::AfterPrepare(context) => {
                HookPayloadV1::AfterPrepare(context.to_payload()?)
            }
            HookContext::OnCompleted(context) => HookPayloadV1::OnCompleted(context.to_payload()?),
        };

        let input = HookInputV1 {
            hook_point,
            payload,
            readonly_meta: HookReadonlyMetaV1 {
                app_version: app_version.to_string(),
                os: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
                process_id: std::process::id(),
            },
        };

        Ok(input)
    }

    pub fn apply_output(&mut self, output: HookOutputV1) -> eyre::Result<()> {
        let context_hook_point = self.hook_point();
        match (self, output.payload) {
            (
                HookContext::BeforeVideoProcess(context),
                HookPayloadV1::BeforeVideoProcess(payload),
            ) => context.apply_payload(payload),

            (HookContext::AfterPrepare(context), HookPayloadV1::AfterPrepare(payload)) => {
                context.apply_payload(payload)
            }

            (HookContext::OnCompleted(context), HookPayloadV1::OnCompleted(payload)) => {
                context.apply_payload(payload)
            }

            (_, payload) => Err(eyre!(
                "hook_point 与 payload 不匹配: hook_point={context_hook_point:?}, payload={payload:?}"
            )),
        }
    }
}

fn validate_task_id_unchanged(
    current_progress: &DownloadProgress,
    next_progress: &DownloadProgressV1,
) -> eyre::Result<()> {
    if current_progress.task_id != next_progress.task_id {
        return Err(eyre!("task_id 不可修改"));
    }
    Ok(())
}

fn host_to_api_progress(progress: &DownloadProgress) -> eyre::Result<DownloadProgressV1> {
    convert_via_json(
        progress,
        "序列化宿主 DownloadProgress 失败",
        "反序列化为插件 DownloadProgressV1 失败",
    )
}

fn merge_api_progress_into_host(
    current_progress: &DownloadProgress,
    plugin_progress: DownloadProgressV1,
) -> eyre::Result<DownloadProgress> {
    let patch_value =
        serde_json::to_value(plugin_progress).wrap_err("序列化插件 DownloadProgressV1 失败")?;
    merge_progress_json(current_progress, patch_value)
}

fn merge_progress_json(
    current_progress: &DownloadProgress,
    patch_value: serde_json::Value,
) -> eyre::Result<DownloadProgress> {
    let Some(patch_obj) = patch_value.as_object() else {
        return Err(eyre!("插件返回的 DownloadProgress 必须是 JSON 对象"));
    };

    if let Some(patch_task_id_val) = patch_obj.get("task_id") {
        let Some(patch_task_id) = patch_task_id_val.as_str() else {
            return Err(eyre!("task_id 必须是字符串且不可修改"));
        };
        if patch_task_id != current_progress.task_id {
            return Err(eyre!("task_id 不可修改"));
        }
    }

    let mut host_value =
        serde_json::to_value(current_progress).wrap_err("序列化宿主 DownloadProgress 失败")?;
    merge_json_values(&mut host_value, patch_value);
    serde_json::from_value(host_value).wrap_err("反序列化合并后的宿主 DownloadProgress 失败")
}

fn merge_json_values(target: &mut serde_json::Value, patch: serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(target_map), serde_json::Value::Object(patch_map)) => {
            for (key, patch_val) in patch_map {
                match target_map.get_mut(&key) {
                    Some(existing) => merge_json_values(existing, patch_val),
                    None => {
                        target_map.insert(key, patch_val);
                    }
                }
            }
        }
        (target_slot, patch_val) => {
            *target_slot = patch_val;
        }
    }
}

fn convert_via_json<TSrc, TDst>(
    source: TSrc,
    serialize_err: &str,
    deserialize_err: &str,
) -> eyre::Result<TDst>
where
    TSrc: Serialize,
    TDst: DeserializeOwned,
{
    let value = serde_json::to_value(source).wrap_err_with(|| serialize_err.to_string())?;
    serde_json::from_value(value).wrap_err_with(|| deserialize_err.to_string())
}

#[cfg(test)]
mod tests {
    use crate::{
        config::{AudioBitrate, AudioOutputFormat},
        downloader::tasks::audio_process_task::AudioProcessTask,
        types::{
            audio_quality::AudioQuality, task_fail_reason::TaskFailReason, task_notice::TaskNotice,
        },
    };

    use super::*;

    fn sample_audio_host_progress() -> DownloadProgress {
        let mut progress = DownloadProgress {
            task_id: "task-audio-001".to_string(),
            episode_title: "Original Title".to_string(),
            collection_title: "Collection".to_string(),
            audio_process_task: AudioProcessTask {
                selected: true,
                output_format: AudioOutputFormat::Mp3,
                mp3_bitrate: AudioBitrate::K320,
                embed_metadata: true,
                embed_cover: true,
                actual_output_format: Some(AudioOutputFormat::Mp3),
                output_filename: Some("Original Title.mp3".to_string()),
                skipped: false,
                completed: true,
            },
            fail_reason: Some(TaskFailReason::TranscodeFailed {
                detail: "ffmpeg error".to_string(),
                retained_filename: Some("Original Title.m4a".to_string()),
            }),
            notices: vec![
                TaskNotice::DolbyKeptOriginal,
                TaskNotice::QualityFallback {
                    requested: AudioQuality::AudioHiRes,
                    actual: AudioQuality::Audio192K,
                },
            ],
            fav_title: Some("My Favorites".to_string()),
            ..Default::default()
        };
        progress.audio_task.selected = true;
        progress.audio_task.audio_quality = AudioQuality::Audio192K;
        progress
    }

    #[test]
    fn apply_output_v1_preserves_host_audio_fields_while_applying_v1_mutations() {
        let mut progress = sample_audio_host_progress();
        let expected_audio_process = progress.audio_process_task.clone();
        let expected_fail_reason = progress.fail_reason.clone();
        let expected_notices = progress.notices.clone();
        let expected_fav_title = progress.fav_title.clone();

        let mut context = HookContext::AfterPrepare(AfterPrepareContext::new(&mut progress));
        let input = context
            .to_input("0.2.1")
            .expect("should convert host progress to V1 input");

        let HookPayloadV1::AfterPrepare(mut payload) = input.payload else {
            panic!("expected AfterPrepare payload");
        };
        payload.progress.episode_title = "Plugin Renamed Title".to_string();
        payload.progress.filename = "plugin_filename".to_string();

        context
            .apply_output(HookOutputV1 {
                payload: HookPayloadV1::AfterPrepare(payload),
            })
            .expect("apply_output should succeed");

        assert_eq!(progress.episode_title, "Plugin Renamed Title");
        assert_eq!(progress.filename, "plugin_filename");
        assert_eq!(progress.audio_process_task, expected_audio_process);
        assert_eq!(progress.fail_reason, expected_fail_reason);
        assert_eq!(progress.notices, expected_notices);
        assert_eq!(progress.fav_title, expected_fav_title);
    }

    #[test]
    fn merge_progress_json_preserves_unknown_host_fields_from_v1_payload() {
        let progress = sample_audio_host_progress();
        let v1_patch = serde_json::json!({
            "task_id": "task-audio-001",
            "episode_title": "Patched By Legacy Dylib",
            "audio_task": {
                "skipped": true
            }
        });

        let merged = merge_progress_json(&progress, v1_patch).expect("merge should succeed");

        assert_eq!(merged.episode_title, "Patched By Legacy Dylib");
        assert!(merged.audio_task.skipped);
        assert!(merged.audio_task.selected);
        assert_eq!(merged.audio_task.audio_quality, AudioQuality::Audio192K);
        assert_eq!(merged.audio_process_task, progress.audio_process_task);
        assert_eq!(merged.fail_reason, progress.fail_reason);
        assert_eq!(merged.notices, progress.notices);
        assert_eq!(merged.fav_title, progress.fav_title);
    }

    #[test]
    fn merge_progress_json_rejects_task_id_modification() {
        let progress = sample_audio_host_progress();
        let bad_patch = serde_json::json!({
            "task_id": "tampered-id",
            "episode_title": "Should Fail"
        });

        let err = merge_progress_json(&progress, bad_patch).unwrap_err();
        assert!(err.to_string().contains("task_id 不可修改"));
    }

    #[test]
    fn audio_zone_hook_roundtrip_preserves_lyric_and_audio_zone_fields() {
        use crate::{
            downloader::tasks::lyric_task::LyricTask,
            types::audio_zone_quality::AudioZoneQuality,
        };

        let mut progress = sample_audio_host_progress();
        progress.episode_type = EpisodeType::Audio;
        progress.song_id = Some(15664);
        progress.audio_singer = Some("茶理理".to_string());
        progress.audio_zone_quality = Some(AudioZoneQuality::AudioLossless);
        progress.lyric_task = LyricTask {
            selected: true,
            url: Some("https://i0.hdslb.com/bfs/music/15664.lrc".to_string()),
            no_lyric: false,
            skipped: false,
            completed: false,
        };

        let mut context = HookContext::AfterPrepare(AfterPrepareContext::new(&mut progress));
        assert!(context.is_audio_zone());
        let input = context
            .to_input("0.2.1")
            .expect("Audio zone progress should convert to V1 input");

        let HookPayloadV1::AfterPrepare(mut payload) = input.payload else {
            panic!("expected AfterPrepare payload");
        };
        assert_eq!(
            payload.progress.episode_type,
            bilibili_video_downloader_plugin_api::v1::EpisodeTypeV1::Audio
        );
        payload.progress.filename = "custom_audio_name".to_string();

        context
            .apply_output(HookOutputV1 {
                payload: HookPayloadV1::AfterPrepare(payload),
            })
            .expect("apply_output should succeed for Audio zone task");

        assert_eq!(progress.filename, "custom_audio_name");
        assert_eq!(progress.episode_type, EpisodeType::Audio);
        assert_eq!(progress.song_id, Some(15664));
        assert_eq!(progress.audio_singer.as_deref(), Some("茶理理"));
        assert_eq!(
            progress.audio_zone_quality,
            Some(AudioZoneQuality::AudioLossless)
        );
        assert!(progress.lyric_task.selected);
        assert_eq!(
            progress.lyric_task.url.as_deref(),
            Some("https://i0.hdslb.com/bfs/music/15664.lrc")
        );
    }

    #[test]
    fn merge_progress_json_rejects_non_object_patch_and_non_string_task_id() {
        let progress = sample_audio_host_progress();

        for non_obj in [
            serde_json::Value::Null,
            serde_json::json!(123),
            serde_json::json!("not-an-object"),
            serde_json::json!([]),
            serde_json::json!(true),
        ] {
            let err = merge_progress_json(&progress, non_obj).unwrap_err();
            assert!(err.to_string().contains("必须是 JSON 对象"));
        }

        for bad_task_id in [
            serde_json::json!({ "task_id": null }),
            serde_json::json!({ "task_id": 42 }),
            serde_json::json!({ "task_id": true }),
            serde_json::json!({ "task_id": ["task-audio-001"] }),
            serde_json::json!({ "task_id": {} }),
        ] {
            let err = merge_progress_json(&progress, bad_task_id).unwrap_err();
            assert!(err.to_string().contains("task_id 必须是字符串"));
        }
    }

    #[test]
    fn before_video_process_and_on_completed_hooks_preserve_host_audio_fields() {
        // BeforeVideoProcess
        let mut progress = sample_audio_host_progress();
        let expected_audio = progress.audio_process_task.clone();
        let expected_fail = progress.fail_reason.clone();
        let expected_notices = progress.notices.clone();
        let expected_fav = progress.fav_title.clone();

        {
            let mut ctx =
                HookContext::BeforeVideoProcess(BeforeVideoProcessContext::new(&mut progress));
            let input = ctx.to_input("0.2.1").unwrap();
            let HookPayloadV1::BeforeVideoProcess(mut payload) = input.payload else {
                panic!("expected BeforeVideoProcess payload");
            };
            payload.progress.episode_title = "BeforeVideoProcess Mutated".to_string();
            ctx.apply_output(HookOutputV1 {
                payload: HookPayloadV1::BeforeVideoProcess(payload),
            })
            .unwrap();
        }
        assert_eq!(progress.episode_title, "BeforeVideoProcess Mutated");
        assert_eq!(progress.audio_process_task, expected_audio);
        assert_eq!(progress.fail_reason, expected_fail);
        assert_eq!(progress.notices, expected_notices);
        assert_eq!(progress.fav_title, expected_fav);

        // OnCompleted
        {
            let mut ctx = HookContext::OnCompleted(OnCompletedContext::new(&mut progress));
            let input = ctx.to_input("0.2.1").unwrap();
            let HookPayloadV1::OnCompleted(mut payload) = input.payload else {
                panic!("expected OnCompleted payload");
            };
            payload.progress.collection_title = "OnCompleted Mutated".to_string();
            ctx.apply_output(HookOutputV1 {
                payload: HookPayloadV1::OnCompleted(payload),
            })
            .unwrap();
        }
        assert_eq!(progress.collection_title, "OnCompleted Mutated");
        assert_eq!(progress.audio_process_task, expected_audio);
        assert_eq!(progress.fail_reason, expected_fail);
        assert_eq!(progress.notices, expected_notices);
        assert_eq!(progress.fav_title, expected_fav);
    }
}
