use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    audio_info::{AudioMenuInfo, AudioSongInfo},
    audio_zone_quality::AudioZoneQuality,
    bangumi_info::BangumiInfo,
    cheese_info::CheeseInfo,
    fav_info::MediaInFav,
    normal_info::NormalInfo,
};

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub enum CreateDownloadTaskParams {
    Normal(CreateNormalDownloadTaskParams),
    Bangumi(CreateBangumiDownloadTaskParams),
    Cheese(CreateCheeseDownloadTaskParams),
    Audio(CreateAudioDownloadTaskParams),
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct CreateNormalDownloadTaskParams {
    pub info: NormalInfo,
    pub aid_cid_pairs: Vec<(i64, Option<i64>)>,
    #[serde(default)]
    #[specta(optional)]
    pub fav_title: Option<String>,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct CreateBangumiDownloadTaskParams {
    pub ep_ids: Vec<i64>,
    pub info: BangumiInfo,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct CreateCheeseDownloadTaskParams {
    pub ep_ids: Vec<i64>,
    pub info: CheeseInfo,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AudioMenuSongItem {
    pub song: AudioSongInfo,
    /// 1-based track order in the playlist
    pub track_order: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub enum CreateAudioDownloadTaskParams {
    Single {
        song: AudioSongInfo,
        #[serde(default)]
        #[specta(optional)]
        audio_zone_quality: Option<AudioZoneQuality>,
    },
    Menu {
        menu_info: AudioMenuInfo,
        songs: Vec<AudioMenuSongItem>,
        #[serde(default)]
        #[specta(optional)]
        audio_zone_quality: Option<AudioZoneQuality>,
    },
    Fav {
        fav_title: String,
        medias: Vec<MediaInFav>,
        #[serde(default)]
        #[specta(optional)]
        audio_zone_quality: Option<AudioZoneQuality>,
    },
}
