use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "status")]
pub enum RevealTaskOutputResult {
    Revealed { filename: String },
    MissingOpenedDir { expected_filename: String },
    DirMissing { expected_filename: String },
}
