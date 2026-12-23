use std::{
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use eyre::{OptionExt, WrapErr, eyre};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tracing::instrument;
use uuid::Uuid;

use crate::{
    bili_client::AudioStreamError,
    config::{AudioOutputFormat, Config, DownloadMode, FileExistAction},
    downloader::{
        download_task::DownloadTask,
        tasks::{
            audio_process_task::{AudioProcessOutcome, AudioProcessTask, TempFileGuard},
            audio_task::{AudioPrepareOutcome, AudioTask},
            cover_task::{CoverTask, is_avif_bytes, is_ffmpeg_supported_cover_file},
            danmaku_task::DanmakuTask,
            json_task::JsonTask,
            lyric_task::LyricTask,
            nfo_task::NfoTask,
            subtitle_task::SubtitleTask,
            video_process_task::VideoProcessTask,
            video_task::VideoTask,
        },
    },
    events::DownloadEvent,
    extensions::AppHandleExt,
    plugin::hook_context::{
        AfterPrepareContext, BeforeVideoProcessContext, HookContext, OnCompletedContext,
    },
    types::{
        audio_info::{AudioMenuInfo, AudioSingleSearchResult, AudioSongInfo},
        audio_quality::AudioQuality,
        audio_zone_quality::AudioZoneQuality,
        bangumi_info::BangumiInfo,
        cheese_info::CheeseInfo,
        codec_type::CodecType,
        create_download_task_params::AudioMenuSongItem,
        fav_info::MediaInFav,
        normal_info::{NormalInfo, UgcSeason},
        restart_download_task_params::RestartDownloadTaskParams,
        task_fail_reason::TaskFailReason,
        task_notice::TaskNotice,
        video_quality::VideoQuality,
    },
};

use super::{episode_type::EpisodeType, fmt_params::FmtParams};

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct DownloadProgress {
    pub task_id: String,
    pub episode_type: EpisodeType,
    pub aid: i64,
    pub bvid: Option<String>,
    pub cid: i64,
    pub ep_id: Option<i64>,
    pub duration: u64,
    pub pub_ts: i64,
    pub collection_title: String,
    pub part_title: Option<String>,
    pub part_order: Option<i64>,
    pub episode_title: String,
    pub episode_order: i64,
    pub up_name: Option<String>,
    pub up_uid: Option<i64>,
    pub up_avatar: Option<String>,
    pub episode_dir: PathBuf,
    pub filename: String,
    pub video_task: VideoTask,
    pub audio_task: AudioTask,
    pub video_process_task: VideoProcessTask,
    pub audio_process_task: AudioProcessTask,
    pub subtitle_task: SubtitleTask,
    pub danmaku_task: DanmakuTask,
    pub cover_task: CoverTask,
    pub nfo_task: NfoTask,
    pub json_task: JsonTask,
    pub lyric_task: LyricTask,
    pub song_id: Option<i64>,
    pub audio_singer: Option<String>,
    pub audio_zone_quality: Option<AudioZoneQuality>,
    pub create_ts: u64,
    pub completed_ts: Option<u64>,
    pub is_drm: bool,
    pub is_preview: bool,
    pub fail_reason: Option<TaskFailReason>,
    pub notices: Vec<TaskNotice>,
    pub fav_title: Option<String>,
    /// Actual stream duration in microseconds captured from media_url (`timelength` / `dash.duration`).
    /// Skipped from serde & specta so `src/bindings.ts` and persisted JSON remain unchanged.
    #[serde(skip)]
    #[specta(skip)]
    pub runtime_duration_us: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevealOutputPlan {
    RevealFile {
        path: PathBuf,
        filename: String,
    },
    OpenDir {
        dir: PathBuf,
        expected_filename: String,
    },
    DirMissing {
        expected_filename: String,
    },
}

impl DownloadProgress {
    #[instrument(level = "error", skip_all)]
    pub fn from_normal(
        app: &AppHandle,
        info: &NormalInfo,
        aid: i64,
        cid: Option<i64>,
        fav_title: Option<String>,
    ) -> eyre::Result<Vec<Self>> {
        let config = app.get_config().read().clone();

        if let Some(ugc_season) = &info.ugc_season {
            create_normal_progresses_for_season(ugc_season, info, aid, cid, &config, fav_title)
        } else {
            create_normal_progresses_for_single(info, cid, &config, fav_title)
        }
    }

    #[allow(clippy::cast_possible_wrap)]
    #[instrument(level = "error", skip_all)]
    pub fn from_bangumi(app: &AppHandle, info: &BangumiInfo, ep_id: i64) -> eyre::Result<Self> {
        let (episode, episode_order) = info.get_episode_with_order(ep_id)?;
        let Some(duration) = episode.duration else {
            return Err(eyre!("duration为None"));
        };
        // 将毫秒转换为秒
        let duration = duration / 1000;

        let config = app.get_config().read().clone();

        let tasks = Tasks::new(&config, &episode.cover);
        let (up_name, up_uid, up_avatar) = if let Some(up_info) = &info.up_info {
            (
                Some(up_info.uname.clone()),
                Some(up_info.mid),
                Some(up_info.avatar.clone()),
            )
        } else {
            (None, None, None)
        };

        let create_ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();

        let progress = Self {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Bangumi,
            aid: episode.aid,
            bvid: episode.bvid.clone(),
            cid: episode.cid,
            ep_id: Some(episode.id),
            duration,
            pub_ts: episode.pub_time,
            collection_title: info.title.clone(),
            part_title: None,
            part_order: None,
            episode_title: episode.show_title.clone().unwrap_or(episode.title.clone()),
            episode_order,
            up_name,
            up_uid,
            up_avatar,
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: None,
            runtime_duration_us: None,
        };

        Ok(progress)
    }

    #[instrument(level = "error", skip_all)]
    pub fn from_cheese(app: &AppHandle, info: &CheeseInfo, ep_id: i64) -> eyre::Result<Self> {
        let episode = info
            .episodes
            .iter()
            .find(|ep| ep.id == ep_id)
            .ok_or_eyre("找不到ep_id对应的课程")?;

        let config = app.get_config().read().clone();

        let tasks = Tasks::new(&config, &episode.cover);

        let create_ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();

        let progress = Self {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Cheese,
            aid: episode.aid,
            bvid: None,
            cid: episode.cid,
            ep_id: Some(episode.id),
            duration: episode.duration,
            pub_ts: episode.release_date,
            collection_title: info.title.clone(),
            part_title: None,
            part_order: None,
            episode_title: episode.title.clone(),
            episode_order: episode.index,
            up_name: Some(info.up_info.uname.clone()),
            up_uid: Some(info.up_info.mid),
            up_avatar: Some(info.up_info.avatar.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: None,
            runtime_duration_us: None,
        };

        Ok(progress)
    }

    #[instrument(level = "error", skip_all)]
    pub fn from_audio_single(
        app: &AppHandle,
        song: &AudioSongInfo,
        audio_zone_quality: Option<AudioZoneQuality>,
    ) -> eyre::Result<Self> {
        let config = app.get_config().read().clone();
        create_audio_single_progress(&config, song, audio_zone_quality)
    }

    #[instrument(level = "error", skip_all)]
    pub fn from_audio_menu(
        app: &AppHandle,
        menu_info: &AudioMenuInfo,
        songs: &[AudioMenuSongItem],
        audio_zone_quality: Option<AudioZoneQuality>,
    ) -> eyre::Result<Vec<Self>> {
        let config = app.get_config().read().clone();
        create_audio_menu_progresses(&config, menu_info, songs, audio_zone_quality)
    }

    #[instrument(level = "error", skip_all)]
    pub fn from_audio_fav(
        app: &AppHandle,
        fav_title: &str,
        medias: &[MediaInFav],
        audio_zone_quality: Option<AudioZoneQuality>,
    ) -> eyre::Result<Vec<Self>> {
        let config = app.get_config().read().clone();
        create_audio_fav_progresses(&config, fav_title, medias, audio_zone_quality)
    }

    #[instrument(level = "error", skip_all)]
    #[allow(clippy::too_many_lines)]
    pub async fn process(&mut self, download_task: &Arc<DownloadTask>) -> eyre::Result<()> {
        let app = &download_task.app;
        self.fail_reason = None;
        download_task.update_progress(|p| p.fail_reason = None);

        let _ = DownloadEvent::ProgressPreparing {
            task_id: self.task_id.clone(),
        }
        .emit(app);

        self.prepare(app).await.wrap_err("准备下载失败")?;

        let progress_before_hook = self.clone();
        app.get_plugin_manager()
            .run_hook(HookContext::AfterPrepare(AfterPrepareContext::new(self)))
            .await?;
        if *self != progress_before_hook {
            download_task.update_progress(|p| *p = self.clone());
        }

        self.completed_ts = None; // 重置完成时间戳
        download_task.update_progress(|p| *p = self.clone());

        std::fs::create_dir_all(&self.episode_dir)
            .wrap_err(format!("创建目录`{}`失败", self.episode_dir.display()))?;

        // Sweep any leftover stale temp files from a crashed/interrupted previous run
        cleanup_stale_audio_temp_files(&self.episode_dir, &self.filename);

        // F4 Bug 3: AudioOnly 模式下按最终输出文件扩展名判断是否跳过下载和后处理
        let file_exist_action = app.get_config().read().file_exist_action;
        if self.try_skip_existing_audio_output(file_exist_action) {
            tracing::debug!("目标音频文件已存在，跳过音频下载与后处理");
            let audio_task = self.audio_task.clone();
            let audio_process_task = self.audio_process_task.clone();
            download_task.update_progress(|p| {
                p.audio_task = audio_task;
                p.audio_process_task = audio_process_task;
            });
        }

        let mut player_info = None;
        let mut episode_info = None;

        if !self.video_task.is_completed() && self.video_task.content_length != 0 {
            self.video_task
                .process(download_task, self)
                .await
                .wrap_err("下载视频文件失败")?;
            self.video_task.completed = true;
            tracing::debug!("视频下载任务完成");
        }

        if !self.audio_task.is_completed() && self.audio_task.content_length != 0 {
            self.audio_task
                .process(download_task, self)
                .await
                .wrap_err("下载音频文件失败")?;
            self.audio_task.completed = true;
            tracing::debug!("音频下载任务完成");
        }

        let progress_before_hook = self.clone();
        app.get_plugin_manager()
            .run_hook(HookContext::BeforeVideoProcess(
                BeforeVideoProcessContext::new(self),
            ))
            .await?;
        if *self != progress_before_hook {
            download_task.update_progress(|p| *p = self.clone());
        }

        let video_process_task_is_completed = self.video_process_task.is_completed();
        if self.is_drm && !video_process_task_is_completed {
            self.video_process_task.skipped = true;
            self.video_process_task.completed = true;
            download_task.update_progress(|p| {
                p.video_process_task.skipped = true;
                p.video_process_task.completed = true;
            });
            tracing::debug!("受版权保护(DRM)，无法处理，已跳过视频处理任务");
        } else if !video_process_task_is_completed {
            let will_skip = VideoProcessTask::should_skip_for_progress(self);
            self.video_process_task
                .process(download_task, self, &mut player_info)
                .await
                .wrap_err("视频处理失败")?;
            if will_skip {
                self.video_process_task.skipped = true;
            }
            self.video_process_task.completed = true;
            tracing::debug!("视频处理任务完成");
        }

        if !self.audio_process_task.is_completed() {
            let (cover_path, _temp_cover_guard) =
                self.prefetch_cover_for_audio_process(download_task).await;
            let audio_process_task = self.audio_process_task.clone();
            let outcome = audio_process_task
                .process(download_task, self, cover_path.as_deref())
                .await
                .wrap_err("音频后处理失败")?;
            if outcome == AudioProcessOutcome::Interrupted {
                tracing::debug!("音频后处理被中断，提前退出下载流程");
                return Ok(());
            }
            tracing::debug!("音频后处理任务完成");
        }

        if !self.lyric_task.is_completed() {
            let mut lyric_task = self.lyric_task.clone();
            lyric_task
                .process(download_task, self, &mut episode_info)
                .await
                .wrap_err("下载歌词失败")?;
            self.lyric_task = lyric_task;
            tracing::debug!("歌词下载任务完成");
        }

        if !self.danmaku_task.is_completed() {
            self.danmaku_task
                .process(download_task, self)
                .await
                .wrap_err("下载弹幕失败")?;
            self.danmaku_task.completed = true;
            tracing::debug!("弹幕下载任务完成");
        }

        if !self.subtitle_task.is_completed() {
            self.subtitle_task
                .process(download_task, self, &mut player_info)
                .await
                .wrap_err("下载字幕失败")?;
            self.subtitle_task.completed = true;
            tracing::debug!("字幕下载任务完成");
        }

        if !self.cover_task.is_completed() {
            let _ = self
                .cover_task
                .process(download_task, self)
                .await
                .wrap_err("下载封面失败")?;
            self.cover_task.completed = true;
            tracing::debug!("封面下载任务完成");
        }

        if !self.nfo_task.is_completed() {
            self.nfo_task
                .process(download_task, self, &mut episode_info)
                .await
                .wrap_err("下载NFO失败")?;
            self.nfo_task.completed = true;
            tracing::debug!("NFO下载任务完成");
        }

        if !self.json_task.is_completed() {
            self.json_task
                .process(download_task, self, &mut episode_info)
                .await
                .wrap_err("下载JSON元数据失败")?;
            self.json_task.completed = true;
            tracing::debug!("JSON元数据下载任务完成");
        }

        let completed_ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .ok();
        if let Some(completed_ts) = completed_ts {
            self.completed_ts = Some(completed_ts);
            download_task.update_progress(|p| p.completed_ts = Some(completed_ts));
        }

        let progress_before_hook = self.clone();
        app.get_plugin_manager()
            .run_hook(HookContext::OnCompleted(OnCompletedContext::new(self)))
            .await?;
        if *self != progress_before_hook {
            download_task.update_progress(|p| *p = self.clone());
        }

        Ok(())
    }

    async fn prefetch_cover_for_audio_process(
        &mut self,
        download_task: &Arc<DownloadTask>,
    ) -> (Option<PathBuf>, Option<TempFileGuard>) {
        // M-4: Only prefetch cover before AudioProcessTask when embed_cover is enabled.
        if !self.audio_process_task.embed_cover {
            return (None, None);
        }

        let mut cover_path = None;
        let mut temp_guard = None;

        // If user also opted to save a separate cover file, run cover_task early and reuse it
        // without downloading twice; any download failure degrades gracefully with a warning.
        if self.cover_task.selected {
            if !self.cover_task.is_completed() {
                match self.cover_task.process(download_task, self).await {
                    Ok(saved_path) => {
                        self.cover_task.completed = true;
                        tracing::debug!("封面下载任务完成（已提前执行以供音频内嵌复用）");
                        if is_ffmpeg_supported_cover_file(&saved_path) {
                            cover_path = Some(saved_path);
                        } else {
                            tracing::warn!(
                                "封面文件`{}`为FFmpeg不支持的格式（如AVIF），已跳过音频封面内嵌",
                                saved_path.display()
                            );
                            return (None, None);
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            "提前下载封面失败，将继续执行音频后处理（不含封面）: {err:#}"
                        );
                        return (None, None);
                    }
                }
            } else if let Some(existing_path) =
                CoverTask::find_existing_cover_path(&self.episode_dir, &self.filename)
            {
                if is_ffmpeg_supported_cover_file(&existing_path) {
                    cover_path = Some(existing_path);
                } else {
                    tracing::warn!(
                        "已有封面文件`{}`为FFmpeg不支持的格式（如AVIF），已跳过音频封面内嵌",
                        existing_path.display()
                    );
                    return (None, None);
                }
            }
        }

        if cover_path.is_none() && !self.cover_task.url.is_empty() {
            let bili_client = download_task.app.get_bili_client();
            let mut fetched = bili_client
                .get_cover_data_and_ext(&self.cover_task.url)
                .await;
            if fetched.is_err() {
                // Retry once on transient network error
                fetched = bili_client
                    .get_cover_data_and_ext(&self.cover_task.url)
                    .await;
            }

            match fetched {
                Ok((cover_data, ext)) => {
                    if ext.eq_ignore_ascii_case("avif") || is_avif_bytes(&cover_data) {
                        tracing::warn!(
                            "检测到AVIF格式封面，当前内置FFmpeg不支持AVIF解码，已跳过音频封面内嵌"
                        );
                    } else {
                        let temp_path = self.episode_dir.join(format!(
                            "{}.cover.tmp.{}.{ext}",
                            self.filename,
                            Uuid::new_v4()
                        ));
                        if let Err(err) = std::fs::write(&temp_path, cover_data) {
                            tracing::warn!(
                                "写入临时封面文件`{}`失败，将继续执行音频后处理（不含封面）: {err}",
                                temp_path.display()
                            );
                        } else {
                            let guard = TempFileGuard::new(temp_path.clone());
                            cover_path = Some(temp_path);
                            temp_guard = Some(guard);
                        }
                    }
                }
                Err(err) => {
                    tracing::warn!(
                        "下载音频内嵌封面失败，将继续执行音频后处理（不含封面）: {err:#}"
                    );
                }
            }
        }

        (cover_path, temp_guard)
    }

    #[instrument(level = "error", skip_all)]
    async fn prepare(&mut self, app: &AppHandle) -> eyre::Result<()> {
        let video_selected = self.video_task.selected;
        let video_completed = self.video_task.completed;
        let audio_selected = self.audio_task.selected;
        let audio_completed = self.audio_task.completed;

        let need_prepare_video = video_selected && !video_completed;
        let need_prepare_audio = audio_selected && !audio_completed;

        if !need_prepare_video && !need_prepare_audio {
            // 如果视频和音频都不需要准备（例如已下载完音频、仅需恢复后处理），同步输出格式并更新格式化字段
            self.sync_audio_output_format_and_dolby_notice();
            self.update_fmt_fields(app)
                .wrap_err("更新需要格式化的字段失败")?;
            return Ok(());
        }

        let bili_client = app.get_bili_client();

        match self.episode_type {
            EpisodeType::Normal => {
                let Some(bvid) = &self.bvid else {
                    return Err(eyre!("progress中的bvid为None，无法获取视频链接"));
                };
                let media_url = bili_client
                    .get_normal_url(bvid, self.cid)
                    .await
                    .wrap_err("获取视频链接失败")?;

                self.is_preview = !media_url.durl.is_empty() && media_url.dash.video.is_empty();
                self.runtime_duration_us =
                    resolve_stream_duration_us(media_url.timelength, Some(media_url.dash.duration));

                if need_prepare_video {
                    self.video_task.prepare_normal(app, &media_url).await?;
                }

                if need_prepare_audio {
                    let outcome = self.audio_task.prepare_normal(app, &media_url).await;
                    self.apply_audio_prepare_outcome(outcome)?;
                }
            }
            EpisodeType::Bangumi => {
                let media_url = bili_client
                    .get_bangumi_url(self.cid)
                    .await
                    .wrap_err("获取番剧视频链接失败")?;

                self.is_drm = media_url.is_drm;
                self.is_preview = media_url.is_preview != 0;
                self.runtime_duration_us = resolve_stream_duration_us(
                    media_url.timelength,
                    media_url.dash.as_ref().map(|d| d.duration),
                );
                self.check_audio_only_drm()?;

                if need_prepare_video {
                    self.video_task.prepare_bangumi(app, &media_url).await?;
                }

                if need_prepare_audio {
                    let outcome = self.audio_task.prepare_bangumi(app, &media_url).await;
                    self.apply_audio_prepare_outcome(outcome)?;
                }
            }
            EpisodeType::Cheese => {
                let Some(ep_id) = self.ep_id else {
                    return Err(eyre!("progress中的ep_id为None，无法获取课程视频链接"));
                };
                let media_url = bili_client
                    .get_cheese_url(ep_id)
                    .await
                    .wrap_err("获取课程视频链接失败")?;

                self.is_drm = media_url.is_drm;
                self.is_preview = media_url.is_preview != 0;
                self.runtime_duration_us = resolve_stream_duration_us(
                    media_url.timelength,
                    media_url.dash.as_ref().map(|d| d.duration),
                );
                self.check_audio_only_drm()?;

                if need_prepare_video {
                    self.video_task.prepare_cheese(app, &media_url).await?;
                }

                if need_prepare_audio {
                    let outcome = self.audio_task.prepare_cheese(app, &media_url).await;
                    self.apply_audio_prepare_outcome(outcome)?;
                }
            }
            EpisodeType::Audio => {
                let song_id = self
                    .song_id
                    .ok_or_eyre("progress中的song_id为None，无法获取音频区链接")?;

                // Always verify playability before fetching the stream URL.
                // Singer / lyric / cover may already be present (single-song search),
                // but offlined / is_cacheable / preview-only still have to be checked.
                // songs/playing and web/song/info also map 4511001 / 7201006 to Offlined.
                let song_info = bili_client
                    .get_audio_song_info(song_id)
                    .await
                    .wrap_err("获取音频详情失败")?;
                if let Some(reason) = audio_search_fail_reason(&song_info, song_id) {
                    self.fail_reason = Some(reason.clone());
                    return Err(match &song_info {
                        AudioSingleSearchResult::Available { song } => {
                            audio_song_fail_error(song, &reason)
                        }
                        AudioSingleSearchResult::Offlined { .. }
                        | AudioSingleSearchResult::NotFound { .. } => {
                            eyre!("该音频(au{song_id})已下架或不存在")
                        }
                    });
                }
                if let AudioSingleSearchResult::Available { song } = &song_info {
                    self.hydrate_from_audio_song_info(song);
                }

                if need_prepare_audio {
                    let requested = self.audio_zone_quality.unwrap_or(AudioZoneQuality::Unknown);
                    let stream_url =
                        match bili_client.get_audio_stream_url(song_id, requested).await {
                            Ok(stream_url) => stream_url,
                            Err(AudioStreamError::Offlined(sid)) => {
                                self.fail_reason =
                                    Some(TaskFailReason::AudioOfflined { song_id: sid });
                                return Err(eyre!("该音频(au{sid})已下架或不存在"));
                            }
                            Err(AudioStreamError::Unplayable) => {
                                self.fail_reason = Some(TaskFailReason::AudioUnplayable);
                                return Err(eyre!("该音频仅支持试听或暂无可用音频流"));
                            }
                            Err(AudioStreamError::Other(err)) => {
                                return Err(err.wrap_err("获取音频区音频流链接失败"));
                            }
                        };

                    let actual = stream_url.actual_quality();
                    self.apply_audio_zone_quality_outcome(requested, actual);
                    self.audio_task
                        .prepare_audio_zone(app, stream_url.cdns)
                        .await
                        .wrap_err("准备音频区下载分片失败")?;
                    self.sync_audio_output_format_and_dolby_notice();
                }
            }
        }

        self.update_fmt_fields(app)
            .wrap_err("更新需要格式化的字段失败")?;

        Ok(())
    }

    pub fn is_raw_flac_source(&self) -> bool {
        self.episode_type == EpisodeType::Audio
            && self.audio_zone_quality == Some(AudioZoneQuality::AudioLossless)
    }

    pub fn hydrate_from_audio_song_info(&mut self, song: &AudioSongInfo) {
        if self.audio_singer.is_none() {
            let trimmed = song.author.trim();
            if !trimmed.is_empty() {
                self.audio_singer = Some(trimmed.to_string());
            }
        }
        if self.up_name.as_deref().is_none_or(str::is_empty) && !song.uname.is_empty() {
            self.up_name = Some(song.uname.clone());
        }
        if self.up_uid.is_none() && song.uid > 0 {
            self.up_uid = Some(song.uid);
        }
        if self.up_avatar.as_deref().is_none_or(str::is_empty) && !song.up_avatar.is_empty() {
            self.up_avatar = Some(song.up_avatar.clone());
        }
        if self.cover_task.url.is_empty() && !song.cover.is_empty() {
            self.cover_task.url = song.cover.clone();
        }
        if self.duration == 0 && song.duration > 0 {
            self.duration = song.duration;
        }
        if self.pub_ts == 0 && song.pub_ts > 0 {
            self.pub_ts = song.pub_ts;
        }
        if self.aid == 0
            && let Some(aid) = song.aid
        {
            self.aid = aid;
        }
        if self.bvid.is_none() && song.bvid.is_some() {
            self.bvid = song.bvid.clone();
        }
        if self.lyric_task.url.is_none() {
            if let Some(url) = &song.lyric_url {
                self.lyric_task.url = Some(url.clone());
                self.lyric_task.no_lyric = false;
            } else {
                self.lyric_task.no_lyric = true;
            }
        }
    }

    pub fn apply_audio_zone_quality_outcome(
        &mut self,
        requested: AudioZoneQuality,
        actual: AudioZoneQuality,
    ) {
        self.audio_zone_quality = Some(actual);
        if requested == AudioZoneQuality::AudioLossless && actual != AudioZoneQuality::AudioLossless
        {
            self.push_notice(TaskNotice::VipQualityFallback { requested, actual });
        }
    }

    pub fn effective_audio_duration_us(&self) -> u64 {
        if let Some(us) = self.runtime_duration_us.filter(|&us| us > 0) {
            return us;
        }
        if self.is_preview {
            return 0;
        }
        self.duration.saturating_mul(1_000_000)
    }

    pub fn is_audio_only(&self) -> bool {
        !self.video_task.selected && self.audio_task.selected
    }

    pub fn push_notice(&mut self, notice: TaskNotice) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    pub fn check_audio_only_drm(&mut self) -> eyre::Result<()> {
        if self.is_drm && self.is_audio_only() {
            self.fail_reason = Some(TaskFailReason::DrmProtected);
            return Err(eyre!("该资源受版权保护(DRM)，无法在纯音频模式下下载"));
        }
        Ok(())
    }

    pub fn sync_audio_output_format_and_dolby_notice(&mut self) {
        if !self.audio_process_task.selected {
            return;
        }
        if self.audio_task.audio_quality == AudioQuality::AudioDolby
            && matches!(
                self.audio_process_task.output_format,
                AudioOutputFormat::Mp3 | AudioOutputFormat::Flac
            )
        {
            self.audio_process_task.actual_output_format = Some(AudioOutputFormat::Original);
            self.push_notice(TaskNotice::DolbyKeptOriginal);
        } else {
            self.audio_process_task.actual_output_format =
                Some(self.audio_process_task.output_format);
        }
    }

    pub fn apply_audio_prepare_outcome(
        &mut self,
        outcome: AudioPrepareOutcome,
    ) -> eyre::Result<()> {
        match outcome {
            AudioPrepareOutcome::NoAudioTrack => {
                if self.is_audio_only() {
                    self.fail_reason = Some(TaskFailReason::NoAudioTrack);
                    return Err(eyre!("该视频没有独立的音频轨道，无法使用纯音频模式下载"));
                }
                self.audio_task.skipped = true;
                self.audio_task.completed = true;
                Ok(())
            }
            AudioPrepareOutcome::Prepared { requested, actual } => {
                if requested != AudioQuality::Unknown && requested != actual {
                    self.push_notice(TaskNotice::QualityFallback { requested, actual });
                }
                self.sync_audio_output_format_and_dolby_notice();
                Ok(())
            }
        }
    }

    pub fn try_skip_existing_audio_output(&mut self, file_exist_action: FileExistAction) -> bool {
        // B-3: Never skip post-processing when `audio_task` is already completed (e.g., resuming
        // an Original/Dolby task whose `.m4a` finished downloading before tag/cover embedding).
        if file_exist_action != FileExistAction::Skip
            || !self.audio_process_task.selected
            || self.audio_task.completed
        {
            return false;
        }
        let target_ext = self.target_audio_ext();
        let final_filename = format!("{}.{target_ext}", self.filename);
        let final_path = self.episode_dir.join(&final_filename);
        if !final_path.is_file() {
            return false;
        }

        self.audio_task.skipped = true;
        self.audio_task.completed = true;
        self.audio_process_task.skipped = true;
        self.audio_process_task.completed = true;
        self.audio_process_task.output_filename = Some(final_filename);
        true
    }

    #[instrument(level = "error", skip_all)]
    fn update_fmt_fields(&mut self, app: &AppHandle) -> eyre::Result<()> {
        let fmt_params = self.create_fmt_params();

        let config = app.get_config().read().clone();
        let (episode_dir, filename) = fmt_params.get_episode_dir_and_filename(&config)?;

        self.episode_dir = episode_dir;
        self.filename = filename;

        Ok(())
    }

    fn create_fmt_params(&self) -> FmtParams {
        FmtParams {
            task_id: self.task_id.clone(),
            episode_type: self.episode_type,
            aid: self.aid,
            bvid: self.bvid.clone(),
            cid: self.cid,
            ep_id: self.ep_id,
            duration: self.duration,
            pub_ts: self.pub_ts,
            collection_title: self.collection_title.clone(),
            episode_title: self.episode_title.clone(),
            episode_order: self.episode_order,
            part_title: self.part_title.clone(),
            part_order: self.part_order,
            up_name: self.up_name.clone(),
            up_uid: self.up_uid,
            create_ts: self.create_ts,
            video_quality: self.video_task.video_quality,
            codec_type: self.video_task.codec_type,
            audio_quality: self.audio_task.audio_quality,
            song_id: self.song_id,
            audio_singer: self.audio_singer.clone(),
            audio_zone_quality: self.audio_zone_quality,
        }
    }

    #[instrument(level = "error", skip_all)]
    pub fn save(&self, app: &AppHandle, allow_create: bool) -> eyre::Result<()> {
        let progress = self.clone();
        let file_name = format!("{}.json", progress.task_id);

        let app_data_dir = app.path().app_data_dir()?;
        let tasks_dir = app_data_dir.join(".下载任务");
        std::fs::create_dir_all(&tasks_dir)?;

        let save_path = tasks_dir.join(file_name);
        if !allow_create && !save_path.exists() {
            return Ok(());
        }

        let progress_json = serde_json::to_string(&progress)?;
        std::fs::write(save_path, progress_json)?;

        Ok(())
    }

    pub fn is_completed(&self) -> bool {
        self.video_task.is_completed()
            && self.audio_task.is_completed()
            && self.video_process_task.is_completed()
            && self.audio_process_task.is_completed()
            && self.lyric_task.is_completed()
            && self.danmaku_task.is_completed()
            && self.subtitle_task.is_completed()
            && self.cover_task.is_completed()
            && self.nfo_task.is_completed()
            && self.json_task.is_completed()
    }

    pub fn mark_uncompleted(&mut self) {
        self.video_task.mark_uncompleted();
        self.audio_task.mark_uncompleted();
        self.video_process_task.mark_uncompleted();
        self.audio_process_task.mark_uncompleted();
        self.lyric_task.mark_uncompleted();
        self.danmaku_task.mark_uncompleted();
        self.subtitle_task.mark_uncompleted();
        self.cover_task.mark_uncompleted();
        self.nfo_task.mark_uncompleted();
        self.json_task.mark_uncompleted();
        self.fail_reason = None;
        self.notices.clear();
    }

    pub fn target_audio_ext(&self) -> &'static str {
        if self.audio_task.audio_quality == AudioQuality::AudioDolby {
            return "m4a";
        }
        let effective_format = self
            .audio_process_task
            .actual_output_format
            .unwrap_or(self.audio_process_task.output_format);
        match effective_format {
            AudioOutputFormat::Original => {
                if self.is_raw_flac_source() {
                    "flac"
                } else {
                    "m4a"
                }
            }
            AudioOutputFormat::Mp3 => "mp3",
            AudioOutputFormat::Flac => "flac",
        }
    }

    fn expected_output_filename(&self) -> eyre::Result<String> {
        if let Some(output_filename) = self
            .audio_process_task
            .output_filename
            .as_deref()
            .filter(|name| !name.is_empty())
        {
            if !is_safe_single_filename(output_filename) {
                return Err(eyre!("输出文件名包含非法路径成分: {output_filename}"));
            }
            return Ok(output_filename.to_string());
        }

        let ext = if !self.video_task.selected && self.audio_task.selected {
            if self.audio_process_task.selected {
                self.target_audio_ext()
            } else if self.is_raw_flac_source() {
                "flac"
            } else {
                "m4a"
            }
        } else {
            "mp4"
        };
        if self.filename.trim().is_empty() {
            return Ok(String::new());
        }
        let candidate = format!("{}.{ext}", self.filename);
        if !is_safe_single_filename(&candidate) {
            return Err(eyre!("输出文件名包含非法路径成分: {candidate}"));
        }
        Ok(candidate)
    }

    pub fn resolve_output_file(&self) -> eyre::Result<(PathBuf, String)> {
        let filename = self.expected_output_filename()?;
        Ok((self.episode_dir.join(&filename), filename))
    }

    /// Pure, filesystem-safe planning helper for `reveal_task_output` (Major #3).
    /// Rejects path traversal and never resolves relative paths when `episode_dir` is empty.
    pub fn plan_reveal_task_output(&self) -> eyre::Result<RevealOutputPlan> {
        let expected_filename = self.expected_output_filename()?;

        if self.episode_dir.to_string_lossy().trim().is_empty() {
            return Ok(RevealOutputPlan::DirMissing { expected_filename });
        }

        let (output_path, expected_filename) = self.resolve_output_file()?;
        if !expected_filename.is_empty() && output_path.is_file() {
            return Ok(RevealOutputPlan::RevealFile {
                path: output_path,
                filename: expected_filename,
            });
        }

        if self.episode_dir.is_dir() {
            return Ok(RevealOutputPlan::OpenDir {
                dir: self.episode_dir.clone(),
                expected_filename,
            });
        }

        Ok(RevealOutputPlan::DirMissing { expected_filename })
    }

    pub fn apply_restart_params(&mut self, params: &RestartDownloadTaskParams) {
        if self.episode_type == EpisodeType::Audio {
            self.video_task.selected = false;
            self.audio_task.selected = true;
            self.video_process_task.merge_selected = false;
            self.video_process_task.embed_chapter_selected = false;
            self.video_process_task.embed_skip_selected = false;
            self.audio_process_task.selected = true;
            if let Some(quality) = params.audio_zone_quality {
                self.audio_zone_quality = Some(quality);
            }
            if let Some(output_format) = params.audio_output_format {
                self.audio_process_task.output_format = output_format;
            }
            if let Some(mp3_bitrate) = params.audio_mp3_bitrate {
                self.audio_process_task.mp3_bitrate = mp3_bitrate;
            }
            if let Some(embed_metadata) = params.audio_embed_metadata {
                self.audio_process_task.embed_metadata = embed_metadata;
            }
            if let Some(embed_cover) = params.audio_embed_cover {
                self.audio_process_task.embed_cover = embed_cover;
            }
            self.audio_process_task.actual_output_format = None;
            self.audio_process_task.output_filename = None;

            if let Some(download_lyric) = params.download_lyric {
                self.lyric_task.selected = download_lyric;
            }
            self.subtitle_task.selected = false;
            self.danmaku_task.xml_selected = false;
            self.danmaku_task.ass_selected = false;
            self.danmaku_task.json_selected = false;
            self.nfo_task.selected = false;
            self.cover_task.selected = params.cover_task_selected;
            self.json_task.selected = params.json_task_selected;

            self.fail_reason = None;
            self.notices.clear();
            return;
        }
        let (video_selected, audio_selected, is_audio_only) = match params.download_mode {
            Some(DownloadMode::VideoAndAudio) => (true, true, false),
            Some(DownloadMode::VideoOnly) => (true, false, false),
            Some(DownloadMode::AudioOnly) => (false, true, true),
            None => (
                params.video_task_selected,
                params.audio_task_selected,
                !params.video_task_selected && params.audio_task_selected,
            ),
        };

        self.video_task.selected = video_selected;
        self.audio_task.selected = audio_selected;

        if is_audio_only {
            self.video_process_task.merge_selected = false;
            self.video_process_task.embed_chapter_selected = false;
            self.video_process_task.embed_skip_selected = false;
        } else {
            self.video_process_task.merge_selected =
                params.merge_selected && video_selected && audio_selected;
            self.video_process_task.embed_chapter_selected =
                params.embed_chapter_selected && video_selected;
            self.video_process_task.embed_skip_selected =
                params.embed_skip_selected && video_selected;
        }

        self.audio_process_task.selected = is_audio_only;
        if let Some(output_format) = params.audio_output_format {
            self.audio_process_task.output_format = output_format;
        }
        if let Some(mp3_bitrate) = params.audio_mp3_bitrate {
            self.audio_process_task.mp3_bitrate = mp3_bitrate;
        }
        if let Some(embed_metadata) = params.audio_embed_metadata {
            self.audio_process_task.embed_metadata = embed_metadata;
        }
        if let Some(embed_cover) = params.audio_embed_cover {
            self.audio_process_task.embed_cover = embed_cover;
        }
        self.audio_process_task.actual_output_format = None;
        self.audio_process_task.output_filename = None;

        self.subtitle_task.selected = params.subtitle_task_selected;
        self.danmaku_task.xml_selected = params.xml_danmaku_selected;
        self.danmaku_task.ass_selected = params.ass_danmaku_selected;
        self.danmaku_task.json_selected = params.json_danmaku_selected;
        self.cover_task.selected = params.cover_task_selected;
        self.nfo_task.selected = params.nfo_task_selected;
        self.json_task.selected = params.json_task_selected;

        self.video_task.video_quality = params.video_quality;
        self.video_task.codec_type = params.codec_type;
        self.audio_task.audio_quality = params.audio_quality;

        self.fail_reason = None;
        self.notices.clear();
    }
}

#[allow(clippy::too_many_lines)]
#[instrument(level = "error", skip_all)]
fn create_normal_progresses_for_single(
    info: &NormalInfo,
    cid: Option<i64>,
    config: &Config,
    fav_title: Option<String>,
) -> eyre::Result<Vec<DownloadProgress>> {
    let tasks = Tasks::new(config, &info.pic);

    let create_ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();

    if let Some(cid) = cid {
        // 如果有cid，则说明是要下载单个分P
        let Some(page) = info.pages.iter().find(|p| p.cid == cid) else {
            return Err(eyre!("找不到cid对应的分P"));
        };
        let progress = DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Normal,
            aid: info.aid,
            bvid: Some(info.bvid.clone()),
            cid: page.cid,
            ep_id: None,
            duration: page.duration,
            pub_ts: info.pubdate,
            collection_title: info.title.clone(),
            part_title: Some(page.part.clone()),
            part_order: Some(page.page),
            episode_title: info.title.clone(),
            episode_order: 1,
            up_name: Some(info.owner.name.clone()),
            up_uid: Some(info.owner.mid),
            up_avatar: Some(info.owner.face.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
            runtime_duration_us: None,
        };

        return Ok(vec![progress]);
    }

    if info.pages.len() == 1 {
        // 如果只有一个分P，则直接创建一个progress
        let progress = DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Normal,
            aid: info.aid,
            bvid: Some(info.bvid.clone()),
            cid: info.cid,
            ep_id: None,
            duration: info.duration,
            pub_ts: info.pubdate,
            collection_title: info.title.clone(),
            part_title: None,
            part_order: None,
            episode_title: info.title.clone(),
            episode_order: 1,
            up_name: Some(info.owner.name.clone()),
            up_uid: Some(info.owner.mid),
            up_avatar: Some(info.owner.face.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
            runtime_duration_us: None,
        };

        return Ok(vec![progress]);
    }
    // 如果有多个分P，则为每个分P创建一个progress
    let mut progresses = Vec::new();
    for page in &info.pages {
        let progress = DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Normal,
            aid: info.aid,
            bvid: Some(info.bvid.clone()),
            cid: page.cid,
            ep_id: None,
            duration: page.duration,
            pub_ts: info.pubdate,
            collection_title: info.title.clone(),
            part_title: Some(page.part.clone()),
            part_order: Some(page.page),
            episode_title: info.title.clone(),
            episode_order: 1,
            up_name: Some(info.owner.name.clone()),
            up_uid: Some(info.owner.mid),
            up_avatar: Some(info.owner.face.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video.clone(),
            audio_task: tasks.audio.clone(),
            video_process_task: tasks.video_process.clone(),
            audio_process_task: tasks.audio_process.clone(),
            danmaku_task: tasks.danmaku.clone(),
            subtitle_task: tasks.subtitle.clone(),
            cover_task: tasks.cover.clone(),
            nfo_task: tasks.nfo.clone(),
            json_task: tasks.json.clone(),
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: fav_title.clone(),
            runtime_duration_us: None,
        };

        progresses.push(progress);
    }
    Ok(progresses)
}

#[allow(clippy::too_many_lines)]
#[instrument(level = "error", skip_all)]
fn create_normal_progresses_for_season(
    ugc_season: &UgcSeason,
    info: &NormalInfo,
    aid: i64,
    cid: Option<i64>,
    config: &Config,
    fav_title: Option<String>,
) -> eyre::Result<Vec<DownloadProgress>> {
    let section_index = ugc_season
        .sections
        .iter()
        .position(|s| s.episodes.iter().any(|e| e.aid == aid))
        .ok_or_eyre("找不到含有对应aid的section")?;
    let section = &ugc_season.sections[section_index];
    #[allow(clippy::cast_possible_wrap)]
    let (ep, episode_order) = section
        .episodes
        .iter()
        .enumerate()
        .map(|(i, e)| (e, i as i64 + 1))
        .find(|(e, _)| e.aid == aid)
        .ok_or_eyre("在section中找不到aid对应的ep")?;

    let tasks = Tasks::new(config, &ep.arc.pic);

    let create_ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();

    if let Some(cid) = cid {
        // 如果有cid，则说明是要下载单个分P
        let Some(page) = ep.pages.iter().find(|p| p.cid == cid) else {
            return Err(eyre!("找不到cid对应的分P"));
        };
        let progress = DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Normal,
            aid: ep.aid,
            bvid: Some(ep.bvid.clone()),
            cid: page.cid,
            ep_id: None,
            duration: page.duration,
            pub_ts: ep.arc.pubdate,
            collection_title: ugc_season.title.clone(),
            part_title: Some(page.part.clone()),
            part_order: Some(page.page),
            episode_title: ep.title.clone(),
            episode_order,
            up_name: Some(info.owner.name.clone()),
            up_uid: Some(info.owner.mid),
            up_avatar: Some(info.owner.face.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
            runtime_duration_us: None,
        };

        return Ok(vec![progress]);
    }

    if ep.pages.len() == 1 {
        // 如果只有一个分P，则直接创建一个progress
        let progress = DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Normal,
            aid: ep.aid,
            bvid: Some(ep.bvid.clone()),
            cid: ep.pages[0].cid,
            ep_id: None,
            duration: ep.arc.duration,
            pub_ts: ep.arc.pubdate,
            collection_title: ugc_season.title.clone(),
            part_title: None,
            part_order: None,
            episode_title: ep.title.clone(),
            episode_order,
            up_name: Some(info.owner.name.clone()),
            up_uid: Some(info.owner.mid),
            up_avatar: Some(info.owner.face.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
            runtime_duration_us: None,
        };

        return Ok(vec![progress]);
    }

    // 如果有多个分P，则为每个分P创建一个progress
    let mut progresses = Vec::new();
    for page in &ep.pages {
        let progress = DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Normal,
            aid: ep.aid,
            bvid: Some(ep.bvid.clone()),
            cid: page.cid,
            ep_id: None,
            duration: page.duration,
            pub_ts: ep.arc.pubdate,
            collection_title: ugc_season.title.clone(),
            part_title: Some(page.part.clone()),
            part_order: Some(page.page),
            episode_title: ep.title.clone(),
            episode_order,
            up_name: Some(info.owner.name.clone()),
            up_uid: Some(info.owner.mid),
            up_avatar: Some(info.owner.face.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video.clone(),
            audio_task: tasks.audio.clone(),
            video_process_task: tasks.video_process.clone(),
            audio_process_task: tasks.audio_process.clone(),
            danmaku_task: tasks.danmaku.clone(),
            subtitle_task: tasks.subtitle.clone(),
            cover_task: tasks.cover.clone(),
            nfo_task: tasks.nfo.clone(),
            json_task: tasks.json.clone(),
            lyric_task: LyricTask::default(),
            song_id: None,
            audio_singer: None,
            audio_zone_quality: None,
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: fav_title.clone(),
            runtime_duration_us: None,
        };

        progresses.push(progress);
    }
    Ok(progresses)
}

#[allow(clippy::too_many_lines)]
#[instrument(level = "error", skip_all)]
pub(crate) fn audio_song_fail_reason(song: &AudioSongInfo) -> Option<TaskFailReason> {
    if song.is_off || song.is_del {
        Some(TaskFailReason::AudioOfflined { song_id: song.sid })
    } else if !song.is_cacheable || song.is_preview_only || song.limit != 0 {
        Some(TaskFailReason::AudioUnplayable)
    } else {
        None
    }
}

fn audio_song_fail_error(song: &AudioSongInfo, reason: &TaskFailReason) -> eyre::Report {
    match reason {
        TaskFailReason::AudioOfflined { song_id } => {
            eyre!("该音频(au{song_id})已下架或不存在")
        }
        TaskFailReason::AudioUnplayable => eyre!("该音频仅支持试听或不可下载"),
        _ => eyre!("该音频(au{})不可下载", song.sid),
    }
}

fn reject_unplayable_audio_song(song: &AudioSongInfo) -> eyre::Result<()> {
    if let Some(reason) = audio_song_fail_reason(song) {
        return Err(audio_song_fail_error(song, &reason));
    }
    Ok(())
}

pub(crate) fn audio_search_fail_reason(
    result: &AudioSingleSearchResult,
    song_id: i64,
) -> Option<TaskFailReason> {
    match result {
        AudioSingleSearchResult::Available { song } => audio_song_fail_reason(song),
        AudioSingleSearchResult::Offlined { .. } | AudioSingleSearchResult::NotFound { .. } => {
            Some(TaskFailReason::AudioOfflined { song_id })
        }
    }
}

pub(crate) fn create_audio_single_progress(
    config: &Config,
    song: &AudioSongInfo,
    audio_zone_quality: Option<AudioZoneQuality>,
) -> eyre::Result<DownloadProgress> {
    reject_unplayable_audio_song(song)?;
    let create_ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let tasks =
        Tasks::new_for_audio_zone(config, &song.cover, song.lyric_url.clone(), !song.has_lyric);
    let audio_singer = (!song.author.trim().is_empty()).then(|| song.author.trim().to_string());

    Ok(DownloadProgress {
        task_id: Uuid::new_v4().to_string(),
        episode_type: EpisodeType::Audio,
        aid: song.aid.unwrap_or(0),
        bvid: song.bvid.clone(),
        cid: song.cid.unwrap_or(0),
        ep_id: None,
        duration: song.duration,
        pub_ts: song.pub_ts,
        collection_title: song.title.clone(),
        part_title: None,
        part_order: None,
        episode_title: song.title.clone(),
        episode_order: 1,
        up_name: (!song.uname.is_empty()).then(|| song.uname.clone()),
        up_uid: (song.uid > 0).then_some(song.uid),
        up_avatar: (!song.up_avatar.is_empty()).then(|| song.up_avatar.clone()),
        episode_dir: PathBuf::new(),
        filename: String::new(),
        video_task: tasks.video,
        audio_task: tasks.audio,
        video_process_task: tasks.video_process,
        audio_process_task: tasks.audio_process,
        danmaku_task: tasks.danmaku,
        subtitle_task: tasks.subtitle,
        cover_task: tasks.cover,
        nfo_task: tasks.nfo,
        json_task: tasks.json,
        lyric_task: tasks.lyric,
        song_id: Some(song.sid),
        audio_singer,
        audio_zone_quality: Some(audio_zone_quality.unwrap_or(AudioZoneQuality::Unknown)),
        create_ts,
        completed_ts: None,
        is_drm: false,
        is_preview: song.is_preview_only,
        fail_reason: None,
        notices: Vec::new(),
        fav_title: None,
        runtime_duration_us: None,
    })
}

#[allow(clippy::too_many_lines)]
#[instrument(level = "error", skip_all)]
pub(crate) fn create_audio_menu_progresses(
    config: &Config,
    menu_info: &AudioMenuInfo,
    songs: &[AudioMenuSongItem],
    audio_zone_quality: Option<AudioZoneQuality>,
) -> eyre::Result<Vec<DownloadProgress>> {
    let create_ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut progresses = Vec::with_capacity(songs.len());

    for (idx, item) in songs.iter().enumerate() {
        let song = &item.song;
        if let Some(reason) = audio_song_fail_reason(song) {
            tracing::warn!(song_id = song.sid, ?reason, "跳过不可下载的音频歌单曲目");
            continue;
        }
        #[allow(clippy::cast_possible_wrap)]
        let track_order = if item.track_order > 0 {
            item.track_order
        } else {
            idx as i64 + 1
        };
        // menus/<am_id> omits lyric_url (always null), so leave no_lyric = false for lazy hydration
        let tasks = Tasks::new_for_audio_zone(config, &song.cover, song.lyric_url.clone(), false);
        let audio_singer = (!song.author.trim().is_empty()).then(|| song.author.trim().to_string());
        let collection_title = if menu_info.title.trim().is_empty() {
            song.title.clone()
        } else {
            menu_info.title.clone()
        };

        progresses.push(DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Audio,
            aid: song.aid.unwrap_or(0),
            bvid: song.bvid.clone(),
            cid: song.cid.unwrap_or(0),
            ep_id: None,
            duration: song.duration,
            pub_ts: song.pub_ts,
            collection_title,
            part_title: None,
            part_order: None,
            episode_title: song.title.clone(),
            episode_order: track_order,
            up_name: (!song.uname.is_empty()).then(|| song.uname.clone()),
            up_uid: (song.uid > 0).then_some(song.uid),
            up_avatar: (!song.up_avatar.is_empty()).then(|| song.up_avatar.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: tasks.lyric,
            song_id: Some(song.sid),
            audio_singer,
            audio_zone_quality: Some(audio_zone_quality.unwrap_or(AudioZoneQuality::Unknown)),
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: song.is_preview_only,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: None,
            runtime_duration_us: None,
        });
    }

    Ok(progresses)
}

#[allow(clippy::too_many_lines)]
#[instrument(level = "error", skip_all)]
pub(crate) fn create_audio_fav_progresses(
    config: &Config,
    fav_title: &str,
    medias: &[MediaInFav],
    audio_zone_quality: Option<AudioZoneQuality>,
) -> eyre::Result<Vec<DownloadProgress>> {
    let create_ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let trimmed_fav = fav_title.trim();
    let fav_title_opt = (!trimmed_fav.is_empty()).then(|| trimmed_fav.to_string());
    let mut progresses = Vec::new();

    for (idx, media) in medias.iter().enumerate() {
        if media.type_field != 12 {
            tracing::warn!(
                media_id = media.id,
                media_type = media.type_field,
                "跳过非音频区收藏夹条目(type != 12)"
            );
            continue;
        }
        // MediaInFav lacks lyric_url, audio_singer, is_off, is_cacheable, and limit.
        // Those fields are hydrated and playability is checked during prepare.
        let tasks = Tasks::new_for_audio_zone(config, &media.cover, None, false);
        let collection_title = fav_title_opt.clone().unwrap_or_else(|| media.title.clone());
        let pub_ts = if media.pubtime > 0 {
            media.pubtime
        } else {
            media.ctime
        };
        #[allow(clippy::cast_possible_wrap)]
        let episode_order = idx as i64 + 1;

        progresses.push(DownloadProgress {
            task_id: Uuid::new_v4().to_string(),
            episode_type: EpisodeType::Audio,
            aid: 0,
            bvid: (!media.bvid.trim().is_empty()).then(|| media.bvid.clone()),
            cid: 0,
            ep_id: None,
            duration: media.duration,
            pub_ts,
            collection_title,
            part_title: None,
            part_order: None,
            episode_title: media.title.clone(),
            episode_order,
            up_name: (!media.upper.name.is_empty()).then(|| media.upper.name.clone()),
            up_uid: (media.upper.mid > 0).then_some(media.upper.mid),
            up_avatar: (!media.upper.face.is_empty()).then(|| media.upper.face.clone()),
            episode_dir: PathBuf::new(),
            filename: String::new(),
            video_task: tasks.video,
            audio_task: tasks.audio,
            video_process_task: tasks.video_process,
            audio_process_task: tasks.audio_process,
            danmaku_task: tasks.danmaku,
            subtitle_task: tasks.subtitle,
            cover_task: tasks.cover,
            nfo_task: tasks.nfo,
            json_task: tasks.json,
            lyric_task: tasks.lyric,
            song_id: Some(media.id),
            audio_singer: None,
            audio_zone_quality: Some(audio_zone_quality.unwrap_or(AudioZoneQuality::Unknown)),
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: fav_title_opt.clone(),
            runtime_duration_us: None,
        });
    }

    Ok(progresses)
}

struct Tasks {
    video: VideoTask,
    audio: AudioTask,
    video_process: VideoProcessTask,
    audio_process: AudioProcessTask,
    danmaku: DanmakuTask,
    subtitle: SubtitleTask,
    cover: CoverTask,
    nfo: NfoTask,
    json: JsonTask,
    lyric: LyricTask,
}

impl Tasks {
    #[allow(clippy::too_many_lines)]
    fn new(config: &Config, cover_url: &str) -> Self {
        let is_audio_only = config.download_mode == DownloadMode::AudioOnly;
        let (video_selected, audio_selected) = config.download_mode.to_legacy_booleans();

        let video = VideoTask {
            selected: video_selected,
            url: String::new(),
            video_quality: VideoQuality::Unknown,
            codec_type: CodecType::Unknown,
            content_length: 0,
            chunks: Vec::new(),
            completed: false,
            skipped: false,
        };

        let audio = AudioTask {
            selected: audio_selected,
            url: String::new(),
            audio_quality: AudioQuality::Unknown,
            content_length: 0,
            chunks: Vec::new(),
            completed: false,
            skipped: false,
        };

        let video_process = if is_audio_only {
            VideoProcessTask {
                merge_selected: false,
                embed_chapter_selected: false,
                embed_skip_selected: false,
                completed: false,
                skipped: false,
            }
        } else {
            VideoProcessTask {
                merge_selected: config.auto_merge && video_selected && audio_selected,
                embed_chapter_selected: config.embed_chapter && video_selected,
                embed_skip_selected: config.embed_skip && video_selected,
                completed: false,
                skipped: false,
            }
        };

        let audio_process = AudioProcessTask {
            selected: is_audio_only,
            output_format: config.audio_output_format,
            mp3_bitrate: config.audio_mp3_bitrate,
            embed_metadata: config.audio_embed_metadata,
            embed_cover: config.audio_embed_cover,
            actual_output_format: None,
            output_filename: None,
            skipped: false,
            completed: false,
        };

        let (
            xml_selected,
            ass_selected,
            json_danmaku_selected,
            subtitle_selected,
            cover_selected,
            nfo_selected,
            json_selected,
        ) = if is_audio_only {
            (
                config.audio_only_extra.download_xml_danmaku,
                config.audio_only_extra.download_ass_danmaku,
                config.audio_only_extra.download_json_danmaku,
                config.audio_only_extra.download_subtitle,
                config.audio_only_extra.download_cover,
                config.audio_only_extra.download_nfo,
                config.audio_only_extra.download_json,
            )
        } else {
            (
                config.download_xml_danmaku,
                config.download_ass_danmaku,
                config.download_json_danmaku,
                config.download_subtitle,
                config.download_cover,
                config.download_nfo,
                config.download_json,
            )
        };

        let danmaku = DanmakuTask {
            xml_selected,
            ass_selected,
            json_selected: json_danmaku_selected,
            completed: false,
            skipped: false,
        };

        let subtitle = SubtitleTask {
            selected: subtitle_selected,
            completed: false,
        };

        let cover = CoverTask {
            selected: cover_selected,
            url: cover_url.to_string(),
            completed: false,
        };

        let nfo = NfoTask {
            selected: nfo_selected,
            completed: false,
            skipped: false,
        };

        let json = JsonTask {
            selected: json_selected,
            completed: false,
        };

        let lyric = LyricTask::default();

        Self {
            video,
            audio,
            video_process,
            audio_process,
            danmaku,
            subtitle,
            cover,
            nfo,
            json,
            lyric,
        }
    }

    /// Creates task flags for `EpisodeType::Audio`.
    /// Forces video, video_process, danmaku, subtitle, and NFO tasks OFF so audio-zone tasks
    /// never invoke video endpoints with `cid=0`.
    fn new_for_audio_zone(
        config: &Config,
        cover_url: &str,
        lyric_url: Option<String>,
        no_lyric: bool,
    ) -> Self {
        let video = VideoTask {
            selected: false,
            url: String::new(),
            video_quality: VideoQuality::Unknown,
            codec_type: CodecType::Unknown,
            content_length: 0,
            chunks: Vec::new(),
            completed: false,
            skipped: false,
        };

        let audio = AudioTask {
            selected: true,
            url: String::new(),
            audio_quality: AudioQuality::Unknown,
            content_length: 0,
            chunks: Vec::new(),
            completed: false,
            skipped: false,
        };

        let video_process = VideoProcessTask {
            merge_selected: false,
            embed_chapter_selected: false,
            embed_skip_selected: false,
            completed: false,
            skipped: false,
        };

        let audio_process = AudioProcessTask {
            selected: true,
            output_format: config.audio_output_format,
            mp3_bitrate: config.audio_mp3_bitrate,
            embed_metadata: config.audio_embed_metadata,
            embed_cover: config.audio_embed_cover,
            actual_output_format: None,
            output_filename: None,
            skipped: false,
            completed: false,
        };

        let danmaku = DanmakuTask {
            xml_selected: false,
            ass_selected: false,
            json_selected: false,
            completed: false,
            skipped: false,
        };

        let subtitle = SubtitleTask {
            selected: false,
            completed: false,
        };

        let cover = CoverTask {
            selected: config.audio_only_extra.download_cover,
            url: cover_url.to_string(),
            completed: false,
        };

        let nfo = NfoTask {
            selected: false,
            completed: false,
            skipped: false,
        };

        let json = JsonTask {
            selected: config.audio_only_extra.download_json,
            completed: false,
        };

        let lyric = LyricTask {
            selected: config.download_lyric,
            url: lyric_url,
            no_lyric,
            skipped: false,
            completed: false,
        };

        Self {
            video,
            audio,
            video_process,
            audio_process,
            danmaku,
            subtitle,
            cover,
            nfo,
            json,
            lyric,
        }
    }
}

pub fn is_safe_single_filename(name: &str) -> bool {
    if name.trim().is_empty() || name.contains('/') || name.contains('\\') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn resolve_stream_duration_us(timelength_ms: i64, dash_duration_sec: Option<u64>) -> Option<u64> {
    if let Ok(ms) = u64::try_from(timelength_ms)
        && ms > 0
    {
        return Some(ms.saturating_mul(1_000));
    }
    dash_duration_sec
        .filter(|&sec| sec > 0)
        .map(|sec| sec.saturating_mul(1_000_000))
}

fn cleanup_stale_audio_temp_files(episode_dir: &Path, filename: &str) {
    if filename.is_empty() {
        return;
    }
    let tmp_prefix = format!("{filename}.tmp.");
    let cover_tmp_prefix = format!("{filename}.cover.tmp.");
    let Ok(entries) = std::fs::read_dir(episode_dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with(&tmp_prefix) || name.starts_with(&cover_tmp_prefix) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::{
        config::{AudioBitrate, AudioOnlyExtraConfig, AudioOutputFormat, Config, DownloadMode},
        types::normal_info::{OwnerInNormal, PageInNormal},
    };

    use super::*;

    #[test]
    fn legacy_completed_task_json_deserializes_and_remains_completed() {
        let legacy_json = serde_json::json!({
            "task_id": "legacy-task-001",
            "episode_type": "Normal",
            "aid": 12345,
            "bvid": "BV1xx411c7mD",
            "cid": 67890,
            "ep_id": null,
            "duration": 180,
            "pub_ts": 1_700_000_000,
            "collection_title": "Test Collection",
            "part_title": null,
            "part_order": null,
            "episode_title": "Test Episode",
            "episode_order": 1,
            "up_name": "UP",
            "up_uid": 42,
            "up_avatar": "https://example.com/a.jpg",
            "episode_dir": "/tmp/videos/Test Collection",
            "filename": "Test Episode",
            "video_task": {
                "selected": true,
                "url": "https://example.com/v.m4s",
                "video_quality": "1080P",
                "codec_type": "AVC",
                "content_length": 1000,
                "chunks": [],
                "completed": true,
                "skipped": false
            },
            "audio_task": {
                "selected": true,
                "url": "https://example.com/a.m4s",
                "audio_quality": "192K",
                "content_length": 500,
                "chunks": [],
                "completed": true,
                "skipped": false
            },
            "video_process_task": {
                "merge_selected": true,
                "embed_chapter_selected": false,
                "embed_skip_selected": false,
                "completed": true,
                "skipped": false
            },
            "subtitle_task": { "selected": false, "completed": false },
            "danmaku_task": {
                "xml_selected": false,
                "ass_selected": false,
                "json_selected": false,
                "completed": false,
                "skipped": false
            },
            "cover_task": { "selected": false, "url": "", "completed": false },
            "nfo_task": { "selected": false, "completed": false, "skipped": false },
            "json_task": { "selected": false, "completed": false },
            "create_ts": 1_700_000_100,
            "completed_ts": 1_700_000_200,
            "is_drm": false,
            "is_preview": false
        })
        .to_string();

        let progress: DownloadProgress =
            serde_json::from_str(&legacy_json).expect("legacy task json should deserialize");

        assert!(progress.is_completed());
        assert!(!progress.audio_process_task.selected);
        assert!(progress.audio_process_task.is_completed());
        assert_eq!(progress.fail_reason, None);
        assert!(progress.notices.is_empty());
        assert_eq!(progress.fav_title, None);
        assert_eq!(
            progress.resolve_output_file().unwrap(),
            (
                PathBuf::from("/tmp/videos/Test Collection/Test Episode.mp4"),
                "Test Episode.mp4".to_string()
            )
        );
    }

    #[test]
    fn legacy_completed_audio_only_task_json_deserializes_and_remains_completed() {
        let legacy_audio_json = serde_json::json!({
            "task_id": "legacy-audio-001",
            "episode_type": "Normal",
            "aid": 999,
            "bvid": "BV1audio",
            "cid": 888,
            "duration": 120,
            "collection_title": "Audio Col",
            "episode_title": "Audio Ep",
            "episode_order": 1,
            "episode_dir": "/tmp/videos/Audio Col",
            "filename": "Audio Ep",
            "video_task": { "selected": false, "completed": false },
            "audio_task": {
                "selected": true,
                "audio_quality": "192K",
                "content_length": 500,
                "completed": true
            },
            "video_process_task": { "merge_selected": false, "completed": false },
            "subtitle_task": { "selected": false, "completed": false },
            "danmaku_task": { "xml_selected": false, "ass_selected": false, "json_selected": false, "completed": false },
            "cover_task": { "selected": false, "completed": false },
            "nfo_task": { "selected": false, "completed": false },
            "json_task": { "selected": false, "completed": false },
            "completed_ts": 1_700_000_200
        })
        .to_string();

        let progress: DownloadProgress = serde_json::from_str(&legacy_audio_json)
            .expect("legacy audio-only task should deserialize");
        assert!(progress.is_completed());
        assert!(!progress.audio_process_task.selected);
        assert!(progress.audio_process_task.is_completed());
        assert_eq!(
            progress.resolve_output_file().unwrap(),
            (
                PathBuf::from("/tmp/videos/Audio Col/Audio Ep.m4a"),
                "Audio Ep.m4a".to_string()
            )
        );
    }

    #[test]
    fn tasks_new_audio_only_locks_config_disables_video_process_and_uses_audio_only_extra() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app_data"));
        config.download_mode = DownloadMode::AudioOnly;
        config.sync_legacy_download_flags();
        config.auto_merge = true;
        config.embed_chapter = true;
        config.embed_skip = true;
        config.download_xml_danmaku = true;
        config.download_ass_danmaku = true;
        config.download_json_danmaku = true;
        config.download_subtitle = true;
        config.download_cover = true;
        config.download_nfo = true;
        config.download_json = true;
        config.audio_output_format = AudioOutputFormat::Flac;
        config.audio_mp3_bitrate = AudioBitrate::K192;
        config.audio_embed_metadata = true;
        config.audio_embed_cover = false;
        config.audio_only_extra = AudioOnlyExtraConfig {
            download_xml_danmaku: false,
            download_ass_danmaku: true,
            download_json_danmaku: false,
            download_subtitle: true,
            download_cover: false,
            download_nfo: false,
            download_json: true,
        };

        let tasks = Tasks::new(&config, "https://example.com/cover.jpg");

        assert!(!tasks.video.selected);
        assert!(tasks.audio.selected);
        assert!(!tasks.video_process.merge_selected);
        assert!(!tasks.video_process.embed_chapter_selected);
        assert!(!tasks.video_process.embed_skip_selected);
        assert!(tasks.audio_process.selected);
        assert_eq!(tasks.audio_process.output_format, AudioOutputFormat::Flac);
        assert_eq!(tasks.audio_process.mp3_bitrate, AudioBitrate::K192);
        assert!(tasks.audio_process.embed_metadata);
        assert!(!tasks.audio_process.embed_cover);
        assert!(!tasks.danmaku.xml_selected);
        assert!(tasks.danmaku.ass_selected);
        assert!(!tasks.danmaku.json_selected);
        assert!(tasks.subtitle.selected);
        assert!(!tasks.cover.selected);
        assert!(!tasks.nfo.selected);
        assert!(tasks.json.selected);

        // Mutating global config later must not affect already-created tasks
        config.audio_output_format = AudioOutputFormat::Original;
        assert_eq!(tasks.audio_process.output_format, AudioOutputFormat::Flac);
    }

    #[test]
    fn tasks_new_video_only_disables_merge_and_audio_process() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app_data"));
        config.download_mode = DownloadMode::VideoOnly;
        config.sync_legacy_download_flags();
        config.auto_merge = true;

        let tasks = Tasks::new(&config, "https://example.com/cover.jpg");

        assert!(tasks.video.selected);
        assert!(!tasks.audio.selected);
        assert!(!tasks.video_process.merge_selected);
        assert!(!tasks.audio_process.selected);
    }

    #[test]
    fn target_audio_ext_covers_all_formats_and_dolby_override() {
        let mut progress = DownloadProgress::default();

        progress.audio_process_task.output_format = AudioOutputFormat::Original;
        assert_eq!(progress.target_audio_ext(), "m4a");

        progress.audio_process_task.output_format = AudioOutputFormat::Mp3;
        assert_eq!(progress.target_audio_ext(), "mp3");

        progress.audio_process_task.output_format = AudioOutputFormat::Flac;
        assert_eq!(progress.target_audio_ext(), "flac");

        // Dolby Atmos always overrides to m4a regardless of configured format
        progress.audio_task.audio_quality = AudioQuality::AudioDolby;
        progress.audio_process_task.output_format = AudioOutputFormat::Mp3;
        assert_eq!(progress.target_audio_ext(), "m4a");
        progress.audio_process_task.output_format = AudioOutputFormat::Flac;
        assert_eq!(progress.target_audio_ext(), "m4a");

        // actual_output_format overrides output_format for non-Dolby
        progress.audio_task.audio_quality = AudioQuality::Audio192K;
        progress.audio_process_task.output_format = AudioOutputFormat::Flac;
        progress.audio_process_task.actual_output_format = Some(AudioOutputFormat::Original);
        assert_eq!(progress.target_audio_ext(), "m4a");
    }

    #[test]
    fn resolve_output_file_prioritizes_persisted_audio_filename_and_fallbacks() {
        let mut progress = DownloadProgress {
            episode_dir: PathBuf::from("/tmp/out"),
            filename: "song".to_string(),
            ..Default::default()
        };
        progress.video_task.selected = false;
        progress.audio_task.selected = true;
        progress.audio_process_task.selected = true;
        progress.audio_process_task.output_format = AudioOutputFormat::Mp3;
        progress.audio_process_task.output_filename = Some("song.mp3".to_string());

        assert_eq!(
            progress.resolve_output_file().unwrap(),
            (PathBuf::from("/tmp/out/song.mp3"), "song.mp3".to_string())
        );

        // Legacy audio-only task without output_filename and audio_process_task.selected == false
        progress.audio_process_task.selected = false;
        progress.audio_process_task.output_filename = None;
        assert_eq!(
            progress.resolve_output_file().unwrap(),
            (PathBuf::from("/tmp/out/song.m4a"), "song.m4a".to_string())
        );
    }

    #[test]
    fn plan_reveal_task_output_covers_all_branches_empty_dir_and_path_traversal() {
        let dir = std::env::temp_dir().join(format!("bvd-reveal-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mp3_file = dir.join("song.mp3");
        std::fs::write(&mp3_file, b"mp3-bytes").unwrap();

        let mut progress = DownloadProgress {
            episode_dir: dir.clone(),
            filename: "song".to_string(),
            ..Default::default()
        };
        progress.video_task.selected = false;
        progress.audio_task.selected = true;
        progress.audio_process_task.selected = true;
        progress.audio_process_task.output_filename = Some("song.mp3".to_string());

        // 1. File exists -> RevealFile
        assert_eq!(
            progress.plan_reveal_task_output().unwrap(),
            RevealOutputPlan::RevealFile {
                path: mp3_file.clone(),
                filename: "song.mp3".to_string(),
            }
        );

        // 2. File missing, dir exists -> OpenDir (MissingOpenedDir)
        std::fs::remove_file(&mp3_file).unwrap();
        assert_eq!(
            progress.plan_reveal_task_output().unwrap(),
            RevealOutputPlan::OpenDir {
                dir: dir.clone(),
                expected_filename: "song.mp3".to_string(),
            }
        );

        // 3. Dir missing -> DirMissing
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            progress.plan_reveal_task_output().unwrap(),
            RevealOutputPlan::DirMissing {
                expected_filename: "song.mp3".to_string(),
            }
        );

        // 4. Empty or whitespace episode_dir -> DirMissing (never resolves against process CWD)
        progress.episode_dir = PathBuf::new();
        assert_eq!(
            progress.plan_reveal_task_output().unwrap(),
            RevealOutputPlan::DirMissing {
                expected_filename: "song.mp3".to_string(),
            }
        );
        progress.episode_dir = PathBuf::from("   ");
        assert_eq!(
            progress.plan_reveal_task_output().unwrap(),
            RevealOutputPlan::DirMissing {
                expected_filename: "song.mp3".to_string(),
            }
        );

        // 5. Path traversal attempts -> rejected with error
        for bad in [
            "../evil.mp3",
            "/etc/passwd",
            "sub/song.mp3",
            "sub\\song.mp3",
            "..",
            ".",
        ] {
            progress.audio_process_task.output_filename = Some(bad.to_string());
            let _ = progress
                .plan_reveal_task_output()
                .expect_err("unsafe output_filename must be rejected");
        }
    }

    #[test]
    fn apply_restart_params_switching_to_audio_only_clears_video_process_and_feedback() {
        let mut progress = DownloadProgress {
            fail_reason: Some(TaskFailReason::NoAudioTrack),
            notices: vec![TaskNotice::DolbyKeptOriginal],
            ..Default::default()
        };
        progress.video_task.selected = true;
        progress.audio_task.selected = true;
        progress.video_process_task.merge_selected = true;
        progress.video_process_task.embed_chapter_selected = true;
        progress.video_process_task.embed_skip_selected = true;

        let params = RestartDownloadTaskParams {
            task_id: "t1".to_string(),
            video_task_selected: true,
            audio_task_selected: true,
            merge_selected: true,
            embed_chapter_selected: true,
            embed_skip_selected: true,
            download_mode: Some(DownloadMode::AudioOnly),
            audio_output_format: Some(AudioOutputFormat::Mp3),
            audio_mp3_bitrate: Some(AudioBitrate::K192),
            audio_embed_metadata: Some(true),
            audio_embed_cover: Some(false),
            ..Default::default()
        };

        progress.apply_restart_params(&params);

        assert!(!progress.video_task.selected);
        assert!(progress.audio_task.selected);
        assert!(!progress.video_process_task.merge_selected);
        assert!(!progress.video_process_task.embed_chapter_selected);
        assert!(!progress.video_process_task.embed_skip_selected);
        assert!(progress.audio_process_task.selected);
        assert_eq!(
            progress.audio_process_task.output_format,
            AudioOutputFormat::Mp3
        );
        assert_eq!(progress.audio_process_task.mp3_bitrate, AudioBitrate::K192);
        assert!(progress.audio_process_task.embed_metadata);
        assert!(!progress.audio_process_task.embed_cover);
        assert_eq!(progress.fail_reason, None);
        assert!(progress.notices.is_empty());
    }

    #[test]
    fn fav_title_is_propagated_without_overwriting_collection_title() {
        let config = Config::from_json_str("{}", Path::new("/tmp/app_data"));
        let info = NormalInfo {
            aid: 1,
            bvid: "BV1test".to_string(),
            cid: 10,
            title: "Original Video Title".to_string(),
            duration: 120,
            pubdate: 1_700_000_000,
            owner: OwnerInNormal {
                mid: 99,
                name: "Creator".to_string(),
                face: "https://example.com/face.jpg".to_string(),
            },
            pages: vec![PageInNormal {
                cid: 10,
                page: 1,
                part: "P1".to_string(),
                duration: 120,
                ..Default::default()
            }],
            ..Default::default()
        };

        let progresses = create_normal_progresses_for_single(
            &info,
            None,
            &config,
            Some("My Favorites Folder".to_string()),
        )
        .expect("should build normal progress");

        assert_eq!(progresses.len(), 1);
        assert_eq!(progresses[0].collection_title, "Original Video Title");
        assert_eq!(
            progresses[0].fav_title.as_deref(),
            Some("My Favorites Folder")
        );
    }

    #[test]
    fn audio_only_no_audio_track_fails_with_structured_reason_while_video_and_audio_skips() {
        // AudioOnly mode -> explicit failure with NoAudioTrack
        let mut audio_only = DownloadProgress::default();
        audio_only.video_task.selected = false;
        audio_only.audio_task.selected = true;
        audio_only.audio_process_task.selected = true;

        let err = audio_only
            .apply_audio_prepare_outcome(AudioPrepareOutcome::NoAudioTrack)
            .expect_err("AudioOnly without audio track must fail");
        assert!(err.to_string().contains("没有独立的音频轨道"));
        assert_eq!(audio_only.fail_reason, Some(TaskFailReason::NoAudioTrack));
        assert!(!audio_only.audio_task.completed);

        // VideoAndAudio mode -> graceful skip
        let mut video_and_audio = DownloadProgress::default();
        video_and_audio.video_task.selected = true;
        video_and_audio.audio_task.selected = true;

        video_and_audio
            .apply_audio_prepare_outcome(AudioPrepareOutcome::NoAudioTrack)
            .expect("VideoAndAudio without audio track should gracefully skip");
        assert_eq!(video_and_audio.fail_reason, None);
        assert!(video_and_audio.audio_task.skipped);
        assert!(video_and_audio.audio_task.completed);
    }

    #[test]
    fn audio_only_drm_fails_with_drm_protected_reason() {
        let mut progress = DownloadProgress {
            is_drm: true,
            ..Default::default()
        };
        progress.video_task.selected = false;
        progress.audio_task.selected = true;

        let _ = progress
            .check_audio_only_drm()
            .expect_err("DRM in AudioOnly mode must fail");
        assert_eq!(progress.fail_reason, Some(TaskFailReason::DrmProtected));
    }

    #[test]
    fn dolby_override_and_quality_fallback_notices_are_recorded_and_deduplicated() {
        let mut progress = DownloadProgress::default();
        progress.video_task.selected = false;
        progress.audio_task.selected = true;
        progress.audio_task.audio_quality = AudioQuality::AudioDolby;
        progress.audio_process_task.selected = true;
        progress.audio_process_task.output_format = AudioOutputFormat::Mp3;

        let outcome = AudioPrepareOutcome::Prepared {
            requested: AudioQuality::AudioHiRes,
            actual: AudioQuality::AudioDolby,
        };
        progress.apply_audio_prepare_outcome(outcome).unwrap();
        // Calling twice (e.g. retry) must not duplicate notices
        progress.apply_audio_prepare_outcome(outcome).unwrap();

        assert_eq!(
            progress.audio_process_task.actual_output_format,
            Some(AudioOutputFormat::Original)
        );
        assert_eq!(progress.target_audio_ext(), "m4a");
        assert_eq!(
            progress.notices,
            vec![
                TaskNotice::QualityFallback {
                    requested: AudioQuality::AudioHiRes,
                    actual: AudioQuality::AudioDolby,
                },
                TaskNotice::DolbyKeptOriginal,
            ]
        );
    }

    #[test]
    fn skip_existing_audio_output_checks_final_extension_and_skips_download_and_transcode() {
        let dir = std::env::temp_dir().join(format!("bvd-f4-bug3-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let existing_mp3 = dir.join("track.mp3");
        std::fs::write(&existing_mp3, b"existing-mp3").unwrap();

        let mut progress = DownloadProgress {
            episode_dir: dir.clone(),
            filename: "track".to_string(),
            ..Default::default()
        };
        progress.video_task.selected = false;
        progress.audio_task.selected = true;
        progress.audio_process_task.selected = true;
        progress.audio_process_task.output_format = AudioOutputFormat::Mp3;

        // Overwrite mode does not skip
        assert!(!progress.try_skip_existing_audio_output(FileExistAction::Overwrite));
        assert!(!progress.audio_task.skipped);

        // Skip mode detects existing track.mp3 and skips both audio download & transcode
        assert!(progress.try_skip_existing_audio_output(FileExistAction::Skip));
        assert!(progress.audio_task.skipped);
        assert!(progress.audio_task.completed);
        assert!(progress.audio_process_task.skipped);
        assert!(progress.audio_process_task.completed);
        assert_eq!(
            progress.audio_process_task.output_filename.as_deref(),
            Some("track.mp3")
        );
        assert!(progress.is_completed());

        // B-3: When audio_task is ALREADY completed (e.g. resuming Original/Dolby after
        // download finished but before FFmpeg tag/cover writing finished), must NOT skip!
        let existing_m4a = dir.join("dolby_ep.m4a");
        std::fs::write(&existing_m4a, b"raw-dolby-m4a").unwrap();
        let mut resuming = DownloadProgress {
            episode_dir: dir.clone(),
            filename: "dolby_ep".to_string(),
            ..Default::default()
        };
        resuming.video_task.selected = false;
        resuming.audio_task.selected = true;
        resuming.audio_task.audio_quality = AudioQuality::AudioDolby;
        resuming.audio_task.completed = true;
        resuming.audio_process_task.selected = true;
        resuming.audio_process_task.output_format = AudioOutputFormat::Mp3;

        assert!(
            !resuming.try_skip_existing_audio_output(FileExistAction::Skip),
            "must NOT skip audio_process_task when audio_task already completed"
        );
        assert!(!resuming.audio_process_task.completed);
        assert!(!resuming.audio_process_task.skipped);

        // Fresh Dolby task (audio_task NOT yet completed) with existing .m4a DOES skip
        resuming.audio_task.completed = false;
        assert!(resuming.try_skip_existing_audio_output(FileExistAction::Skip));
        assert!(resuming.audio_task.skipped);
        assert!(resuming.audio_process_task.skipped);
        assert_eq!(
            resuming.audio_process_task.output_filename.as_deref(),
            Some("dolby_ep.m4a")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_duration_denominator_and_avif_detection_and_stale_temp_sweep() {
        // M-6: is_preview uses runtime_duration_us if set, else 0 (never full video duration)
        let mut preview = DownloadProgress {
            duration: 600,
            is_preview: true,
            runtime_duration_us: None,
            ..Default::default()
        };
        assert_eq!(preview.effective_audio_duration_us(), 0);
        preview.runtime_duration_us = Some(30_000_000);
        assert_eq!(preview.effective_audio_duration_us(), 30_000_000);
        preview.is_preview = false;
        preview.runtime_duration_us = None;
        assert_eq!(preview.effective_audio_duration_us(), 600_000_000);

        // M-4: AVIF detection via extension & magic bytes
        let dir = std::env::temp_dir().join(format!("bvd-avif-sweep-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let avif_as_jpg = dir.join("cover.jpg");
        std::fs::write(
            &avif_as_jpg,
            b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1",
        )
        .unwrap();
        assert!(!is_ffmpeg_supported_cover_file(&avif_as_jpg));

        let real_png = dir.join("cover.png");
        std::fs::write(&real_png, b"\x89PNG\r\n\x1a\n00000000").unwrap();
        assert!(is_ffmpeg_supported_cover_file(&real_png));

        // Minor 3: Stale temp file sweep removes only `{filename}.tmp.*` and `{filename}.cover.tmp.*`
        let stale_tmp = dir.join("song.tmp.mp3");
        let stale_cover = dir.join("song.cover.tmp.1234.jpg");
        let keep_m4a = dir.join("song.m4a");
        let keep_other = dir.join("other.tmp.mp3");
        std::fs::write(&stale_tmp, b"x").unwrap();
        std::fs::write(&stale_cover, b"x").unwrap();
        std::fs::write(&keep_m4a, b"x").unwrap();
        std::fs::write(&keep_other, b"x").unwrap();

        cleanup_stale_audio_temp_files(&dir, "song");
        assert!(!stale_tmp.exists());
        assert!(!stale_cover.exists());
        assert!(keep_m4a.is_file());
        assert!(keep_other.is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_completed_task_json_gets_completed_default_lyric_task() {
        let legacy_json = serde_json::json!({
            "task_id": "legacy-m1-task",
            "episode_type": "Normal",
            "video_task": { "selected": false, "completed": false },
            "audio_task": { "selected": true, "completed": true },
            "video_process_task": { "merge_selected": false },
            "audio_process_task": { "selected": true, "completed": true, "output_filename": "song.mp3" }
        })
        .to_string();

        let progress: DownloadProgress = serde_json::from_str(&legacy_json).unwrap();
        assert!(progress.lyric_task.is_completed());
        assert!(!progress.lyric_task.selected);
        assert_eq!(progress.song_id, None);
        assert_eq!(progress.audio_singer, None);
        assert_eq!(progress.audio_zone_quality, None);
        assert!(progress.is_completed());
    }

    #[test]
    fn audio_zone_task_creation_forces_non_audio_tasks_off_and_locks_options() {
        let mut config = Config::from_json_str("{}", Path::new("/tmp/app_data"));
        // Even with VideoAndAudio mode and all video extras enabled, EpisodeType::Audio MUST force them OFF!
        config.download_mode = DownloadMode::VideoAndAudio;
        config.auto_merge = true;
        config.embed_chapter = true;
        config.embed_skip = true;
        config.download_xml_danmaku = true;
        config.download_ass_danmaku = true;
        config.download_json_danmaku = true;
        config.download_subtitle = true;
        config.download_nfo = true;
        config.download_cover = true;
        config.download_json = true;
        config.download_lyric = true;
        config.audio_output_format = AudioOutputFormat::Flac;
        config.audio_mp3_bitrate = AudioBitrate::K192;
        config.audio_embed_metadata = true;
        config.audio_embed_cover = true;
        config.audio_only_extra = AudioOnlyExtraConfig {
            download_xml_danmaku: true,
            download_ass_danmaku: true,
            download_json_danmaku: true,
            download_subtitle: true,
            download_cover: true,
            download_nfo: true,
            download_json: false,
        };

        let song = AudioSongInfo {
            sid: 15664,
            title: "威风堂堂".to_string(),
            author: "茶理理".to_string(),
            uname: "茶理理理子".to_string(),
            uid: 684_169,
            up_avatar: "https://example.com/avatar.jpg".to_string(),
            cover: "https://example.com/cover.jpg".to_string(),
            duration: 200,
            pub_ts: 1_502_347_604,
            lyric_url: Some("https://example.com/15664.lrc".to_string()),
            has_lyric: true,
            bvid: Some("BV1Ps411Z7wy".to_string()),
            is_cacheable: true,
            ..Default::default()
        };

        let single =
            create_audio_single_progress(&config, &song, Some(AudioZoneQuality::Audio320K))
                .expect("should create single audio progress");
        assert_eq!(single.episode_type, EpisodeType::Audio);
        assert_eq!(single.song_id, Some(15664));
        assert_eq!(single.audio_singer.as_deref(), Some("茶理理"));
        assert_eq!(single.audio_zone_quality, Some(AudioZoneQuality::Audio320K));
        assert!(!single.video_task.selected);
        assert!(single.audio_task.selected);
        assert!(!single.video_process_task.merge_selected);
        assert!(!single.video_process_task.embed_chapter_selected);
        assert!(!single.video_process_task.embed_skip_selected);
        assert!(!single.danmaku_task.xml_selected);
        assert!(!single.danmaku_task.ass_selected);
        assert!(!single.danmaku_task.json_selected);
        assert!(!single.subtitle_task.selected);
        assert!(!single.nfo_task.selected);
        assert!(single.audio_process_task.selected);
        assert_eq!(
            single.audio_process_task.output_format,
            AudioOutputFormat::Flac
        );
        assert_eq!(single.audio_process_task.mp3_bitrate, AudioBitrate::K192);
        assert!(single.lyric_task.selected);
        assert_eq!(
            single.lyric_task.url.as_deref(),
            Some("https://example.com/15664.lrc")
        );
        assert!(!single.lyric_task.no_lyric);
        assert!(single.cover_task.selected);
        assert!(!single.json_task.selected);

        // Batch AM menu sets menu_title as album (collection_title) and 1-based track_order
        let menu_info = AudioMenuInfo {
            am_id: 10624,
            title: "新曲推荐".to_string(),
            ..Default::default()
        };
        let mut menu_song = song.clone();
        menu_song.lyric_url = None;
        menu_song.has_lyric = false;
        let menu_tasks = create_audio_menu_progresses(
            &config,
            &menu_info,
            &[AudioMenuSongItem {
                song: menu_song,
                track_order: 3,
            }],
            None,
        )
        .unwrap();
        assert_eq!(menu_tasks.len(), 1);
        assert_eq!(menu_tasks[0].collection_title, "新曲推荐");
        assert_eq!(menu_tasks[0].episode_order, 3);
        assert_eq!(
            menu_tasks[0].audio_zone_quality,
            Some(AudioZoneQuality::Unknown)
        );
        assert!(!menu_tasks[0].lyric_task.no_lyric); // must remain false for lazy hydration

        // Batch Fav filters type == 12 and passes fav_title
        let medias = vec![
            MediaInFav {
                id: 999,
                type_field: 2, // video, should be skipped
                title: "Video Item".to_string(),
                ..Default::default()
            },
            MediaInFav {
                id: 15664,
                type_field: 12,
                title: "威风堂堂".to_string(),
                cover: "https://example.com/c.jpg".to_string(),
                duration: 200,
                ..Default::default()
            },
        ];
        let fav_tasks =
            create_audio_fav_progresses(&config, "我的歌单收藏", &medias, None).unwrap();
        assert_eq!(fav_tasks.len(), 1);
        assert_eq!(fav_tasks[0].song_id, Some(15664));
        assert_eq!(fav_tasks[0].fav_title.as_deref(), Some("我的歌单收藏"));
        assert_eq!(fav_tasks[0].collection_title, "我的歌单收藏");
        assert_eq!(fav_tasks[0].audio_singer, None); // hydrated lazily
    }

    fn playable_audio_song_with_full_metadata() -> AudioSongInfo {
        AudioSongInfo {
            sid: 15664,
            title: "威风堂堂".to_string(),
            author: "茶理理".to_string(),
            uname: "茶理理理子".to_string(),
            uid: 684_169,
            cover: "https://example.com/cover.jpg".to_string(),
            duration: 200,
            lyric_url: Some("https://example.com/15664.lrc".to_string()),
            has_lyric: true,
            is_cacheable: true,
            is_preview_only: false,
            is_off: false,
            is_del: false,
            limit: 0,
            ..Default::default()
        }
    }

    #[test]
    fn audio_song_fail_reason_covers_offlined_uncacheable_and_preview_only() {
        let playable = playable_audio_song_with_full_metadata();
        assert_eq!(audio_song_fail_reason(&playable), None);

        let mut offlined = playable.clone();
        offlined.is_off = true;
        assert_eq!(
            audio_song_fail_reason(&offlined),
            Some(TaskFailReason::AudioOfflined { song_id: 15664 })
        );

        let mut deleted = playable.clone();
        deleted.is_del = true;
        assert_eq!(
            audio_song_fail_reason(&deleted),
            Some(TaskFailReason::AudioOfflined { song_id: 15664 })
        );

        // Singer, lyric, and cover are present, but the song is not cacheable.
        let mut uncacheable = playable.clone();
        uncacheable.is_cacheable = false;
        assert!(uncacheable.author == "茶理理");
        assert!(uncacheable.lyric_url.is_some());
        assert!(!uncacheable.cover.is_empty());
        assert_eq!(
            audio_song_fail_reason(&uncacheable),
            Some(TaskFailReason::AudioUnplayable)
        );

        let mut preview_only = playable.clone();
        preview_only.is_preview_only = true;
        assert_eq!(
            audio_song_fail_reason(&preview_only),
            Some(TaskFailReason::AudioUnplayable)
        );

        let mut limited = playable;
        limited.limit = 1;
        limited.limitdesc = "试听".to_string();
        assert_eq!(
            audio_song_fail_reason(&limited),
            Some(TaskFailReason::AudioUnplayable)
        );

        assert_eq!(
            audio_search_fail_reason(
                &AudioSingleSearchResult::Offlined {
                    sid: 15664,
                    song: None
                },
                15664
            ),
            Some(TaskFailReason::AudioOfflined { song_id: 15664 })
        );
        assert_eq!(
            audio_search_fail_reason(&AudioSingleSearchResult::NotFound { sid: 15664 }, 15664),
            Some(TaskFailReason::AudioOfflined { song_id: 15664 })
        );
        assert_eq!(
            audio_search_fail_reason(
                &AudioSingleSearchResult::Available {
                    song: playable_audio_song_with_full_metadata()
                },
                15664
            ),
            None
        );
    }

    #[test]
    fn create_audio_tasks_reject_offlined_uncacheable_and_preview_only_songs() {
        let config = Config::from_json_str("{}", Path::new("/tmp/app_data"));
        let playable = playable_audio_song_with_full_metadata();
        create_audio_single_progress(&config, &playable, None)
            .expect("playable song with singer/lyric/cover should create a task");

        let mut uncacheable = playable.clone();
        uncacheable.is_cacheable = false;
        let err = create_audio_single_progress(&config, &uncacheable, None)
            .expect_err("uncacheable song must be rejected at creation");
        assert!(err.to_string().contains("试听") || err.to_string().contains("不可下载"));

        let mut offlined = playable.clone();
        offlined.is_off = true;
        let err = create_audio_single_progress(&config, &offlined, None)
            .expect_err("offlined song must be rejected at creation");
        assert!(err.to_string().contains("下架") || err.to_string().contains("不存在"));

        let mut preview_only = playable.clone();
        preview_only.is_preview_only = true;
        preview_only.limit = 1;
        let err = create_audio_single_progress(&config, &preview_only, None)
            .expect_err("preview-only song must be rejected at creation");
        assert!(err.to_string().contains("试听") || err.to_string().contains("不可下载"));

        let menu_info = AudioMenuInfo {
            am_id: 10624,
            title: "新曲推荐".to_string(),
            ..Default::default()
        };
        let menu_tasks = create_audio_menu_progresses(
            &config,
            &menu_info,
            &[
                AudioMenuSongItem {
                    song: playable.clone(),
                    track_order: 1,
                },
                AudioMenuSongItem {
                    song: uncacheable,
                    track_order: 2,
                },
                AudioMenuSongItem {
                    song: offlined,
                    track_order: 3,
                },
                AudioMenuSongItem {
                    song: preview_only,
                    track_order: 4,
                },
            ],
            None,
        )
        .unwrap();
        assert_eq!(menu_tasks.len(), 1);
        assert_eq!(menu_tasks[0].song_id, Some(15664));
    }

    #[test]
    fn audio_zone_raw_flac_ext_vip_fallback_and_restart_guard() {
        let mut progress = DownloadProgress {
            episode_type: EpisodeType::Audio,
            song_id: Some(15664),
            episode_dir: PathBuf::from("/tmp/music"),
            filename: "lossless_song".to_string(),
            audio_zone_quality: Some(AudioZoneQuality::AudioLossless),
            ..Default::default()
        };
        progress.audio_task.selected = true;
        progress.audio_process_task.selected = true;
        progress.audio_process_task.output_format = AudioOutputFormat::Original;

        assert!(progress.is_raw_flac_source());
        assert_eq!(progress.target_audio_ext(), "flac");
        assert_eq!(
            progress.resolve_output_file().unwrap(),
            (
                PathBuf::from("/tmp/music/lossless_song.flac"),
                "lossless_song.flac".to_string()
            )
        );

        progress.audio_process_task.output_format = AudioOutputFormat::Mp3;
        assert_eq!(progress.target_audio_ext(), "mp3");

        // Explicit Lossless downgraded to 320K records VipQualityFallback (deduplicated)
        progress.apply_audio_zone_quality_outcome(
            AudioZoneQuality::AudioLossless,
            AudioZoneQuality::Audio320K,
        );
        progress.apply_audio_zone_quality_outcome(
            AudioZoneQuality::AudioLossless,
            AudioZoneQuality::Audio320K,
        );
        assert_eq!(
            progress.notices,
            vec![TaskNotice::VipQualityFallback {
                requested: AudioZoneQuality::AudioLossless,
                actual: AudioZoneQuality::Audio320K,
            }]
        );
        assert!(!progress.is_raw_flac_source());
        progress.audio_process_task.output_format = AudioOutputFormat::Original;
        assert_eq!(progress.target_audio_ext(), "m4a");

        // Auto-highest (Unknown) downgraded to 320K does NOT emit VipQualityFallback
        progress.notices.clear();
        progress.apply_audio_zone_quality_outcome(
            AudioZoneQuality::Unknown,
            AudioZoneQuality::Audio320K,
        );
        assert!(progress.notices.is_empty());

        // Restarting EpisodeType::Audio keeps video/danmaku/subtitle/nfo OFF and applies audio zone options
        let restart_params = RestartDownloadTaskParams {
            task_id: "t-audio".to_string(),
            video_task_selected: true,
            audio_task_selected: false,
            merge_selected: true,
            embed_chapter_selected: true,
            embed_skip_selected: true,
            subtitle_task_selected: true,
            xml_danmaku_selected: true,
            ass_danmaku_selected: true,
            json_danmaku_selected: true,
            nfo_task_selected: true,
            cover_task_selected: true,
            json_task_selected: true,
            audio_zone_quality: Some(AudioZoneQuality::AudioLossless),
            audio_output_format: Some(AudioOutputFormat::Flac),
            audio_mp3_bitrate: Some(AudioBitrate::K320),
            audio_embed_metadata: Some(true),
            audio_embed_cover: Some(false),
            download_lyric: Some(false),
            ..Default::default()
        };
        progress.apply_restart_params(&restart_params);
        assert!(!progress.video_task.selected);
        assert!(progress.audio_task.selected);
        assert!(progress.audio_process_task.selected);
        assert!(!progress.video_process_task.merge_selected);
        assert!(!progress.danmaku_task.xml_selected);
        assert!(!progress.subtitle_task.selected);
        assert!(!progress.nfo_task.selected);
        assert!(!progress.lyric_task.selected);
        assert!(progress.cover_task.selected);
        assert!(progress.json_task.selected);
        assert_eq!(
            progress.audio_zone_quality,
            Some(AudioZoneQuality::AudioLossless)
        );
        assert_eq!(
            progress.audio_process_task.output_format,
            AudioOutputFormat::Flac
        );
        assert!(!progress.audio_process_task.embed_cover);
    }
}
