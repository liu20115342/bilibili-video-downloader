use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::{AudioBitrate, AudioOutputFormat};

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct AudioProcessTask {
    pub selected: bool,
    pub output_format: AudioOutputFormat,
    pub mp3_bitrate: AudioBitrate,
    pub embed_metadata: bool,
    pub embed_cover: bool,
    pub actual_output_format: Option<AudioOutputFormat>,
    pub output_filename: Option<String>,
    pub skipped: bool,
    pub completed: bool,
}

impl AudioProcessTask {
    pub fn mark_uncompleted(&mut self) {
        self.completed = false;
        self.skipped = false;
        self.actual_output_format = None;
        self.output_filename = None;
    }

    pub fn is_completed(&self) -> bool {
        !self.selected || self.completed || self.skipped
    }
}
