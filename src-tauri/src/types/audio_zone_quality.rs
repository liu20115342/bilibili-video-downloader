use num_enum::{FromPrimitive, IntoPrimitive};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(
    Default,
    Debug,
    Clone,
    Copy,
    Hash,
    Eq,
    PartialEq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    Type,
    IntoPrimitive,
    FromPrimitive,
)]
#[repr(i64)]
pub enum AudioZoneQuality {
    #[default]
    Unknown = -1,

    #[serde(rename = "128K")]
    Audio128K = 0,
    #[serde(rename = "192K")]
    Audio192K = 1,
    #[serde(rename = "320K")]
    Audio320K = 2,
    #[serde(rename = "Lossless")]
    AudioLossless = 3,
}

impl AudioZoneQuality {
    pub fn api_code(self) -> i64 {
        i64::from(self)
    }

    pub fn is_lossless(self) -> bool {
        self == Self::AudioLossless
    }

    pub fn as_fmt_str(self) -> &'static str {
        match self {
            Self::Unknown => "",
            Self::Audio128K => "128K",
            Self::Audio192K => "192K",
            Self::Audio320K => "320K",
            Self::AudioLossless => "Lossless",
        }
    }
}
