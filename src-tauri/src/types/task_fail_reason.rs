use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum TaskFailReason {
    NoAudioTrack,
    DrmProtected,
    AudioOfflined {
        song_id: i64,
    },
    AudioUnplayable,
    TranscodeFailed {
        detail: String,
        retained_filename: Option<String>,
    },
    Other {
        detail: String,
    },
}
