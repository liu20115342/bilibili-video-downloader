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

        let sentinel = pick_unused_sentinel(dir_fmt, &vars);
        let sentinel_str = sentinel.to_string();
        let sentinel_vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| {
                let mapped = if v.is_empty() {
                    sentinel_str.clone()
                } else {
                    v.clone()
                };
                (k.clone(), mapped)
            })
            .collect();

        let dir_fmt_parts: Vec<&str> = dir_fmt.split('/').collect();
        let mut dir_names = Vec::new();
        for fmt in dir_fmt_parts {
            let formatted = strfmt(fmt, &sentinel_vars).wrap_err("格式化目录名失败")?;
            let filtered = filename_filter(&formatted);
            let dir_name = if filtered.contains(sentinel) {
                let cleaned = cleanup_empty_placeholder_sentinels(&filtered, sentinel);
                filename_filter(&cleaned)
            } else {
                filtered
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

fn pick_unused_sentinel(dir_fmt: &str, vars: &HashMap<String, String>) -> char {
    for code in 0xE000u32..=0xF8FFu32 {
        if let Some(ch) = char::from_u32(code)
            && !dir_fmt.contains(ch)
            && !vars.values().any(|v| v.contains(ch))
        {
            return ch;
        }
    }
    '\u{E000}'
}

fn is_separator(ch: char) -> bool {
    ch == '-' || ch == '_'
}

/// Remove empty brackets and separators strictly adjacent to `sentinel` (representing
/// placeholders that resolved to `""`), leaving all legitimate punctuation (`--`, `__`,
/// `()`, `...`, leading/trailing `-`) inside actual titles completely untouched.
#[allow(clippy::too_many_lines)]
fn cleanup_empty_placeholder_sentinels(input: &str, sentinel: char) -> String {
    let mut chars: Vec<char> = input.chars().collect();

    loop {
        let mut changed = false;

        // 1. Replace bracket pairs whose interior contains at least one sentinel and only sentinels/spaces
        let pairs = [('(', ')'), ('[', ']'), ('（', '）'), ('【', '】')];
        'bracket: for i in 0..chars.len() {
            if let Some(&(_, close)) = pairs.iter().find(|&&(open, _)| open == chars[i]) {
                for j in (i + 1)..chars.len() {
                    if chars[j] == close {
                        let inner = &chars[i + 1..j];
                        if inner.contains(&sentinel)
                            && inner.iter().all(|&c| c == sentinel || c.is_whitespace())
                        {
                            chars.splice(i..=j, [sentinel]);
                            changed = true;
                            break 'bracket;
                        }
                        break;
                    }
                    if chars[j] != sentinel && !chars[j].is_whitespace() {
                        break;
                    }
                }
            }
        }
        if changed {
            continue;
        }

        // 2. Collapse consecutive sentinels separated only by whitespace: `<S> <S>` -> `<S>`
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == sentinel {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if j < chars.len() && chars[j] == sentinel {
                    chars.drain(i + 1..=j);
                    changed = true;
                    break;
                }
            }
            i += 1;
        }
        if changed {
            continue;
        }

        // 3. Collapse `<sep1> <ws>* <S> <ws>* <sep2>` -> `<sep1>`
        //    (e.g. `Song - <S> - 192K` -> `Song - 192K`, `Song-<S>-<S>` -> `Song-<S>`)
        let mut i = 0;
        while i < chars.len() {
            if is_separator(chars[i]) {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if j < chars.len() && chars[j] == sentinel {
                    let mut k = j + 1;
                    while k < chars.len() && chars[k].is_whitespace() {
                        k += 1;
                    }
                    if k < chars.len() && is_separator(chars[k]) {
                        chars.drain(i + 1..=k);
                        changed = true;
                        break;
                    }
                }
            }
            i += 1;
        }
        if changed {
            continue;
        }

        // 4. Strip leading `<ws>* <S> <ws>* [<sep> <ws>*]`
        let first_non_ws = chars.iter().position(|c| !c.is_whitespace());
        if let Some(pos) = first_non_ws
            && chars[pos] == sentinel
        {
            let mut end = pos + 1;
            while end < chars.len() && chars[end].is_whitespace() {
                end += 1;
            }
            if end < chars.len() && is_separator(chars[end]) {
                end += 1;
                while end < chars.len() && chars[end].is_whitespace() {
                    end += 1;
                }
            }
            chars.drain(0..end);
            continue;
        }

        // 5. Strip trailing `[<ws>* <sep>] <ws>* <S> <ws>*`
        let last_non_ws = chars.iter().rposition(|c| !c.is_whitespace());
        if let Some(pos) = last_non_ws
            && chars[pos] == sentinel
        {
            let mut start = pos;
            while start > 0 && chars[start - 1].is_whitespace() {
                start -= 1;
            }
            if start > 0 && is_separator(chars[start - 1]) {
                start -= 1;
                while start > 0 && chars[start - 1].is_whitespace() {
                    start -= 1;
                }
            }
            chars.drain(start..chars.len());
            continue;
        }

        // 6. Remove remaining interior sentinel (collapsing double space flanking it into one space)
        if let Some(pos) = chars.iter().position(|&c| c == sentinel) {
            let space_before = pos > 0 && chars[pos - 1].is_whitespace();
            let space_after = pos + 1 < chars.len() && chars[pos + 1].is_whitespace();
            if space_before && space_after {
                let mut end = pos + 1;
                while end < chars.len() && chars[end].is_whitespace() {
                    end += 1;
                }
                chars.drain(pos..end);
            } else {
                chars.remove(pos);
            }
            continue;
        }

        break;
    }

    chars.into_iter().collect()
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
    fn scoped_cleanup_preserves_legitimate_punctuation_inside_titles() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app"));
        config.download_dir = PathBuf::from("/tmp/dl");

        // No empty placeholders: untouched
        config.dir_fmt = "{collection_title}/{episode_title}".to_string();
        let mut params = sample_audio_only_fmt_params();
        params.episode_title = "-My - Normal_Track-".to_string();
        let (dir, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(dir, PathBuf::from("/tmp/dl/My - Album"));
        assert_eq!(name, "-My - Normal_Track-");

        // Title containing `--`, `()`, `...`, and leading/trailing `-` WITH empty placeholder adjacent
        config.dir_fmt = "{episode_title} - {video_quality}".to_string();
        params.episode_title = "A--B () C...D".to_string();
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "A--B () C...D");

        // Title with leading and trailing `-` alongside trailing `-{video_quality}`
        config.dir_fmt = "{episode_title}-{video_quality}".to_string();
        params.episode_title = "-Intro-".to_string();
        let (_, name) = params.get_episode_dir_and_filename(&config).unwrap();
        assert_eq!(name, "-Intro-");

        // Title with single hyphens alongside middle empty placeholder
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
