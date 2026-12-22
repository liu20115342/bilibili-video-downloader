use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tracing::instrument;

use crate::{
    danmaku_xml_to_ass::canvas::CanvasConfig,
    types::{audio_quality::AudioQuality, codec_type::CodecType, video_quality::VideoQuality},
};

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
#[allow(clippy::struct_field_names)]
pub struct Config {
    pub download_dir: PathBuf,
    pub enable_file_logger: bool,
    pub sessdata: String,
    pub video_quality_priority: Vec<VideoQuality>,
    pub codec_type_priority: Vec<CodecType>,
    pub audio_quality_priority: Vec<AudioQuality>,
    pub download_video: bool,
    pub download_audio: bool,
    pub download_mode: DownloadMode,
    pub audio_output_format: AudioOutputFormat,
    pub audio_mp3_bitrate: AudioBitrate,
    pub audio_embed_metadata: bool,
    pub audio_embed_cover: bool,
    pub download_lyric: bool,
    pub audio_only_extra: AudioOnlyExtraConfig,
    pub auto_merge: bool,
    pub embed_chapter: bool,
    pub embed_skip: bool,
    pub download_xml_danmaku: bool,
    pub download_ass_danmaku: bool,
    pub download_json_danmaku: bool,
    pub download_subtitle: bool,
    pub download_cover: bool,
    pub download_nfo: bool,
    pub download_json: bool,
    pub dir_fmt: String,
    pub dir_fmt_for_part: String,
    pub time_fmt: String,
    pub proxy_mode: ProxyMode,
    pub proxy_host: String,
    pub proxy_port: u16,
    pub task_concurrency: usize,
    pub task_download_interval_sec: u64,
    pub chunk_concurrency: usize,
    pub chunk_download_interval_sec: u64,
    pub danmaku_config: CanvasConfig,
    pub file_exist_action: FileExistAction,
    pub auto_start_download_task: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config::default_with_dir(Path::new(""))
    }
}

impl Config {
    #[instrument(level = "error", skip_all)]
    pub fn new(app: &AppHandle) -> eyre::Result<Config> {
        let app_data_dir = app.path().app_data_dir()?;
        let config_path = app_data_dir.join("config.json");

        let config = if config_path.exists() {
            let config_string = std::fs::read_to_string(config_path)?;
            Config::from_json_str(&config_string, &app_data_dir)
        } else {
            Config::default_with_dir(&app_data_dir)
        };
        config.save(app)?;
        Ok(config)
    }

    pub fn from_json_str(config_string: &str, app_data_dir: &Path) -> Config {
        let has_download_mode = serde_json::from_str::<serde_json::Value>(config_string)
            .ok()
            .and_then(|value| {
                value
                    .as_object()
                    .and_then(|map| map.get("download_mode"))
                    .map(|mode| !mode.is_null())
            })
            .unwrap_or(false);

        let mut config = Config::merge_config(config_string, app_data_dir);

        if !has_download_mode {
            config.download_mode =
                DownloadMode::from_legacy_booleans(config.download_video, config.download_audio);
        }
        config.sync_legacy_download_flags();
        config
    }

    pub fn sync_legacy_download_flags(&mut self) {
        let (download_video, download_audio) = self.download_mode.to_legacy_booleans();
        self.download_video = download_video;
        self.download_audio = download_audio;
    }

    /// Normalize a config payload on save: `download_mode` is the single source of truth
    /// and legacy `download_video`/`download_audio` booleans are strictly derived from it.
    pub fn apply_save_normalization(&mut self) {
        self.sync_legacy_download_flags();
    }

    #[instrument(level = "error", skip_all)]
    pub fn save(&self, app: &AppHandle) -> eyre::Result<()> {
        let app_data_dir = app.path().app_data_dir()?;
        let config_path = app_data_dir.join("config.json");
        let config_string = serde_json::to_string_pretty(self)?;
        std::fs::write(config_path, config_string)?;
        Ok(())
    }

    fn merge_config(config_string: &str, app_data_dir: &Path) -> Config {
        let Ok(mut json_value) = serde_json::from_str::<serde_json::Value>(config_string) else {
            return Config::default_with_dir(app_data_dir);
        };
        let serde_json::Value::Object(ref mut map) = json_value else {
            return Config::default_with_dir(app_data_dir);
        };
        let Ok(default_config_value) = serde_json::to_value(Config::default_with_dir(app_data_dir))
        else {
            return Config::default_with_dir(app_data_dir);
        };
        let serde_json::Value::Object(default_map) = default_config_value else {
            return Config::default_with_dir(app_data_dir);
        };
        fill_missing_or_null_defaults(map, default_map);
        let Ok(config) = serde_json::from_value(json_value) else {
            return Config::default_with_dir(app_data_dir);
        };
        config
    }

    fn default_with_dir(app_data_dir: &Path) -> Config {
        const DEFAULT_FMT_FOR_PART: &str =
            "{collection_title}/{episode_title}/{episode_title}-P{part_order} {part_title}";
        let default_video_quality_priority = vec![
            VideoQuality::Video8K,
            VideoQuality::VideoDolby,
            VideoQuality::VideoHDR,
            VideoQuality::Video4K,
            VideoQuality::Video1080P60,
            VideoQuality::Video1080PPlus,
            VideoQuality::Video1080P,
            VideoQuality::VideoAiRepair,
            VideoQuality::Video720P60,
            VideoQuality::Video720P,
            VideoQuality::Video480P,
            VideoQuality::Video360P,
            VideoQuality::Video240P,
        ];
        let default_audio_quality_priority = vec![
            AudioQuality::AudioHiRes,
            AudioQuality::AudioDolby,
            AudioQuality::Audio192K,
            AudioQuality::Audio132K,
            AudioQuality::Audio64K,
        ];

        Config {
            download_dir: app_data_dir.join("视频下载"),
            enable_file_logger: true,
            sessdata: String::new(),
            video_quality_priority: default_video_quality_priority,
            codec_type_priority: vec![CodecType::AVC, CodecType::HEVC, CodecType::AV1],
            audio_quality_priority: default_audio_quality_priority,
            download_video: true,
            download_audio: true,
            download_mode: DownloadMode::VideoAndAudio,
            audio_output_format: AudioOutputFormat::Mp3,
            audio_mp3_bitrate: AudioBitrate::K320,
            audio_embed_metadata: true,
            audio_embed_cover: true,
            download_lyric: true,
            audio_only_extra: AudioOnlyExtraConfig::default(),
            auto_merge: true,
            embed_chapter: true,
            embed_skip: true,
            download_xml_danmaku: true,
            download_ass_danmaku: true,
            download_json_danmaku: true,
            download_subtitle: true,
            download_cover: true,
            download_nfo: true,
            download_json: true,
            dir_fmt: "{collection_title}/{episode_title}".to_string(),
            dir_fmt_for_part: DEFAULT_FMT_FOR_PART.to_string(),
            time_fmt: "%Y-%m-%d_%H-%M-%S".to_string(),
            proxy_mode: ProxyMode::NoProxy,
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: 7890,
            task_concurrency: 3,
            task_download_interval_sec: 0,
            chunk_concurrency: 16,
            chunk_download_interval_sec: 0,
            danmaku_config: CanvasConfig::default(),
            file_exist_action: FileExistAction::Overwrite,
            auto_start_download_task: true,
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub enum ProxyMode {
    #[default]
    NoProxy,
    System,
    Custom,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub enum FileExistAction {
    #[default]
    Overwrite,
    Skip,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DownloadMode {
    #[default]
    VideoAndAudio,
    VideoOnly,
    AudioOnly,
}

impl DownloadMode {
    pub fn from_legacy_booleans(download_video: bool, download_audio: bool) -> Self {
        match (download_video, download_audio) {
            (false, true) => Self::AudioOnly,
            (true, false) => Self::VideoOnly,
            (true, true) | (false, false) => Self::VideoAndAudio,
        }
    }

    pub fn to_legacy_booleans(self) -> (bool, bool) {
        match self {
            Self::VideoAndAudio => (true, true),
            Self::VideoOnly => (true, false),
            Self::AudioOnly => (false, true),
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum AudioOutputFormat {
    Original,
    #[default]
    Mp3,
    Flac,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum AudioBitrate {
    K128,
    K192,
    #[default]
    K320,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
#[allow(clippy::struct_field_names)]
pub struct AudioOnlyExtraConfig {
    pub download_xml_danmaku: bool,
    pub download_ass_danmaku: bool,
    pub download_json_danmaku: bool,
    pub download_subtitle: bool,
    pub download_cover: bool,
    pub download_nfo: bool,
    pub download_json: bool,
}

fn fill_missing_or_null_defaults(
    target: &mut serde_json::Map<String, serde_json::Value>,
    defaults: serde_json::Map<String, serde_json::Value>,
) {
    for (key, default_value) in defaults {
        match target.get_mut(&key) {
            None => {
                target.insert(key, default_value);
            }
            Some(existing) if existing.is_null() && !default_value.is_null() => {
                *existing = default_value;
            }
            Some(serde_json::Value::Object(existing_obj)) => {
                if let serde_json::Value::Object(default_obj) = default_value {
                    fill_missing_or_null_defaults(existing_obj, default_obj);
                }
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_config_json(download_video: bool, download_audio: bool, sessdata: &str) -> String {
        serde_json::json!({
            "download_dir": "/tmp/videos",
            "enable_file_logger": true,
            "sessdata": sessdata,
            "video_quality_priority": ["1080P"],
            "codec_type_priority": ["AVC"],
            "audio_quality_priority": ["192K"],
            "download_video": download_video,
            "download_audio": download_audio,
            "auto_merge": true,
            "embed_chapter": true,
            "embed_skip": true,
            "download_xml_danmaku": true,
            "download_ass_danmaku": true,
            "download_json_danmaku": true,
            "download_subtitle": true,
            "download_cover": true,
            "download_nfo": true,
            "download_json": true,
            "dir_fmt": "{collection_title}/{episode_title}",
            "dir_fmt_for_part": "{collection_title}/{episode_title}/{episode_title}-P{part_order} {part_title}",
            "time_fmt": "%Y-%m-%d_%H-%M-%S",
            "proxy_mode": "NoProxy",
            "proxy_host": "127.0.0.1",
            "proxy_port": 7890,
            "task_concurrency": 3,
            "task_download_interval_sec": 0,
            "chunk_concurrency": 16,
            "chunk_download_interval_sec": 0,
            "danmaku_config": CanvasConfig::default(),
            "file_exist_action": "Overwrite",
            "auto_start_download_task": true
        })
        .to_string()
    }

    #[test]
    fn legacy_config_video_and_audio_preserves_sessdata_and_applies_audio_defaults() {
        let json = legacy_config_json(true, true, "legacy-sessdata-123");
        let config = Config::from_json_str(&json, Path::new("/tmp/app_data"));

        assert_eq!(config.sessdata, "legacy-sessdata-123");
        assert_eq!(config.download_mode, DownloadMode::VideoAndAudio);
        assert!(config.download_video);
        assert!(config.download_audio);
        assert_eq!(config.audio_output_format, AudioOutputFormat::Mp3);
        assert_eq!(config.audio_mp3_bitrate, AudioBitrate::K320);
        assert!(config.audio_embed_metadata);
        assert!(config.audio_embed_cover);
        assert!(config.download_lyric);
        assert_eq!(config.audio_only_extra, AudioOnlyExtraConfig::default());
        assert!(!config.audio_only_extra.download_xml_danmaku);
        assert!(!config.audio_only_extra.download_ass_danmaku);
        assert!(!config.audio_only_extra.download_json_danmaku);
        assert!(!config.audio_only_extra.download_subtitle);
        assert!(!config.audio_only_extra.download_cover);
        assert!(!config.audio_only_extra.download_nfo);
        assert!(!config.audio_only_extra.download_json);
    }

    #[test]
    fn legacy_config_audio_only_infers_download_mode_and_preserves_sessdata() {
        let json = legacy_config_json(false, true, "audio-only-sessdata");
        let config = Config::from_json_str(&json, Path::new("/tmp/app_data"));

        assert_eq!(config.sessdata, "audio-only-sessdata");
        assert_eq!(config.download_mode, DownloadMode::AudioOnly);
        assert!(!config.download_video);
        assert!(config.download_audio);
        assert_eq!(config.audio_output_format, AudioOutputFormat::Mp3);
        assert_eq!(config.audio_mp3_bitrate, AudioBitrate::K320);
        assert!(config.audio_embed_metadata);
        assert!(config.audio_embed_cover);
        assert!(config.download_lyric);
        assert_eq!(config.audio_only_extra, AudioOnlyExtraConfig::default());

        // Also verify direct serde_json deserialization without download_lyric defaults to true
        let direct: Config = serde_json::from_str("{}").expect("empty json should use Config::default");
        assert!(direct.download_lyric);
    }

    #[test]
    fn legacy_config_missing_older_fields_merges_and_infers_mode() {
        let partial_json = serde_json::json!({
            "sessdata": "partial-sessdata",
            "download_video": false,
            "download_audio": true
        })
        .to_string();

        let config = Config::from_json_str(&partial_json, Path::new("/tmp/app_data"));

        assert_eq!(config.sessdata, "partial-sessdata");
        assert_eq!(config.download_dir, PathBuf::from("/tmp/app_data/视频下载"));
        assert_eq!(config.download_mode, DownloadMode::AudioOnly);
        assert!(!config.download_video);
        assert!(config.download_audio);
        assert_eq!(config.audio_output_format, AudioOutputFormat::Mp3);
        assert_eq!(config.audio_mp3_bitrate, AudioBitrate::K320);
        assert!(config.audio_embed_metadata);
        assert!(config.audio_embed_cover);
        assert!(config.download_lyric);
        assert_eq!(config.audio_only_extra, AudioOnlyExtraConfig::default());

        // Also verify direct serde_json deserialization without download_lyric defaults to true
        let direct: Config = serde_json::from_str("{}").expect("empty json should use Config::default");
        assert!(direct.download_lyric);
    }

    #[test]
    fn consecutive_save_config_calls_do_not_rollback_download_mode_on_stale_booleans() {
        let mut persisted = Config::default_with_dir(Path::new("/tmp/app_data"));

        // Save 1: client switches to AudioOnly while still carrying stale download_video=true, download_audio=true
        let mut first_save = persisted.clone();
        first_save.download_mode = DownloadMode::AudioOnly;
        first_save.download_video = true;
        first_save.download_audio = true;
        first_save.apply_save_normalization();
        persisted = first_save;

        assert_eq!(persisted.download_mode, DownloadMode::AudioOnly);
        assert!(!persisted.download_video);
        assert!(persisted.download_audio);

        // Save 2: client changes an unrelated field (e.g. task_concurrency) while still sending stale booleans
        let mut second_save = persisted.clone();
        second_save.task_concurrency = 5;
        second_save.download_video = true;
        second_save.download_audio = true;
        second_save.apply_save_normalization();
        persisted = second_save;

        assert_eq!(persisted.task_concurrency, 5);
        assert_eq!(
            persisted.download_mode,
            DownloadMode::AudioOnly,
            "download_mode must remain AudioOnly and never silently roll back"
        );
        assert!(!persisted.download_video);
        assert!(persisted.download_audio);
    }

    #[test]
    fn config_with_null_download_mode_and_audio_fields_preserves_sessdata() {
        let json = serde_json::json!({
            "sessdata": "keep-sessdata-on-null",
            "download_video": false,
            "download_audio": true,
            "download_mode": null,
            "audio_output_format": null,
            "audio_mp3_bitrate": null,
            "audio_embed_metadata": null,
            "audio_embed_cover": null,
            "audio_only_extra": {
                "download_cover": null,
                "download_subtitle": true
            }
        })
        .to_string();

        let config = Config::from_json_str(&json, Path::new("/tmp/app_data"));

        assert_eq!(config.sessdata, "keep-sessdata-on-null");
        assert_eq!(config.download_mode, DownloadMode::AudioOnly);
        assert!(!config.download_video);
        assert!(config.download_audio);
        assert_eq!(config.audio_output_format, AudioOutputFormat::Mp3);
        assert_eq!(config.audio_mp3_bitrate, AudioBitrate::K320);
        assert!(config.audio_embed_metadata);
        assert!(config.audio_embed_cover);
        assert!(!config.audio_only_extra.download_cover);
        assert!(config.audio_only_extra.download_subtitle);
    }
}
