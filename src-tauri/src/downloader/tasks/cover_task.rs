use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use eyre::WrapErr;
use serde::{Deserialize, Serialize};
use specta::Type;
use tracing::instrument;

use crate::{
    downloader::{download_progress::DownloadProgress, download_task::DownloadTask},
    extensions::AppHandleExt,
};

const COVER_EXTENSIONS: &[&str] = &["jpg", "png", "webp", "avif", "jpeg"];

/// Returns `true` if the byte slice starts with an ISO BMFF AVIF brand (`ftypavif` / `ftypavis`).
pub fn is_avif_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let major = &bytes[8..12];
    if major == b"avif" || major == b"avis" {
        return true;
    }
    // Also inspect compatible brands inside the ftyp box (bytes 16..min(box_size, len))
    if bytes.len() >= 20 {
        let box_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        let scan_end = box_len.min(bytes.len()).min(64);
        let mut offset = 16;
        while offset + 4 <= scan_end {
            let brand = &bytes[offset..offset + 4];
            if brand == b"avif" || brand == b"avis" {
                return true;
            }
            offset += 4;
        }
    }
    false
}

/// Returns `true` if the cover file at `path` is supported by our minimal FFmpeg binary
/// (PNG / JPEG / WebP). AVIF files (by extension or magic bytes) return `false`.
pub fn is_ffmpeg_supported_cover_file(path: &Path) -> bool {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("avif"))
    {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 64];
    let n = std::io::Read::read(&mut file, &mut header).unwrap_or(0);
    !is_avif_bytes(&header[..n])
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct CoverTask {
    pub selected: bool,
    pub url: String,
    pub completed: bool,
}

impl CoverTask {
    pub fn mark_uncompleted(&mut self) {
        self.completed = false;
    }

    pub fn is_completed(&self) -> bool {
        !self.selected || self.completed
    }

    pub fn find_existing_cover_path(episode_dir: &Path, filename: &str) -> Option<PathBuf> {
        COVER_EXTENSIONS
            .iter()
            .map(|ext| episode_dir.join(format!("{filename}.{ext}")))
            .find(|path| path.is_file())
    }

    #[instrument(level = "error", skip_all)]
    pub async fn process(
        &self,
        download_task: &Arc<DownloadTask>,
        progress: &DownloadProgress,
    ) -> eyre::Result<PathBuf> {
        let (episode_dir, filename) = (&progress.episode_dir, &progress.filename);

        let bili_client = download_task.app.get_bili_client();
        let (cover_data, ext) = bili_client
            .get_cover_data_and_ext(&progress.cover_task.url)
            .await
            .wrap_err("获取封面失败")?;

        let save_path = episode_dir.join(format!("{filename}.{ext}"));
        std::fs::write(&save_path, cover_data)
            .wrap_err(format!("保存封面到`{}`失败", save_path.display()))?;

        download_task.update_progress(|p| p.cover_task.completed = true);

        Ok(save_path)
    }
}
