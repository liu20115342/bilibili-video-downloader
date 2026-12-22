use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    sync::Arc,
};

use eyre::{WrapErr, eyre};
use fs4::fs_std::FileExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tokio::task::JoinSet;
use tracing::{Instrument, instrument};

use crate::{
    config::FileExistAction,
    downloader::{
        download_chunk_task::DownloadChunkTask, download_progress::DownloadProgress,
        download_task::DownloadTask, media_chunk::MediaChunk,
    },
    extensions::{AppHandleExt, EyreReportToMessage},
    types::{
        audio_quality::AudioQuality, bangumi_media_url::BangumiMediaUrl,
        cheese_media_url::CheeseMediaUrl, normal_media_url::NormalMediaUrl,
    },
    utils,
};

const CHUNK_SIZE: u64 = 2 * 1024 * 1024; // 2MB

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPrepareOutcome {
    Prepared {
        requested: AudioQuality,
        actual: AudioQuality,
    },
    NoAudioTrack,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AudioTask {
    pub selected: bool,
    pub url: String,
    pub audio_quality: AudioQuality,
    pub content_length: u64,
    pub chunks: Vec<MediaChunk>,
    pub completed: bool,
    pub skipped: bool,
}

impl AudioTask {
    pub async fn prepare_normal(
        &mut self,
        app: &AppHandle,
        media_url: &NormalMediaUrl,
    ) -> AudioPrepareOutcome {
        let mut join_set = JoinSet::new();

        if let Some(medias) = &media_url.dash.audio {
            for media in medias {
                let app = app.clone();
                let id = media.id;

                let mut urls = Vec::new();
                urls.extend_from_slice(&media.backup_url);
                urls.push(media.base_url.clone());

                let get_url_with_content_length_task = async move {
                    let bili_client = app.get_bili_client();
                    let url_with_content_length =
                        bili_client.get_url_with_content_length(urls).await;
                    MediaForPrepare {
                        id,
                        url_with_content_length,
                    }
                };

                join_set.spawn(get_url_with_content_length_task.in_current_span());
            }
        }

        if let Some(medias) = &media_url.dash.dolby.audio {
            for media in medias {
                let app = app.clone();
                let id = media.id;

                let mut urls = Vec::new();
                urls.extend_from_slice(&media.backup_url);
                urls.push(media.base_url.clone());

                let get_url_with_content_length_task = async move {
                    let bili_client = app.get_bili_client();
                    let url_with_content_length =
                        bili_client.get_url_with_content_length(urls).await;
                    MediaForPrepare {
                        id,
                        url_with_content_length,
                    }
                };

                join_set.spawn(get_url_with_content_length_task.in_current_span());
            }
        }

        let flac = media_url.dash.flac.as_ref();
        if let Some(media) = flac.and_then(|flac| flac.audio.as_ref()) {
            let app = app.clone();
            let id = media.id;

            let mut urls = Vec::new();
            urls.extend_from_slice(&media.backup_url);
            urls.push(media.base_url.clone());

            let get_url_with_content_length_task = async move {
                let bili_client = app.get_bili_client();
                let url_with_content_length = bili_client.get_url_with_content_length(urls).await;
                MediaForPrepare {
                    id,
                    url_with_content_length,
                }
            };

            join_set.spawn(get_url_with_content_length_task.in_current_span());
        }

        let mut medias: Vec<MediaForPrepare> = Vec::new();

        while let Some(join_result) = join_set.join_next().await {
            let Ok(media) = join_result else {
                continue;
            };

            if !media.url_with_content_length.is_empty() {
                medias.push(media);
            }
        }

        let priority = app.get_config().read().audio_quality_priority.clone();
        self.prepare_from_medias(&priority, &medias)
    }

    pub async fn prepare_bangumi(
        &mut self,
        app: &AppHandle,
        media_url: &BangumiMediaUrl,
    ) -> AudioPrepareOutcome {
        let Some(dash) = &media_url.dash else {
            return AudioPrepareOutcome::NoAudioTrack;
        };

        let Some(medias) = &dash.audio else {
            return AudioPrepareOutcome::NoAudioTrack;
        };

        if medias.is_empty() {
            return AudioPrepareOutcome::NoAudioTrack;
        }

        let mut join_set = JoinSet::new();

        for media in medias {
            let app = app.clone();
            let id = media.id;

            let mut urls = Vec::new();
            urls.extend_from_slice(&media.backup_url);
            urls.push(media.base_url.clone());

            let get_url_with_content_length_task = async move {
                let bili_client = app.get_bili_client();
                let url_with_content_length = bili_client.get_url_with_content_length(urls).await;
                MediaForPrepare {
                    id,
                    url_with_content_length,
                }
            };

            join_set.spawn(get_url_with_content_length_task.in_current_span());
        }

        let mut medias: Vec<MediaForPrepare> = Vec::new();

        while let Some(join_result) = join_set.join_next().await {
            let Ok(media) = join_result else {
                continue;
            };

            if !media.url_with_content_length.is_empty() {
                medias.push(media);
            }
        }

        let priority = app.get_config().read().audio_quality_priority.clone();
        self.prepare_from_medias(&priority, &medias)
    }

    pub async fn prepare_cheese(
        &mut self,
        app: &AppHandle,
        media_url: &CheeseMediaUrl,
    ) -> AudioPrepareOutcome {
        let Some(dash) = &media_url.dash else {
            return AudioPrepareOutcome::NoAudioTrack;
        };

        let Some(medias) = &dash.audio else {
            return AudioPrepareOutcome::NoAudioTrack;
        };

        if medias.is_empty() {
            return AudioPrepareOutcome::NoAudioTrack;
        }

        let mut join_set = JoinSet::new();

        for media in medias {
            let app = app.clone();
            let id = media.id;

            let mut urls = Vec::new();
            urls.extend_from_slice(&media.backup_url);
            urls.push(media.base_url.clone());

            let get_url_with_content_length_task = async move {
                let bili_client = app.get_bili_client();
                let url_with_content_length = bili_client.get_url_with_content_length(urls).await;
                MediaForPrepare {
                    id,
                    url_with_content_length,
                }
            };

            join_set.spawn(get_url_with_content_length_task.in_current_span());
        }

        let mut medias: Vec<MediaForPrepare> = Vec::new();

        while let Some(join_result) = join_set.join_next().await {
            let Ok(media) = join_result else {
                continue;
            };

            if !media.url_with_content_length.is_empty() {
                medias.push(media);
            }
        }

        let priority = app.get_config().read().audio_quality_priority.clone();
        self.prepare_from_medias(&priority, &medias)
    }

    pub(crate) fn prepare_from_medias(
        &mut self,
        quality_priority: &[AudioQuality],
        medias: &[MediaForPrepare],
    ) -> AudioPrepareOutcome {
        if medias.is_empty() {
            return AudioPrepareOutcome::NoAudioTrack;
        }

        let requested = self.audio_quality;
        // 如果`audio_quality`为`Unknown`，则更倾向于使用优先级选择
        let prefer_select_by_priority = requested == AudioQuality::Unknown;

        let selected_media = if prefer_select_by_priority {
            select_media_by_priority(quality_priority, medias)
        } else {
            select_exact_match_media(self, medias)
                .or_else(|| select_media_by_priority(quality_priority, medias))
        };

        let Some(media) = selected_media else {
            return AudioPrepareOutcome::NoAudioTrack;
        };

        let actual: AudioQuality = media.id.into();
        self.audio_quality = actual;

        let (url, content_length) = media
            .url_with_content_length
            .iter()
            .find(|(url, _)| url.starts_with("https://upos-"))
            .unwrap_or(&media.url_with_content_length[0])
            .clone();

        self.url = url;

        if self.content_length != content_length {
            let chunk_count = content_length.div_ceil(CHUNK_SIZE);

            #[allow(clippy::cast_possible_truncation)]
            let mut chunks = Vec::with_capacity(chunk_count as usize);
            for i in 0..chunk_count {
                let start = i * CHUNK_SIZE;
                let end = std::cmp::min(start + CHUNK_SIZE, content_length) - 1;
                chunks.push(MediaChunk {
                    start,
                    end,
                    completed: false,
                });
            }

            self.content_length = content_length;
            self.chunks = chunks;
        }

        AudioPrepareOutcome::Prepared { requested, actual }
    }

    pub async fn prepare_audio_zone(
        &mut self,
        app: &AppHandle,
        cdns: Vec<String>,
    ) -> eyre::Result<()> {
        let bili_client = app.get_bili_client();
        let url_with_content_length = bili_client.get_url_with_content_length(cdns).await;
        self.prepare_audio_zone_from_probed(&url_with_content_length)
    }

    pub(crate) fn prepare_audio_zone_from_probed(
        &mut self,
        url_with_content_length: &[(String, u64)],
    ) -> eyre::Result<()> {
        let valid: Vec<&(String, u64)> = url_with_content_length
            .iter()
            .filter(|(_, len)| *len > 0)
            .collect();
        if valid.is_empty() {
            return Err(eyre!("探测音频流大小失败，所有CDN地址均不可用"));
        }

        let (url, content_length) = valid
            .iter()
            .find(|(url, _)| url.starts_with("https://upos-"))
            .copied()
            .unwrap_or(valid[0])
            .clone();

        self.url = url;
        if self.content_length != content_length {
            let chunk_count = content_length.div_ceil(CHUNK_SIZE);

            #[allow(clippy::cast_possible_truncation)]
            let mut chunks = Vec::with_capacity(chunk_count as usize);
            for i in 0..chunk_count {
                let start = i * CHUNK_SIZE;
                let end = std::cmp::min(start + CHUNK_SIZE, content_length) - 1;
                chunks.push(MediaChunk {
                    start,
                    end,
                    completed: false,
                });
            }

            self.content_length = content_length;
            self.chunks = chunks;
        }

        Ok(())
    }

    pub fn mark_uncompleted(&mut self) {
        self.completed = false;
        self.chunks.iter_mut().for_each(|chunk| {
            chunk.completed = false;
        });
        self.skipped = false;
    }

    pub fn is_completed(&self) -> bool {
        !self.selected || self.completed
    }

    #[allow(clippy::too_many_lines)]
    #[instrument(level = "error", skip_all)]
    pub async fn process(
        &self,
        download_task: &Arc<DownloadTask>,
        progress: &DownloadProgress,
    ) -> eyre::Result<()> {
        let (episode_dir, filename) = (&progress.episode_dir, &progress.filename);
        let audio_task = progress.audio_task.clone();
        let is_raw_flac = progress.is_raw_flac_source();
        let raw_ext = if is_raw_flac { "flac" } else { "m4a" };

        let raw_audio_path = episode_dir.join(format!("{filename}.{raw_ext}"));
        let file_exist_action = download_task.app.get_config().read().file_exist_action;
        if !progress.audio_process_task.selected
            && file_exist_action == FileExistAction::Skip
            && raw_audio_path.exists()
        {
            tracing::debug!("音频文件已存在，跳过下载");
            download_task.update_progress(|p| {
                p.audio_task.skipped = true;
                p.audio_task.completed = true;
            });
            return Ok(());
        }

        let temp_file_path = episode_dir.join(format!(
            "{filename}.{raw_ext}.com.lanyeeee.bilibili-video-downloader"
        ));

        let should_reuse_temp_file = temp_file_path
            .metadata()
            .map(|m| m.len() == audio_task.content_length)
            .unwrap_or(false);

        let file = if should_reuse_temp_file {
            // 如果临时文件可以重用，则直接打开它
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(&temp_file_path)?
        } else {
            // 如果临时文件不能重用，则创建个新的
            let file = File::create(&temp_file_path)?;
            file.allocate(audio_task.content_length)?;
            file
        };
        let file = Arc::new(Mutex::new(file));

        let chunk_count = audio_task.chunks.len();

        let mut join_set = JoinSet::new();
        for (chunk_index, chunk) in audio_task.chunks.iter().enumerate() {
            if chunk.completed {
                continue;
            }

            let (start, end) = (chunk.start, chunk.end);

            let download_chunk_task = DownloadChunkTask {
                download_task: download_task.clone(),
                start,
                end,
                url: audio_task.url.clone(),
                file: file.clone(),
                chunk_index,
            };

            let chunk_order = chunk_index + 1;
            let chunk_task = async move {
                download_chunk_task.process().await.wrap_err(format!(
                    "分片`{chunk_order}/{chunk_count}`下载失败({start}-{end})"
                ))
            };
            join_set.spawn(chunk_task.in_current_span());
        }

        while let Some(join_result) = join_set.join_next().await {
            let Ok(download_audio_result) = join_result else {
                continue;
            };

            match download_audio_result {
                Ok(i) => download_task.update_progress(|p| p.audio_task.chunks[i].completed = true),
                Err(err) => {
                    let err_title = "音频的一个分片下载失败";
                    let message = err.to_message();
                    tracing::error!(err_title, message);
                }
            }
        }

        let download_completed = download_task
            .progress
            .read()
            .audio_task
            .chunks
            .iter()
            .all(|chunk| chunk.completed);
        if !download_completed {
            return Err(eyre!(
                "音频文件`{}`有分片未下载完成，[继续]可以跳过已下载分片断点续传",
                temp_file_path.display()
            ));
        }

        let is_audio_file_complete = if is_raw_flac {
            utils::is_flac_complete(&temp_file_path, audio_task.content_length).wrap_err(format!(
                "检查FLAC音频文件`{}`是否完整失败",
                temp_file_path.display()
            ))?
        } else {
            utils::is_mp4_complete(&temp_file_path).wrap_err(format!(
                "检查音频文件`{}`是否完整失败",
                temp_file_path.display()
            ))?
        };

        if !is_audio_file_complete {
            download_task.update_progress(|p| p.audio_task.mark_uncompleted());
            return Err(eyre!(
                "音频文件`{}`不完整，[继续]会重新下载所有分片",
                temp_file_path.display()
            ));
        }

        // 重命名临时文件
        if raw_audio_path.exists() {
            std::fs::remove_file(&raw_audio_path).wrap_err(format!(
                "删除已存在的音频文件`{}`失败",
                raw_audio_path.display()
            ))?;
        }
        std::fs::rename(&temp_file_path, &raw_audio_path).wrap_err(format!(
            "将临时文件`{}`重命名为`{}`失败",
            temp_file_path.display(),
            raw_audio_path.display()
        ))?;

        download_task.update_progress(|p| p.audio_task.completed = true);

        Ok(())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct MediaForPrepare {
    pub id: i64,
    pub url_with_content_length: Vec<(String, u64)>,
}

fn select_exact_match_media(
    audio_task: &AudioTask,
    medias: &[MediaForPrepare],
) -> Option<MediaForPrepare> {
    let media = medias.iter().find(|m| {
        let quality: AudioQuality = m.id.into();
        quality == audio_task.audio_quality
    });

    media.cloned()
}

fn select_media_by_priority(
    quality_priority: &[AudioQuality],
    medias: &[MediaForPrepare],
) -> Option<MediaForPrepare> {
    let priority_map: HashMap<&AudioQuality, usize> = quality_priority
        .iter()
        .enumerate()
        .map(|(index, quality)| (quality, index))
        .collect();

    let media = medias.iter().min_by_key(|media| {
        let quality: AudioQuality = media.id.into();
        priority_map.get(&quality).unwrap_or(&usize::MAX)
    });

    media.cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_audio_zone_from_probed_uses_probed_length_and_prefers_upos() {
        let mut task = AudioTask {
            selected: true,
            ..Default::default()
        };

        let probed = vec![
            ("https://mcdn.example.com/audio.m4a".to_string(), 5_000_000),
            (
                "https://upos-sz-mirrorcos.bilivideo.com/ugaxcode/test-320k.m4a".to_string(),
                5_000_000,
            ),
        ];
        task.prepare_audio_zone_from_probed(&probed).unwrap();
        assert_eq!(
            task.url,
            "https://upos-sz-mirrorcos.bilivideo.com/ugaxcode/test-320k.m4a"
        );
        assert_eq!(task.content_length, 5_000_000);
        assert_eq!(task.chunks.len(), 3); // ceil(5MB / 2MB) = 3 chunks
        assert_eq!(task.chunks[0].start, 0);
        assert_eq!(task.chunks[2].end, 4_999_999);

        // Rejects empty / zero-length probed results
        let mut empty_task = AudioTask::default();
        assert!(empty_task.prepare_audio_zone_from_probed(&[]).is_err());
        assert!(
            empty_task
                .prepare_audio_zone_from_probed(&[("https://upos.example/a.m4a".to_string(), 0)])
                .is_err()
        );
    }
}
