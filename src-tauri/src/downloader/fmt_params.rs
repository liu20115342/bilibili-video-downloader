use std::{collections::HashMap, path::PathBuf};

use eyre::{OptionExt, WrapErr};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tracing::instrument;

use crate::{
    config::Config,
    types::{
        audio_quality::AudioQuality, audio_zone_quality::AudioZoneQuality, codec_type::CodecType,
        video_quality::VideoQuality,
    },
    utils::filename_filter,
};

use super::episode_type::EpisodeType;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FmtParams {
    pub task_id: String,
    pub episode_type: EpisodeType,
    pub aid: i64,
    pub bvid: Option<String>,
    pub cid: i64,
    pub ep_id: Option<i64>,
    pub duration: u64,
    pub pub_ts: i64,
    pub collection_title: String,
    pub episode_title: String,
    pub episode_order: i64,
    pub part_title: Option<String>,
    pub part_order: Option<i64>,
    pub up_name: Option<String>,
    pub up_uid: Option<i64>,
    pub create_ts: u64,
    pub video_quality: VideoQuality,
    pub codec_type: CodecType,
    pub audio_quality: AudioQuality,
    #[serde(default)]
    pub song_id: Option<i64>,
    #[serde(default)]
    pub audio_singer: Option<String>,
    #[serde(default)]
    pub audio_zone_quality: Option<AudioZoneQuality>,
}

impl FmtParams {
    #[instrument(level = "error", skip_all)]
    pub fn get_episode_dir_and_filename(&self, config: &Config) -> eyre::Result<(PathBuf, String)> {
        use strfmt::strfmt;

        let mut json_value =
            serde_json::to_value(self).wrap_err("将FmtParams转为serde_json::Value失败")?;

        let json_map = json_value
            .as_object_mut()
            .ok_or_eyre("FmtParams不是JSON对象")?;
        // 格式化时间字段
        format_time_fields(json_map, &config.time_fmt);

        let mut vars: HashMap<String, String> = json_map
            .into_iter()
            .map(|(k, v)| {
                let key = k.clone();
                let value = match v {
                    Value::String(s) => {
                        if matches!(
                            key.as_str(),
                            "video_quality"
                                | "codec_type"
                                | "audio_quality"
                                | "audio_zone_quality"
                        ) && s == "Unknown"
                        {
                            String::new()
                        } else {
                            s.clone()
                        }
                    }

                    Value::Null => String::new(),
                    _ => v.to_string(),
                };
                (key, value)
            })
            .collect();

        if self.episode_type == EpisodeType::Audio
            && let Some(zone_q) = self.audio_zone_quality
        {
            vars.insert("audio_quality".to_string(), zone_q.as_fmt_str().to_string());
        }

        let dir_fmt = if self.part_title.is_some() {
            &config.dir_fmt_for_part
        } else {
            &config.dir_fmt
        };

        let dir_fmt_parts: Vec<&str> = dir_fmt.split('/').collect();
        let mut dir_names = Vec::new();
        for fmt in dir_fmt_parts {
            let has_empty_placeholder = segment_has_empty_placeholder(fmt, &vars);
            let dir_name = strfmt(fmt, &vars).wrap_err("格式化目录名失败")?;
            let dir_name = filename_filter(&dir_name);
            let dir_name = if has_empty_placeholder {
                cleanup_dangling_separators(&dir_name)
            } else {
                dir_name
            };
            if !dir_name.is_empty() {
                dir_names.push(dir_name);
            }
        }

        // 最后一部分是文件名
        let filename = dir_names.pop().ok_or_eyre("没有找到文件名部分")?;
        // 剩下的部分是目录名
        let mut episode_dir = config.download_dir.clone();
        for dir_name in dir_names {
            episode_dir = episode_dir.join(dir_name);
        }

        Ok((episode_dir, filename))
    }
}

fn segment_has_empty_placeholder(fmt: &str, vars: &HashMap<String, String>) -> bool {
    let bytes = fmt.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                i += 2;
                continue;
            }
            if let Some(close_rel) = fmt[i + 1..].find('}') {
                let raw_key = &fmt[i + 1..i + 1 + close_rel];
                let key = raw_key.split(':').next().unwrap_or(raw_key);
                if vars.get(key).is_some_and(String::is_empty) {
                    return true;
                }
                i += close_rel + 2;
                continue;
            }
        }
        i += 1;
    }
    false
}

fn cleanup_dangling_separators(input: &str) -> String {
    // 1. Remove empty bracket pairs left by empty placeholders like `[{video_quality}]`
    let mut current = input.to_string();
    loop {
        let next = current
            .replace("[]", "")
            .replace("()", "")
            .replace("【】", "")
            .replace("（）", "");
        if next == current {
            break;
        }
        current = next;
    }

    // 2. Collapse repeated whitespace into a single space
    let mut collapsed_ws = String::with_capacity(current.len());
    let mut prev_ws = false;
    for ch in current.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                collapsed_ws.push(' ');
                prev_ws = true;
            }
        } else {
            collapsed_ws.push(ch);
            prev_ws = false;
        }
    }

    // 3. Collapse adjacent separator characters (`-` / `_`) even when separated by spaces
    //    e.g., `Song - - 192K` -> `Song - 192K`, `Song--` -> `Song-`, `Song__` -> `Song_`
    let chars: Vec<char> = collapsed_ws.chars().collect();
    let mut cleaned = String::with_capacity(collapsed_ws.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '-' || ch == '_' {
            cleaned.push(ch);
            i += 1;
            // Skip any sequence of spaces and extra `-`/`_` separators immediately following
            let mut j = i;
            let mut saw_extra_sep = false;
            while j < chars.len() {
                if chars[j] == '-' || chars[j] == '_' {
                    saw_extra_sep = true;
                    j += 1;
                } else if chars[j] == ' ' {
                    j += 1;
                } else {
                    break;
                }
            }
            if saw_extra_sep {
                // Preserve a single space after the kept separator if there was trailing space before non-sep text
                if j < chars.len() && j > 0 && chars[j - 1] == ' ' {
                    cleaned.push(' ');
                }
                i = j;
            }
        } else {
            cleaned.push(ch);
            i += 1;
        }
    }

    // 4. Trim leading/trailing spaces, `-`, `_`, and trailing `.`
    cleaned
        .trim_matches(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .trim_end_matches('.')
        .trim_matches(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .to_string()
}

#[allow(clippy::cast_possible_wrap)]
fn format_time_fields(json_map: &mut Map<String, Value>, time_fmt: &str) {
    if let Some(ts) = json_map.get("pub_ts").and_then(Value::as_i64)
        && let Some(ts_string) = ts_to_string(ts, time_fmt)
    {
        json_map.insert("pub_ts".to_string(), Value::String(ts_string));
    }

    if let Some(ts) = json_map.get("create_ts").and_then(Value::as_u64)
        && let Some(ts_string) = ts_to_string(ts as i64, time_fmt)
    {
        json_map.insert("create_ts".to_string(), Value::String(ts_string));
    }
}

pub fn ts_to_string(ts: i64, time_fmt: &str) -> Option<String> {
    let ts_string = chrono::DateTime::from_timestamp(ts, 0)?
        .with_timezone(&chrono::Local)
        .format(time_fmt)
        .to_string();
    Some(ts_string)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn sample_audio_only_fmt_params() -> FmtParams {
        FmtParams {
            task_id: "t1".to_string(),
            episode_type: EpisodeType::Normal,
            aid: 1,
            bvid: Some("BV1xx".to_string()),
            cid: 2,
            ep_id: None,
            duration: 100,
            pub_ts: 1_700_000_000,
            collection_title: "My - Album".to_string(),
            episode_title: "Song".to_string(),
            episode_order: 1,
            part_title: None,
            part_order: None,
            up_name: Some("Artist".to_string()),
            up_uid: Some(42),
            create_ts: 1_700_000_000,
            video_quality: VideoQuality::Unknown,
            codec_type: CodecType::Unknown,
            audio_quality: AudioQuality::Audio192K,
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
        }
    }

    #[test]
    fn unknown_quality_renders_empty_and_cleans_dangling_separators() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app"));
        config.download_dir = PathBuf::from("/tmp/dl");

        let params = sample_audio_only_fmt_params();

        // Song -  - 192K -> Song - 192K
        config.dir_fmt =
            "{collection_title}/{episode_title} - {video_quality} - {audio_quality}".to_string();
        let (dir, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(dir, PathBuf::from("/tmp/dl/My - Album"));
        assert_eq!(name, "Song - 192K");

        // Song-- -> Song
        config.dir_fmt = "{episode_title}-{video_quality}-{codec_type}".to_string();
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "Song");

        // -Song -> Song
        config.dir_fmt = "{video_quality}-{episode_title}".to_string();
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "Song");

        // Song_ -> Song
        config.dir_fmt = "{episode_title}_{video_quality}".to_string();
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "Song");

        // Empty brackets removed: Song[{video_quality}] -> Song
        config.dir_fmt = "{episode_title}[{video_quality}] - {audio_quality}".to_string();
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "Song - 192K");
    }

    #[test]
    fn normal_titles_with_hyphens_and_spaces_are_preserved() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app"));
        config.download_dir = PathBuf::from("/tmp/dl");
        config.dir_fmt = "{collection_title}/{episode_title}".to_string();

        let mut params = sample_audio_only_fmt_params();
        params.episode_title = "-My - Normal_Track-".to_string();
        let (dir, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(dir, PathBuf::from("/tmp/dl/My - Album"));
        assert_eq!(name, "-My - Normal_Track-");

        // Even when another placeholder is empty, single hyphens inside title remain intact
        params.episode_title = "My-Cool-Song".to_string();
        config.dir_fmt = "{episode_title} - {video_quality} - {audio_quality}".to_string();
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "My-Cool-Song - 192K");
    }

    #[test]
    fn audio_quality_unknown_also_renders_empty() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app"));
        config.download_dir = PathBuf::from("/tmp/dl");
        config.dir_fmt = "{episode_title}-{audio_quality}".to_string();

        let mut params = sample_audio_only_fmt_params();
        params.audio_quality = AudioQuality::Unknown;
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "Song");
    }

    #[test]
    fn audio_zone_fmt_params_renders_audio_zone_quality() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app"));
        config.download_dir = PathBuf::from("/tmp/dl");
        config.dir_fmt = "{collection_title}/{episode_title} - {audio_quality}".to_string();

        let mut params = sample_audio_only_fmt_params();
        params.episode_type = EpisodeType::Audio;
        params.audio_quality = AudioQuality::Unknown;
        params.audio_zone_quality = Some(AudioZoneQuality::AudioLossless);
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "Song - Lossless");
    }
}
