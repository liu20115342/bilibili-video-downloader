use std::{path::Path, sync::Arc};

use eyre::WrapErr;
use serde::{Deserialize, Serialize};
use specta::Type;
use tracing::instrument;

use crate::{
    config::FileExistAction,
    downloader::{
        download_progress::DownloadProgress,
        download_task::DownloadTask,
        episode_info::{EpisodeInfo, GetOrInitEpisodeInfo},
    },
    extensions::AppHandleExt,
};

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct LyricTask {
    pub selected: bool,
    pub url: Option<String>,
    pub no_lyric: bool,
    pub skipped: bool,
    pub completed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveLyricOutcome {
    Written,
    SkippedExisting,
    NoLyric,
}

impl LyricTask {
    pub fn mark_uncompleted(&mut self) {
        self.completed = false;
        self.skipped = false;
        if self.url.is_none() {
            self.no_lyric = false;
        }
    }

    pub fn is_completed(&self) -> bool {
        !self.selected || self.completed || self.skipped
    }

    pub fn apply_no_lyric(&mut self) {
        self.url = None;
        self.no_lyric = true;
        self.skipped = true;
        self.completed = true;
    }

    #[instrument(level = "error", skip_all)]
    pub async fn process(
        &mut self,
        download_task: &Arc<DownloadTask>,
        progress: &DownloadProgress,
        episode_info: &mut Option<EpisodeInfo>,
    ) -> eyre::Result<()> {
        if !self.selected || self.completed || self.skipped {
            return Ok(());
        }

        let (episode_dir, filename) = (&progress.episode_dir, &progress.filename);
        let lrc_path = episode_dir.join(format!("{filename}.lrc"));
        let file_exist_action = download_task.app.get_config().read().file_exist_action;

        if file_exist_action == FileExistAction::Skip && lrc_path.is_file() {
            tracing::debug!("歌词文件已存在，跳过下载");
            self.skipped = true;
            self.completed = true;
            download_task.update_progress(|p| {
                p.lyric_task.skipped = true;
                p.lyric_task.completed = true;
            });
            return Ok(());
        }

        // Resolve lyric_url lazily if not yet fetched (e.g., AM playlist or Favorites tasks)
        let resolved_url = if let Some(url) = self
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(url.to_string())
        } else if self.no_lyric {
            None
        } else if progress.song_id.is_some() {
            let info = episode_info
                .get_or_init(&download_task.app, progress)
                .await
                .wrap_err("获取歌曲歌词链接失败")?;
            match info {
                EpisodeInfo::Audio(song) => song
                    .lyric_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                _ => None,
            }
        } else {
            None
        };

        let Some(url) = resolved_url else {
            tracing::debug!("该歌曲无歌词，正常跳过歌词下载");
            self.apply_no_lyric();
            download_task.update_progress(|p| p.lyric_task.apply_no_lyric());
            return Ok(());
        };

        self.url = Some(url.clone());

        let bili_client = download_task.app.get_bili_client();
        let lyric_text = bili_client
            .get_audio_lyric(&url)
            .await
            .wrap_err("下载歌词内容失败")?;

        match save_lyric_text(episode_dir, filename, &lyric_text, file_exist_action)? {
            SaveLyricOutcome::Written => {
                self.completed = true;
                let saved_url = Some(url);
                download_task.update_progress(|p| {
                    p.lyric_task.url = saved_url;
                    p.lyric_task.completed = true;
                });
            }
            SaveLyricOutcome::SkippedExisting => {
                self.skipped = true;
                self.completed = true;
                download_task.update_progress(|p| {
                    p.lyric_task.skipped = true;
                    p.lyric_task.completed = true;
                });
            }
            SaveLyricOutcome::NoLyric => {
                self.apply_no_lyric();
                download_task.update_progress(|p| p.lyric_task.apply_no_lyric());
            }
        }

        Ok(())
    }
}

pub fn save_lyric_text(
    episode_dir: &Path,
    filename: &str,
    lyric_text: &str,
    file_exist_action: FileExistAction,
) -> eyre::Result<SaveLyricOutcome> {
    if lyric_text.trim().is_empty() {
        return Ok(SaveLyricOutcome::NoLyric);
    }

    let lrc_path = episode_dir.join(format!("{filename}.lrc"));
    if file_exist_action == FileExistAction::Skip && lrc_path.is_file() {
        return Ok(SaveLyricOutcome::SkippedExisting);
    }

    std::fs::write(&lrc_path, lyric_text.as_bytes())
        .wrap_err(format!("保存歌词到`{}`失败", lrc_path.display()))?;
    Ok(SaveLyricOutcome::Written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_lyric_task_is_completed_for_legacy_compatibility() {
        let task = LyricTask::default();
        assert!(!task.selected);
        assert!(task.is_completed());
        assert!(!task.no_lyric);
    }

    #[test]
    fn missing_lyric_marks_no_lyric_and_completes_without_error() {
        let mut task = LyricTask {
            selected: true,
            url: None,
            ..Default::default()
        };
        assert!(!task.is_completed());

        task.apply_no_lyric();
        assert!(task.no_lyric);
        assert!(task.skipped);
        assert!(task.completed);
        assert!(task.is_completed());
    }

    #[test]
    fn save_lyric_text_writes_utf8_respects_skip_and_handles_empty() {
        let dir = std::env::temp_dir().join(format!("bvd-lrc-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        // Empty content -> NoLyric (no file written)
        let empty_outcome =
            save_lyric_text(&dir, "song", "   \n  ", FileExistAction::Overwrite).unwrap();
        assert_eq!(empty_outcome, SaveLyricOutcome::NoLyric);
        assert!(!dir.join("song.lrc").exists());

        // Valid UTF-8 lyric -> Written
        let lrc_v1 = "[00:00.00]威风堂堂 - 茶理理\n[00:12.34]第一句歌词\n";
        let outcome = save_lyric_text(&dir, "song", lrc_v1, FileExistAction::Overwrite).unwrap();
        assert_eq!(outcome, SaveLyricOutcome::Written);
        assert_eq!(std::fs::read_to_string(dir.join("song.lrc")).unwrap(), lrc_v1);

        // Skip mode keeps existing file intact
        let lrc_v2 = "[00:00.00]Updated\n";
        let skip_outcome = save_lyric_text(&dir, "song", lrc_v2, FileExistAction::Skip).unwrap();
        assert_eq!(skip_outcome, SaveLyricOutcome::SkippedExisting);
        assert_eq!(std::fs::read_to_string(dir.join("song.lrc")).unwrap(), lrc_v1);

        // Overwrite mode replaces file
        let overwrite_outcome =
            save_lyric_text(&dir, "song", lrc_v2, FileExistAction::Overwrite).unwrap();
        assert_eq!(overwrite_outcome, SaveLyricOutcome::Written);
        assert_eq!(std::fs::read_to_string(dir.join("song.lrc")).unwrap(), lrc_v2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
