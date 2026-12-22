use serde::{Deserialize, Serialize};
use specta::Type;

use crate::types::audio_info::deserialize_null_default;

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct FavInfo {
    pub info: Info,
    pub medias: Option<Vec<MediaInFav>>,
    pub has_more: bool,
    pub ttl: i64,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
#[allow(clippy::struct_field_names)]
pub struct Info {
    pub id: i64,
    pub fid: i64,
    pub mid: i64,
    pub attr: i64,
    pub title: String,
    pub cover: String,
    pub upper: Upper,
    pub cover_type: i64,
    pub cnt_info: CntInfo,
    #[serde(rename = "type")]
    pub type_field: i64,
    pub intro: String,
    pub ctime: i64,
    pub mtime: i64,
    pub state: i64,
    pub fav_state: i64,
    pub like_state: i64,
    pub media_count: i64,
    pub is_top: bool,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct Upper {
    pub mid: i64,
    pub name: String,
    pub face: String,
    pub followed: bool,
    pub vip_type: i64,
    pub vip_statue: i64,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct CntInfo {
    pub collect: i64,
    pub play: i64,
    pub thumb_up: i64,
    pub share: i64,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
#[allow(clippy::struct_field_names)]
pub struct MediaInFav {
    pub id: i64,
    #[serde(rename = "type")]
    pub type_field: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cover: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub intro: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub page: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub duration: u64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub upper: UpperInMedia,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub attr: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cnt_info: CntInfoInMedia,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub link: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub ctime: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub pubtime: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub fav_time: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub bv_id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub bvid: String,
    pub ugc: Option<Ugc>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub media_list_link: String,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct UpperInMedia {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub mid: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub name: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub face: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub jump_link: String,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct CntInfoInMedia {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub collect: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub play: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub danmaku: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub vt: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub play_switch: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub reply: i64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub view_text_1: String,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct Ugc {
    pub first_cid: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fav_info_deserializes_video_and_music_type_12_without_collision() {
        let json = serde_json::json!({
            "info": {
                "id": 100,
                "title": "Mixed Favorites"
            },
            "medias": [
                {
                    "id": 15664,
                    "type": 2,
                    "title": "Some Video",
                    "bvid": "BV1xx411c7mD",
                    "attr": 0,
                    "duration": 180,
                    "upper": { "mid": 1, "name": "VideoUP", "face": "https://a.jpg", "jump_link": "" }
                },
                {
                    "id": 15664,
                    "type": 12,
                    "title": "威风堂堂",
                    "cover": "https://i0.hdslb.com/bfs/music/cover.jpg",
                    "intro": null,
                    "bvid": null,
                    "bv_id": null,
                    "ugc": null,
                    "media_list_link": null,
                    "attr": 0,
                    "duration": 200,
                    "upper": { "mid": 684169, "name": "茶理理理子", "face": "https://b.jpg", "jump_link": null }
                }
            ],
            "has_more": false,
            "ttl": 1
        });

        let fav_info: FavInfo = serde_json::from_value(json).expect("FavInfo should deserialize");
        let medias = fav_info.medias.expect("medias present");
        assert_eq!(medias.len(), 2);
        assert_eq!((medias[0].type_field, medias[0].id), (2, 15664));
        assert_eq!((medias[1].type_field, medias[1].id), (12, 15664));
        assert_eq!(medias[1].bvid, "");
        assert_eq!(medias[1].upper.name, "茶理理理子");
    }
}
