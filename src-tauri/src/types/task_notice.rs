use serde::{Deserialize, Serialize};
use specta::Type;

use crate::types::{audio_quality::AudioQuality, audio_zone_quality::AudioZoneQuality};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum TaskNotice {
    DolbyKeptOriginal,
    QualityFallback {
        requested: AudioQuality,
        actual: AudioQuality,
    },
    VipQualityFallback {
        requested: AudioZoneQuality,
        actual: AudioZoneQuality,
    },
}
