use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;

use crate::types::audio_zone_quality::AudioZoneQuality;

pub(crate) fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_flexible_opt_bool<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<serde_json::Value>::deserialize(deserializer)?;
    match opt {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Bool(b)) => Ok(Some(b)),
        Some(serde_json::Value::Number(n)) => Ok(n.as_i64().map(|v| v != 0)),
        Some(serde_json::Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Ok(Some(true)),
            "false" | "0" => Ok(Some(false)),
            _ => Ok(None),
        },
        _ => Ok(None),
    }
}

fn normalize_non_empty(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn first_nonzero(values: &[i64]) -> i64 {
    values
        .iter()
        .copied()
        .find(|&value| value != 0)
        .unwrap_or(0)
}

fn first_non_empty(values: &[&str]) -> String {
    values
        .iter()
        .map(|value| value.trim())
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_string()
}

fn normalize_timestamp_sec(ts: i64) -> i64 {
    if ts > 1_000_000_000_000 {
        ts / 1000
    } else {
        ts
    }
}

fn parse_avid_str(avid: &str) -> Option<i64> {
    let trimmed = avid.trim();
    let digits = trimmed
        .strip_prefix("av")
        .or_else(|| trimmed.strip_prefix("AV"))
        .unwrap_or(trimmed);
    digits.parse::<i64>().ok().filter(|&id| id > 0)
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AudioSongQuality {
    #[serde(rename = "type")]
    pub quality_type: i64,
    pub quality: AudioZoneQuality,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub desc: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub size: u64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub bps: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub tag: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub require: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub requiredesc: String,
}

impl AudioSongQuality {
    pub fn normalize(mut self) -> Self {
        self.quality = AudioZoneQuality::from(self.quality_type);
        self
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct AudioSongInfo {
    pub sid: i64,
    pub title: String,
    pub author: String,
    pub uname: String,
    pub uid: i64,
    pub up_avatar: String,
    pub cover: String,
    pub intro: String,
    pub duration: u64,
    pub pub_ts: i64,
    pub lyric_url: Option<String>,
    pub has_lyric: bool,
    pub aid: Option<i64>,
    pub bvid: Option<String>,
    pub cid: Option<i64>,
    pub is_off: bool,
    pub is_del: bool,
    pub is_cacheable: bool,
    pub is_pay: bool,
    pub is_preview_only: bool,
    pub status: i64,
    pub limit: i64,
    pub limitdesc: String,
    pub qualities: Vec<AudioSongQuality>,
    pub play_count: i64,
    pub collect_count: i64,
    pub reply_count: i64,
    pub coin_num: i64,
    pub share_count: i64,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AudioMenuInfo {
    pub am_id: i64,
    pub title: String,
    pub uname: String,
    pub uid: i64,
    pub face: String,
    pub cover: String,
    pub intro: String,
    pub ctime: i64,
    pub song_num: i64,
    pub play_num: i64,
    pub collect_num: i64,
    pub comment_num: i64,
    pub share_num: i64,
    pub is_off: bool,
    pub web_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "status")]
pub enum AudioSingleSearchResult {
    Available {
        song: AudioSongInfo,
    },
    Offlined {
        sid: i64,
        song: Option<AudioSongInfo>,
    },
    NotFound {
        sid: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "status")]
pub enum AudioMenuSearchResult {
    Available {
        menu_info: AudioMenuInfo,
        songs: Vec<AudioSongInfo>,
    },
    PersonalPlaylist {
        am_id: i64,
        title: String,
        author: String,
        web_url: String,
    },
    Offlined {
        am_id: i64,
        title: String,
        web_url: String,
    },
    NotFound {
        am_id: i64,
    },
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioStreamUrl {
    pub sid: i64,
    #[serde(rename = "type")]
    pub quality_type: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub info: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub timeout: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub size: u64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cdns: Vec<String>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub qualities: Vec<AudioSongQuality>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cover: String,
}

impl AudioStreamUrl {
    pub fn actual_quality(&self) -> AudioZoneQuality {
        AudioZoneQuality::from(self.quality_type)
    }

    pub fn is_unplayable(&self) -> bool {
        self.quality_type < 0 || self.cdns.is_empty()
    }
}

/// Bilibili audio APIs return these codes when a song is offlined or missing.
pub(crate) fn is_audio_offlined_api_code(code: i64) -> bool {
    matches!(code, 4511001 | 7201006)
}

#[derive(Default, Debug, Deserialize)]
#[serde(default)]
pub(crate) struct RawAudioStatistic {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub play: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub collect: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub comment: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub share: i64,
}

/// Deserializes song objects from `/songs/playing`, `/web/song/info`, and `/menus/<am_id>` `songsList`.
#[derive(Default, Debug, Deserialize)]
#[serde(default)]
pub(crate) struct RawAudioSong {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub id: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub song_id: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub author: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub uname: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub up_name: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub uploader_name: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub uid: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub mid: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub up_mid: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub up_avatar: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub up_img: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub face: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cover: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cover_url: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub intro: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub duration: u64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub passtime: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub pass_time: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub ctime: i64,
    pub lyric_url: Option<String>,
    pub lyric: Option<String>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub aid: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub avid: String,
    pub bvid: Option<String>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cid: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub is_off: i64,
    pub is_del: Option<i64>,
    #[serde(deserialize_with = "deserialize_flexible_opt_bool")]
    pub is_cacheable: Option<bool>,
    #[serde(deserialize_with = "deserialize_flexible_opt_bool")]
    pub is_pay: Option<bool>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub status: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub limit: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub limitdesc: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub qualities: Vec<AudioSongQuality>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub play_count: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub play_num: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub collect_count: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub collection_num: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub reply_count: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub comment_num: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub coin_num: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub share_count: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub snum: i64,
    pub statistic: Option<RawAudioStatistic>,
}

impl RawAudioSong {
    pub fn into_song_info(self) -> AudioSongInfo {
        let sid = if self.id != 0 { self.id } else { self.song_id };
        let uname = first_non_empty(&[&self.uname, &self.up_name, &self.uploader_name]);
        let uid = first_nonzero(&[self.uid, self.up_mid, self.mid]);
        let up_avatar = first_non_empty(&[&self.up_avatar, &self.up_img, &self.face]);
        let cover = first_non_empty(&[&self.cover, &self.cover_url]);
        let lyric_url =
            normalize_non_empty(self.lyric_url).or_else(|| normalize_non_empty(self.lyric));
        let has_lyric = lyric_url.is_some();
        let bvid = normalize_non_empty(self.bvid);
        let aid = if self.aid > 0 {
            Some(self.aid)
        } else {
            parse_avid_str(&self.avid)
        };
        let cid = (self.cid > 0).then_some(self.cid);
        let passtime = first_nonzero(&[self.passtime, self.pass_time]);
        let pub_ts = if passtime > 0 {
            normalize_timestamp_sec(passtime)
        } else if self.ctime > 0 {
            normalize_timestamp_sec(self.ctime)
        } else {
            0
        };
        let play_count = first_nonzero(&[self.play_count, self.play_num]);
        let collect_count = first_nonzero(&[self.collect_count, self.collection_num]);
        let reply_count = first_nonzero(&[self.reply_count, self.comment_num]);
        let share_count = first_nonzero(&[self.share_count, self.snum]);
        let is_off = self.is_off != 0;
        let is_del = self.is_del.unwrap_or(0) != 0;
        let is_cacheable = self.is_cacheable.unwrap_or(true);
        let is_pay = self.is_pay.unwrap_or(false);
        let is_preview_only = self.limit != 0 || !is_cacheable;
        let qualities = self
            .qualities
            .into_iter()
            .map(AudioSongQuality::normalize)
            .collect();

        let (play_count, collect_count, reply_count, share_count) =
            if let Some(stat) = self.statistic {
                (
                    if play_count > 0 {
                        play_count
                    } else {
                        stat.play
                    },
                    if collect_count > 0 {
                        collect_count
                    } else {
                        stat.collect
                    },
                    if reply_count > 0 {
                        reply_count
                    } else {
                        stat.comment
                    },
                    if share_count > 0 {
                        share_count
                    } else {
                        stat.share
                    },
                )
            } else {
                (play_count, collect_count, reply_count, share_count)
            };

        AudioSongInfo {
            sid,
            title: self.title,
            author: self.author,
            uname,
            uid,
            up_avatar,
            cover,
            intro: self.intro,
            duration: self.duration,
            pub_ts,
            lyric_url,
            has_lyric,
            aid,
            bvid,
            cid,
            is_off,
            is_del,
            is_cacheable,
            is_pay,
            is_preview_only,
            status: self.status,
            limit: self.limit,
            limitdesc: self.limitdesc,
            qualities,
            play_count,
            collect_count,
            reply_count,
            coin_num: self.coin_num,
            share_count,
        }
    }
}

#[derive(Default, Debug, Deserialize)]
#[serde(default)]
pub(crate) struct RawAudioMenuResponse {
    #[serde(rename = "menusRespones", alias = "menusResponse")]
    pub menu: Option<RawAudioMenuMeta>,
    #[serde(rename = "songsList", deserialize_with = "deserialize_null_default")]
    pub songs_list: Vec<RawAudioSong>,
}

#[derive(Default, Debug, Deserialize)]
#[serde(default)]
pub(crate) struct RawAudioMenuMeta {
    #[serde(rename = "menuId", deserialize_with = "deserialize_null_default")]
    pub menu_id: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub uname: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub uid: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub face: String,
    #[serde(
        rename = "coverUrl",
        alias = "cover",
        deserialize_with = "deserialize_null_default"
    )]
    pub cover: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub intro: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub ctime: i64,
    #[serde(rename = "songNum", deserialize_with = "deserialize_null_default")]
    pub song_num: i64,
    #[serde(rename = "playNum", deserialize_with = "deserialize_null_default")]
    pub play_num: i64,
    #[serde(rename = "collectNum", deserialize_with = "deserialize_null_default")]
    pub collect_num: i64,
    #[serde(rename = "commentNum", deserialize_with = "deserialize_null_default")]
    pub comment_num: i64,
    #[serde(rename = "snum", deserialize_with = "deserialize_null_default")]
    pub share_num: i64,
    #[serde(
        rename = "isOff",
        alias = "off",
        deserialize_with = "deserialize_null_default"
    )]
    pub is_off: i64,
}

impl RawAudioMenuMeta {
    pub fn into_menu_info(self, fallback_am_id: i64) -> AudioMenuInfo {
        let am_id = if self.menu_id > 0 {
            self.menu_id
        } else {
            fallback_am_id
        };
        AudioMenuInfo {
            am_id,
            title: self.title,
            uname: self.uname,
            uid: self.uid,
            face: self.face,
            cover: self.cover,
            intro: self.intro,
            ctime: normalize_timestamp_sec(self.ctime),
            song_num: self.song_num,
            play_num: self.play_num,
            collect_num: self.collect_num,
            comment_num: self.comment_num,
            share_num: self.share_num,
            is_off: self.is_off != 0,
            web_url: format!("https://www.bilibili.com/audio/am{am_id}"),
        }
    }
}

#[derive(Default, Debug, Deserialize)]
#[serde(default)]
pub(crate) struct RawWebMenuInfo {
    #[serde(rename = "menuId", deserialize_with = "deserialize_null_default")]
    pub menu_id: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(alias = "author", deserialize_with = "deserialize_null_default")]
    pub uname: String,
    #[serde(alias = "isOff", deserialize_with = "deserialize_null_default")]
    pub off: i64,
}

/// Disambiguates `menus/<am_id>` `code == 7201009` using the `data` field of
/// `https://www.bilibili.com/audio/music-service-c/web/menu/info?sid=<am_id>`.
pub fn disambiguate_audio_menu_7201009(
    am_id: i64,
    web_menu_info_data: Option<&serde_json::Value>,
) -> eyre::Result<AudioMenuSearchResult> {
    let Some(data) = web_menu_info_data.filter(|v| !v.is_null()) else {
        return Ok(AudioMenuSearchResult::NotFound { am_id });
    };

    let raw: RawWebMenuInfo = serde_json::from_value(data.clone())?;
    let resolved_id = if raw.menu_id > 0 { raw.menu_id } else { am_id };
    let web_url = format!("https://www.bilibili.com/audio/am{resolved_id}");

    if raw.off == 0 {
        Ok(AudioMenuSearchResult::PersonalPlaylist {
            am_id: resolved_id,
            title: raw.title,
            author: raw.uname,
            web_url,
        })
    } else {
        Ok(AudioMenuSearchResult::Offlined {
            am_id: resolved_id,
            title: raw.title,
            web_url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disambiguate_7201009_personal_playlist_offlined_and_not_found() {
        // 1. data != null && off == 0 -> PersonalPlaylist
        let personal_data = serde_json::json!({
            "menuId": 12345,
            "title": "My Personal Playlist",
            "uname": "Alice",
            "off": 0
        });
        let res = disambiguate_audio_menu_7201009(12345, Some(&personal_data)).unwrap();
        assert_eq!(
            res,
            AudioMenuSearchResult::PersonalPlaylist {
                am_id: 12345,
                title: "My Personal Playlist".to_string(),
                author: "Alice".to_string(),
                web_url: "https://www.bilibili.com/audio/am12345".to_string(),
            }
        );

        // 2. data != null && off != 0 -> Offlined
        let offlined_data = serde_json::json!({
            "menuId": 67890,
            "title": "Removed Playlist",
            "uname": "Bob",
            "off": 1
        });
        let res = disambiguate_audio_menu_7201009(67890, Some(&offlined_data)).unwrap();
        assert_eq!(
            res,
            AudioMenuSearchResult::Offlined {
                am_id: 67890,
                title: "Removed Playlist".to_string(),
                web_url: "https://www.bilibili.com/audio/am67890".to_string(),
            }
        );

        // 3. data == null -> NotFound
        let res_null =
            disambiguate_audio_menu_7201009(99999, Some(&serde_json::Value::Null)).unwrap();
        assert_eq!(res_null, AudioMenuSearchResult::NotFound { am_id: 99999 });

        // 4. data == None -> NotFound
        let res_none = disambiguate_audio_menu_7201009(99999, None).unwrap();
        assert_eq!(res_none, AudioMenuSearchResult::NotFound { am_id: 99999 });
    }

    #[test]
    fn raw_audio_song_parses_playing_and_menu_song_shapes() {
        // Shape from /songs/playing (bool is_cacheable, up_name, cover_url, ms ctime, avid string)
        let playing_json = serde_json::json!({
            "id": 15664,
            "title": "威风堂堂",
            "duration": 200,
            "cover_url": "http://i0.hdslb.com/bfs/music/cover.jpg",
            "lyric_url": "http://i0.hdslb.com/bfs/music/15664.lrc",
            "ctime": 1_502_347_604_000_i64,
            "up_name": "茶理理理子",
            "up_mid": 684_169,
            "up_img": "https://i1.hdslb.com/bfs/face/avatar.jpg",
            "author": "茶理理",
            "is_off": 0,
            "is_cacheable": true,
            "avid": "av920756",
            "bvid": "BV1Ps411Z7wy",
            "qualities": [
                { "type": 2, "desc": "高品质", "size": 168, "bps": "320kbit/s", "tag": "HQ", "require": 0, "requiredesc": "" }
            ],
            "limit": 0,
            "limitdesc": ""
        });
        let song = serde_json::from_value::<RawAudioSong>(playing_json)
            .unwrap()
            .into_song_info();
        assert_eq!(song.sid, 15664);
        assert_eq!(song.author, "茶理理");
        assert_eq!(song.uname, "茶理理理子");
        assert_eq!(song.uid, 684_169);
        assert_eq!(song.up_avatar, "https://i1.hdslb.com/bfs/face/avatar.jpg");
        assert_eq!(song.pub_ts, 1_502_347_604);
        assert!(song.has_lyric);
        assert_eq!(
            song.lyric_url.as_deref(),
            Some("http://i0.hdslb.com/bfs/music/15664.lrc")
        );
        assert_eq!(song.aid, Some(920_756));
        assert_eq!(song.bvid.as_deref(), Some("BV1Ps411Z7wy"));
        assert!(song.is_cacheable);
        assert!(!song.is_off);
        assert!(!song.is_preview_only);
        assert_eq!(song.qualities.len(), 1);
        assert_eq!(song.qualities[0].quality, AudioZoneQuality::Audio320K);

        // Shape from /menus/<am_id> songsList (int is_cacheable, uploader_name, lyric_url: null)
        let menu_song_json = serde_json::json!({
            "id": 2_478_206,
            "title": "Song in Menu",
            "mid": 5_669_526,
            "uploader_name": "MitchieM",
            "author": "初音未来",
            "duration": 112,
            "cover_url": "http://i0.hdslb.com/bfs/music/m.jpg",
            "lyric_url": null,
            "is_off": 0,
            "is_del": null,
            "is_cacheable": 0,
            "is_pay": 1,
            "limit": 1,
            "limitdesc": "试听",
            "bvid": "",
            "qualities": []
        });
        let menu_song = serde_json::from_value::<RawAudioSong>(menu_song_json)
            .unwrap()
            .into_song_info();
        assert_eq!(menu_song.sid, 2_478_206);
        assert_eq!(menu_song.uname, "MitchieM");
        assert_eq!(menu_song.lyric_url, None);
        assert!(!menu_song.has_lyric);
        assert_eq!(menu_song.bvid, None);
        assert!(!menu_song.is_cacheable);
        assert!(menu_song.is_pay);
        assert!(menu_song.is_preview_only);
    }

    #[test]
    fn audio_stream_url_is_unplayable_when_type_negative_or_cdns_empty() {
        let playable = AudioStreamUrl {
            quality_type: 2,
            cdns: vec!["https://example.com/a.m4a".to_string()],
            ..Default::default()
        };
        assert!(!playable.is_unplayable());

        let negative_type = AudioStreamUrl {
            quality_type: -1,
            cdns: vec!["https://example.com/a.m4a".to_string()],
            ..Default::default()
        };
        assert!(negative_type.is_unplayable());

        let empty_cdns = AudioStreamUrl {
            quality_type: 2,
            cdns: Vec::new(),
            ..Default::default()
        };
        assert!(empty_cdns.is_unplayable());
    }

    #[test]
    fn offlined_api_codes_are_4511001_and_7201006() {
        assert!(is_audio_offlined_api_code(4511001));
        assert!(is_audio_offlined_api_code(7201006));
        assert!(!is_audio_offlined_api_code(0));
        assert!(!is_audio_offlined_api_code(7201009));
    }

    #[test]
    fn raw_audio_song_parses_live_playing_json_with_mid_and_up_mid() {
        let playing: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/songs_playing_au15664.json")).unwrap();
        let data = playing.get("data").cloned().unwrap();
        assert!(data.get("mid").is_some());
        assert!(data.get("up_mid").is_some());

        let song = serde_json::from_value::<RawAudioSong>(data)
            .unwrap()
            .into_song_info();
        assert_eq!(song.sid, 15664);
        assert_eq!(song.uid, 684_169);
        assert_eq!(song.uname, "茶理理理子");
        assert_eq!(song.author, "茶理理");
        assert!(song.has_lyric);
        assert!(!song.cover.is_empty());
        assert!(!song.up_avatar.is_empty());
    }

    #[test]
    fn raw_audio_song_parses_live_web_song_info_json() {
        let web: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/web_song_info_au15664.json")).unwrap();
        let song = serde_json::from_value::<RawAudioSong>(web.get("data").cloned().unwrap())
            .unwrap()
            .into_song_info();
        assert_eq!(song.sid, 15664);
        assert_eq!(song.uid, 684_169);
        assert_eq!(song.uname, "茶理理理子");
        assert!(song.play_count > 0);
    }

    #[test]
    fn raw_audio_song_parses_live_menu_song_json() {
        let menu: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/menus_am71559.json")).unwrap();
        let first = menu["data"]["songsList"][0].clone();
        assert!(first.get("id").is_some());
        assert!(first.get("song_id").is_some());
        let song = serde_json::from_value::<RawAudioSong>(first)
            .unwrap()
            .into_song_info();
        assert!(song.sid > 0);
        assert!(song.uid > 0);
        assert!(!song.uname.is_empty());
        assert!(!song.cover.is_empty());
    }
}
