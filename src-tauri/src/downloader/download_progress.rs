use std::{
    path::PathBuf,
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
    config::{AudioOutputFormat, Config, DownloadMode},
    downloader::{
        download_task::DownloadTask,
        tasks::{
            audio_process_task::AudioProcessTask, audio_task::AudioTask, cover_task::CoverTask,
            danmaku_task::DanmakuTask, json_task::JsonTask, nfo_task::NfoTask,
            subtitle_task::SubtitleTask, video_process_task::VideoProcessTask,
            video_task::VideoTask,
        },
    },
    events::DownloadEvent,
    extensions::AppHandleExt,
    plugin::hook_context::{
        AfterPrepareContext, BeforeVideoProcessContext, HookContext, OnCompletedContext,
    },
    types::{
        audio_quality::AudioQuality,
        bangumi_info::BangumiInfo,
        cheese_info::CheeseInfo,
        codec_type::CodecType,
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
    pub create_ts: u64,
    pub completed_ts: Option<u64>,
    pub is_drm: bool,
    pub is_preview: bool,
    pub fail_reason: Option<TaskFailReason>,
    pub notices: Vec<TaskNotice>,
    pub fav_title: Option<String>,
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: None,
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: None,
        };

        Ok(progress)
    }

    #[instrument(level = "error", skip_all)]
    #[allow(clippy::too_many_lines)]
    pub async fn process(&mut self, download_task: &Arc<DownloadTask>) -> eyre::Result<()> {
        let app = &download_task.app;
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

        let mut player_info = None;
        let mut episode_info = None;

        if !self.video_task.is_completed() && self.video_task.content_length != 0 {
            self.video_task
                .process(download_task, self)
                .await
                .wrap_err("下载视频文件失败")?;
            tracing::debug!("视频下载任务完成");
        }

        if !self.audio_task.is_completed() && self.audio_task.content_length != 0 {
            self.audio_task
                .process(download_task, self)
                .await
                .wrap_err("下载音频文件失败")?;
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
            download_task.update_progress(|p| {
                p.video_process_task.skipped = true;
                p.video_process_task.completed = true;
            });
            tracing::debug!("受版权保护(DRM)，无法处理，已跳过视频处理任务");
        } else if !video_process_task_is_completed {
            self.video_process_task
                .process(download_task, self, &mut player_info)
                .await
                .wrap_err("视频处理失败")?;
            tracing::debug!("视频处理任务完成");
        }

        if !self.danmaku_task.is_completed() {
            self.danmaku_task
                .process(download_task, self)
                .await
                .wrap_err("下载弹幕失败")?;
            tracing::debug!("弹幕下载任务完成");
        }

        if !self.subtitle_task.is_completed() {
            self.subtitle_task
                .process(download_task, self, &mut player_info)
                .await
                .wrap_err("下载字幕失败")?;
            tracing::debug!("字幕下载任务完成");
        }

        if !self.cover_task.is_completed() {
            self.cover_task
                .process(download_task, self)
                .await
                .wrap_err("下载封面失败")?;
            tracing::debug!("封面下载任务完成");
        }

        if !self.nfo_task.is_completed() {
            self.nfo_task
                .process(download_task, self, &mut episode_info)
                .await
                .wrap_err("下载NFO失败")?;
            tracing::debug!("NFO下载任务完成");
        }

        if !self.json_task.is_completed() {
            self.json_task
                .process(download_task, self, &mut episode_info)
                .await
                .wrap_err("下载JSON元数据失败")?;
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

    #[instrument(level = "error", skip_all)]
    async fn prepare(&mut self, app: &AppHandle) -> eyre::Result<()> {
        let video_selected = self.video_task.selected;
        let video_completed = self.video_task.completed;
        let audio_selected = self.audio_task.selected;
        let audio_completed = self.audio_task.completed;

        if (!video_selected && !audio_selected) || (video_completed && audio_completed) {
            // 如果视频和音频都没有选中，或者都已经完成，则更新需要格式化的字段就返回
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

                if video_selected && !video_completed {
                    // 如果视频被选中且未完成，则准备视频任务
                    self.video_task.prepare_normal(app, &media_url).await?;
                }

                if audio_selected && !audio_completed {
                    // 如果音频被选中且未完成，则准备音频任务
                    self.audio_task.prepare_normal(app, &media_url).await;
                }
            }
            EpisodeType::Bangumi => {
                let media_url = bili_client
                    .get_bangumi_url(self.cid)
                    .await
                    .wrap_err("获取番剧视频链接失败")?;

                self.is_preview = media_url.is_preview != 0;

                if video_selected && !video_completed {
                    // 如果视频被选中且未完成，则准备视频任务
                    self.video_task.prepare_bangumi(app, &media_url).await?;
                }

                if audio_selected && !audio_completed {
                    // 如果音频被选中且未完成，则准备音频任务
                    self.audio_task.prepare_bangumi(app, &media_url).await;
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

                if video_selected && !video_completed {
                    // 如果视频被选中且未完成，则准备视频任务
                    self.video_task.prepare_cheese(app, &media_url).await?;
                }

                if audio_selected && !audio_completed {
                    // 如果音频被选中且未完成，则准备音频任务
                    self.audio_task.prepare_cheese(app, &media_url).await;
                }
            }
        }

        self.update_fmt_fields(app)
            .wrap_err("更新需要格式化的字段失败")?;

        Ok(())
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
            AudioOutputFormat::Original => "m4a",
            AudioOutputFormat::Mp3 => "mp3",
            AudioOutputFormat::Flac => "flac",
        }
    }

    pub fn resolve_output_file(&self) -> (PathBuf, String) {
        let filename = if let Some(output_filename) = self
            .audio_process_task
            .output_filename
            .as_deref()
            .filter(|name| !name.is_empty())
        {
            output_filename.to_string()
        } else if !self.video_task.selected && self.audio_task.selected {
            if self.audio_process_task.selected {
                format!("{}.{}", self.filename, self.target_audio_ext())
            } else {
                format!("{}.m4a", self.filename)
            }
        } else {
            format!("{}.mp4", self.filename)
        };

        (self.episode_dir.join(&filename), filename)
    }

    pub fn apply_restart_params(&mut self, params: &RestartDownloadTaskParams) {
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: fav_title.clone(),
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title,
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
            create_ts,
            completed_ts: None,
            is_drm: false,
            is_preview: false,
            fail_reason: None,
            notices: Vec::new(),
            fav_title: fav_title.clone(),
        };

        progresses.push(progress);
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
            progress.resolve_output_file(),
            (
                PathBuf::from("/tmp/videos/Test Collection/Test Episode.mp4"),
                "Test Episode.mp4".to_string()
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
            progress.resolve_output_file(),
            (PathBuf::from("/tmp/out/song.mp3"), "song.mp3".to_string())
        );

        // Legacy audio-only task without output_filename and audio_process_task.selected == false
        progress.audio_process_task.selected = false;
        progress.audio_process_task.output_filename = None;
        assert_eq!(
            progress.resolve_output_file(),
            (PathBuf::from("/tmp/out/song.m4a"), "song.m4a".to_string())
        );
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
}
