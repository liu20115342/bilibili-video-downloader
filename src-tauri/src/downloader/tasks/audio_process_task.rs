use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};

use eyre::{WrapErr, eyre};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::watch,
};
use tracing::instrument;

use crate::{
    config::{AudioBitrate, AudioOutputFormat},
    downloader::{
        download_progress::DownloadProgress, download_task::DownloadTask,
        download_task_state::DownloadTaskState, episode_type::EpisodeType,
    },
    events::DownloadEvent,
    types::{audio_quality::AudioQuality, task_fail_reason::TaskFailReason},
    utils,
};

const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(250);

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

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AudioMetadataTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<String>,
}

/// RAII guard that removes a temporary file on drop unless disarmed.
pub struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    pub fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Debug, Clone)]
pub struct FfmpegAudioJob {
    pub ffmpeg_program: PathBuf,
    pub input_path: PathBuf,
    pub tmp_output_path: PathBuf,
    pub final_output_path: PathBuf,
    pub args: Vec<OsString>,
    pub duration_us: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfmpegJobOutcome {
    Completed,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfmpegJobError {
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InterruptKind {
    Paused,
    Cancelled,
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

    pub fn effective_output_format(&self, audio_quality: AudioQuality) -> AudioOutputFormat {
        if audio_quality == AudioQuality::AudioDolby {
            return AudioOutputFormat::Original;
        }
        self.actual_output_format.unwrap_or(self.output_format)
    }

    pub fn needs_ffmpeg(&self, audio_quality: AudioQuality, is_raw_flac_source: bool) -> bool {
        let effective = self.effective_output_format(audio_quality);
        if is_raw_flac_source {
            let is_already_target_container =
                matches!(effective, AudioOutputFormat::Original | AudioOutputFormat::Flac);
            !is_already_target_container || self.embed_metadata || self.embed_cover
        } else {
            effective != AudioOutputFormat::Original || self.embed_metadata || self.embed_cover
        }
    }

    #[allow(clippy::too_many_lines)]
    #[instrument(level = "error", skip_all)]
    pub async fn process(
        &self,
        download_task: &Arc<DownloadTask>,
        progress: &mut DownloadProgress,
        cover_path: Option<&Path>,
    ) -> eyre::Result<()> {
        if !self.selected || self.completed || self.skipped {
            return Ok(());
        }

        let audio_quality = progress.audio_task.audio_quality;
        let is_raw_flac_source = progress.is_raw_flac_source();
        let effective_format = self.effective_output_format(audio_quality);
        let ext = format_extension_for_source(effective_format, is_raw_flac_source);
        let input_ext = if is_raw_flac_source { "flac" } else { "m4a" };
        let input_filename = format!("{}.{input_ext}", progress.filename);
        let input_path = progress.episode_dir.join(&input_filename);

        if !input_path.is_file() {
            download_task.update_progress(|p| p.audio_task.mark_uncompleted());
            return Err(eyre!(
                "找不到待处理的原始音频文件`{}`，请[继续]重新下载音频",
                input_path.display()
            ));
        }

        let final_filename = format!("{}.{ext}", progress.filename);
        let final_output_path = progress.episode_dir.join(&final_filename);

        // No-op fast path: container already matches target and neither metadata nor cover embedding requested
        if !self.needs_ffmpeg(audio_quality, is_raw_flac_source) {
            progress.audio_process_task.actual_output_format = Some(effective_format);
            progress.audio_process_task.output_filename = Some(final_filename.clone());
            progress.audio_process_task.completed = true;
            download_task.update_progress(|p| {
                p.audio_process_task.actual_output_format = Some(effective_format);
                p.audio_process_task.output_filename = Some(final_filename);
                p.audio_process_task.completed = true;
            });
            return Ok(());
        }

        let ffmpeg_program = utils::get_ffmpeg_program().wrap_err("获取FFmpeg程序路径失败")?;
        let tmp_output_path = progress
            .episode_dir
            .join(format!("{}.tmp.{ext}", progress.filename));

        let metadata = if self.embed_metadata {
            Some(extract_audio_metadata(progress))
        } else {
            None
        };
        let embed_cover_path = if self.embed_cover { cover_path } else { None };

        let args = build_ffmpeg_audio_args(
            &input_path,
            embed_cover_path,
            &tmp_output_path,
            effective_format,
            self.mp3_bitrate,
            audio_quality,
            is_raw_flac_source,
            metadata.as_ref(),
        );

        let duration_us = progress.duration.saturating_mul(1_000_000);
        let job = FfmpegAudioJob {
            ffmpeg_program,
            input_path,
            tmp_output_path,
            final_output_path,
            args,
            duration_us,
        };

        let mut state_receiver = download_task.state_sender.subscribe();
        let mut cancel_receiver = download_task.cancel_sender.subscribe();
        let mut delete_receiver = download_task.delete_sender.subscribe();
        let mut restart_receiver = download_task.restart_sender.subscribe();

        loop {
            if *state_receiver.borrow() != DownloadTaskState::Downloading {
                tokio::select! {
                    res = state_receiver.changed() => {
                        if res.is_err() {
                            return Ok(());
                        }
                        continue;
                    }
                    _ = cancel_receiver.changed() => return Ok(()),
                    _ = delete_receiver.changed() => return Ok(()),
                    _ = restart_receiver.changed() => return Ok(()),
                }
            }

            let (interrupt_tx, mut interrupt_rx) = watch::channel(false);
            let interrupt_reason = Arc::new(parking_lot::Mutex::new(None::<InterruptKind>));

            let mut watcher_state = download_task.state_sender.subscribe();
            let mut watcher_cancel = download_task.cancel_sender.subscribe();
            let mut watcher_delete = download_task.delete_sender.subscribe();
            let mut watcher_restart = download_task.restart_sender.subscribe();
            let reason_clone = interrupt_reason.clone();
            let watcher_tx = interrupt_tx.clone();

            let _watcher_guard = AbortOnDrop(tokio::spawn(async move {
                loop {
                    tokio::select! {
                        res = watcher_state.changed() => {
                            if res.is_err() {
                                *reason_clone.lock() = Some(InterruptKind::Cancelled);
                                let _ = watcher_tx.send(true);
                                break;
                            }
                            if *watcher_state.borrow() != DownloadTaskState::Downloading {
                                *reason_clone.lock() = Some(InterruptKind::Paused);
                                let _ = watcher_tx.send(true);
                                break;
                            }
                        }
                        _ = watcher_cancel.changed() => {
                            *reason_clone.lock() = Some(InterruptKind::Cancelled);
                            let _ = watcher_tx.send(true);
                            break;
                        }
                        _ = watcher_delete.changed() => {
                            *reason_clone.lock() = Some(InterruptKind::Cancelled);
                            let _ = watcher_tx.send(true);
                            break;
                        }
                        _ = watcher_restart.changed() => {
                            *reason_clone.lock() = Some(InterruptKind::Cancelled);
                            let _ = watcher_tx.send(true);
                            break;
                        }
                    }
                }
            }));

            let app = download_task.app.clone();
            let task_id = progress.task_id.clone();
            let job_clone = job.clone();

            let runner_handle = tokio::spawn(async move {
                run_ffmpeg_audio_job(
                    &job_clone,
                    |percentage| {
                        let _ = DownloadEvent::AudioProcessProgress {
                            task_id: task_id.clone(),
                            percentage,
                        }
                        .emit(&app);
                    },
                    &mut interrupt_rx,
                )
                .await
            });
            let mut runner_guard = AbortOnDrop(runner_handle);

            let run_result = (&mut runner_guard.0)
                .await
                .wrap_err("音频后处理任务执行异常")?;

            match run_result {
                Ok(FfmpegJobOutcome::Completed) => {
                    progress.audio_process_task.actual_output_format = Some(effective_format);
                    progress.audio_process_task.output_filename = Some(final_filename.clone());
                    progress.audio_process_task.completed = true;
                    download_task.update_progress(|p| {
                        p.audio_process_task.actual_output_format = Some(effective_format);
                        p.audio_process_task.output_filename = Some(final_filename);
                        p.audio_process_task.completed = true;
                    });
                    return Ok(());
                }
                Ok(FfmpegJobOutcome::Interrupted) => {
                    let kind = *interrupt_reason.lock();
                    if kind == Some(InterruptKind::Paused) {
                        tracing::debug!("音频后处理因任务暂停而中断，等待恢复后重试");
                        continue;
                    }
                    tracing::debug!("音频后处理因任务取消/删除/重来而中止");
                    return Ok(());
                }
                Err(err) => {
                    let fail_reason = TaskFailReason::TranscodeFailed {
                        detail: err.detail.clone(),
                        retained_filename: Some(input_filename.clone()),
                    };
                    progress.fail_reason = Some(fail_reason.clone());
                    download_task.update_progress(|p| {
                        p.fail_reason = Some(fail_reason);
                    });
                    return Err(eyre!(
                        "音频转码失败，已保留原始文件`{input_filename}`: {}",
                        err.detail
                    ));
                }
            }
        }
    }
}

pub fn format_extension_for_source(
    format: AudioOutputFormat,
    is_raw_flac_source: bool,
) -> &'static str {
    match format {
        AudioOutputFormat::Original => {
            if is_raw_flac_source {
                "flac"
            } else {
                "m4a"
            }
        }
        AudioOutputFormat::Mp3 => "mp3",
        AudioOutputFormat::Flac => "flac",
    }
}

pub fn bitrate_arg(bitrate: AudioBitrate) -> &'static str {
    match bitrate {
        AudioBitrate::K128 => "128k",
        AudioBitrate::K192 => "192k",
        AudioBitrate::K320 => "320k",
    }
}

pub fn extract_audio_metadata(progress: &DownloadProgress) -> AudioMetadataTags {
    let trimmed_part = progress
        .part_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let trimmed_episode = progress.episode_title.trim();
    let trimmed_collection = progress.collection_title.trim();
    let trimmed_fav = progress
        .fav_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let trimmed_up = progress
        .up_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let trimmed_singer = progress
        .audio_singer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let title = trimmed_part
        .or((!trimmed_episode.is_empty()).then_some(trimmed_episode))
        .map(str::to_string);
    let artist = if progress.episode_type == EpisodeType::Audio {
        trimmed_singer.or(trimmed_up)
    } else {
        trimmed_up
    }
    .map(str::to_string);
    let album = trimmed_fav
        .or((!trimmed_collection.is_empty()).then_some(trimmed_collection))
        .or_else(|| {
            if trimmed_part.is_some() && !trimmed_episode.is_empty() {
                Some(trimmed_episode)
            } else {
                None
            }
        })
        .map(str::to_string);
    let track = progress
        .part_order
        .filter(|&n| n > 0)
        .or_else(|| (progress.episode_order > 0).then_some(progress.episode_order))
        .map(|n| n.to_string());

    AudioMetadataTags {
        title,
        artist,
        album,
        track,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_ffmpeg_audio_args(
    input_path: &Path,
    cover_path: Option<&Path>,
    tmp_output_path: &Path,
    effective_format: AudioOutputFormat,
    mp3_bitrate: AudioBitrate,
    audio_quality: AudioQuality,
    is_raw_flac_source: bool,
    metadata: Option<&AudioMetadataTags>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let push_str = |args: &mut Vec<OsString>, s: &str| args.push(OsString::from(s));

    push_str(&mut args, "-y");
    push_str(&mut args, "-i");
    args.push(input_path.as_os_str().to_os_string());

    if let Some(cover) = cover_path {
        push_str(&mut args, "-i");
        args.push(cover.as_os_str().to_os_string());
    }

    push_str(&mut args, "-map");
    push_str(&mut args, "0:a:0");
    if cover_path.is_some() {
        push_str(&mut args, "-map");
        push_str(&mut args, "1:v:0");
    }

    match effective_format {
        AudioOutputFormat::Mp3 => {
            push_str(&mut args, "-c:a");
            push_str(&mut args, "libmp3lame");
            push_str(&mut args, "-b:a");
            push_str(&mut args, bitrate_arg(mp3_bitrate));
            push_str(&mut args, "-ac");
            push_str(&mut args, "2");
            if cover_path.is_some() {
                push_str(&mut args, "-c:v");
                push_str(&mut args, "mjpeg");
                push_str(&mut args, "-pix_fmt");
                push_str(&mut args, "yuvj420p");
                push_str(&mut args, "-disposition:v:0");
                push_str(&mut args, "attached_pic");
                push_str(&mut args, "-metadata:s:v");
                push_str(&mut args, "title=Album cover");
                push_str(&mut args, "-metadata:s:v");
                push_str(&mut args, "comment=Cover (front)");
            }
            push_str(&mut args, "-id3v2_version");
            push_str(&mut args, "3");
            push_metadata_args(&mut args, metadata);
            push_str(&mut args, "-f");
            push_str(&mut args, "mp3");
        }
        AudioOutputFormat::Original if is_raw_flac_source => {
            push_str(&mut args, "-c:a");
            push_str(&mut args, "copy");
            if cover_path.is_some() {
                push_str(&mut args, "-c:v");
                push_str(&mut args, "mjpeg");
                push_str(&mut args, "-pix_fmt");
                push_str(&mut args, "yuvj420p");
                push_str(&mut args, "-disposition:v:0");
                push_str(&mut args, "attached_pic");
            }
            push_metadata_args(&mut args, metadata);
            push_str(&mut args, "-f");
            push_str(&mut args, "flac");
        }
        AudioOutputFormat::Original => {
            push_str(&mut args, "-c:a");
            push_str(&mut args, "copy");
            if cover_path.is_some() {
                push_str(&mut args, "-c:v");
                push_str(&mut args, "mjpeg");
                push_str(&mut args, "-pix_fmt");
                push_str(&mut args, "yuvj420p");
                push_str(&mut args, "-disposition:v:0");
                push_str(&mut args, "attached_pic");
            }
            push_metadata_args(&mut args, metadata);
            push_str(&mut args, "-movflags");
            push_str(&mut args, "+faststart");
            push_str(&mut args, "-f");
            push_str(&mut args, "mp4");
        }
        AudioOutputFormat::Flac => {
            if audio_quality == AudioQuality::AudioHiRes || is_raw_flac_source {
                push_str(&mut args, "-c:a");
                push_str(&mut args, "copy");
            } else {
                push_str(&mut args, "-c:a");
                push_str(&mut args, "flac");
                push_str(&mut args, "-sample_fmt");
                push_str(&mut args, "s16");
            }
            if cover_path.is_some() {
                push_str(&mut args, "-c:v");
                push_str(&mut args, "mjpeg");
                push_str(&mut args, "-pix_fmt");
                push_str(&mut args, "yuvj420p");
                push_str(&mut args, "-disposition:v:0");
                push_str(&mut args, "attached_pic");
            }
            push_metadata_args(&mut args, metadata);
            push_str(&mut args, "-f");
            push_str(&mut args, "flac");
        }
    }

    push_str(&mut args, "-progress");
    push_str(&mut args, "pipe:1");
    push_str(&mut args, "-nostats");
    push_str(&mut args, "-loglevel");
    push_str(&mut args, "error");
    args.push(tmp_output_path.as_os_str().to_os_string());

    args
}

fn push_metadata_args(args: &mut Vec<OsString>, metadata: Option<&AudioMetadataTags>) {
    let Some(tags) = metadata else {
        return;
    };

    let pairs = [
        ("title", tags.title.as_deref()),
        ("artist", tags.artist.as_deref()),
        ("album", tags.album.as_deref()),
        ("track", tags.track.as_deref()),
    ];

    for (key, value) in pairs {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            args.push(OsString::from("-metadata"));
            args.push(OsString::from(format!("{key}={value}")));
        }
    }
}

#[allow(clippy::cast_precision_loss)]
pub fn parse_ffmpeg_progress_line(line: &str, duration_us: u64) -> Option<f64> {
    let trimmed = line.trim();
    let raw_us = trimmed
        .strip_prefix("out_time_us=")
        .or_else(|| trimmed.strip_prefix("out_time_ms="))?;

    let time_us: i64 = raw_us.parse().ok()?;
    if time_us < 0 {
        return Some(0.0);
    }

    if duration_us == 0 {
        return Some(0.0);
    }

    let pct = (time_us as f64 / duration_us as f64) * 100.0;
    Some(pct.clamp(0.0, 100.0))
}

fn extract_concise_stderr(stderr: &str, status_fallback: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();

    if lines.is_empty() {
        return status_fallback.to_string();
    }

    let start = lines.len().saturating_sub(3);
    let joined = lines[start..].join(" | ");
    if joined.chars().count() > 300 {
        let truncated: String = joined.chars().take(300).collect();
        format!("{truncated}...")
    } else {
        joined
    }
}

fn replace_file(tmp_path: &Path, final_path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        if final_path.exists() {
            std::fs::remove_file(final_path)?;
        }
    }
    std::fs::rename(tmp_path, final_path)
}

#[allow(clippy::too_many_lines)]
pub async fn run_ffmpeg_audio_job<F>(
    job: &FfmpegAudioJob,
    mut on_progress: F,
    interrupt_rx: &mut watch::Receiver<bool>,
) -> Result<FfmpegJobOutcome, FfmpegJobError>
where
    F: FnMut(f64),
{
    if *interrupt_rx.borrow() {
        return Ok(FfmpegJobOutcome::Interrupted);
    }

    let mut tmp_guard = TempFileGuard::new(job.tmp_output_path.clone());

    let mut command = Command::new(&job.ffmpeg_program);
    command
        .args(&job.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        command.creation_flags(0x0800_0000);
    }

    let mut child = command.spawn().map_err(|err| FfmpegJobError {
        detail: format!("启动FFmpeg失败: {err}"),
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stderr_handle = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut last_emit: Option<Instant> = None;

    if let Some(stdout) = stdout {
        let mut lines = BufReader::new(stdout).lines();
        loop {
            tokio::select! {
                biased;
                res = interrupt_rx.changed() => {
                    if res.is_err() || *interrupt_rx.borrow() {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        stderr_handle.abort();
                        return Ok(FfmpegJobOutcome::Interrupted);
                    }
                }
                line_res = lines.next_line() => {
                    match line_res {
                        Ok(Some(line)) => {
                            if let Some(pct) = parse_ffmpeg_progress_line(&line, job.duration_us)
                                && last_emit.is_none_or(|t| t.elapsed() >= PROGRESS_EMIT_INTERVAL)
                            {
                                on_progress(pct);
                                last_emit = Some(Instant::now());
                            }
                        }
                        Ok(None) => break,
                        Err(_) => break,
                    }
                }
            }
        }
    }

    let status = tokio::select! {
        biased;
        res = interrupt_rx.changed() => {
            if res.is_err() || *interrupt_rx.borrow() {
                let _ = child.kill().await;
                let _ = child.wait().await;
                stderr_handle.abort();
                return Ok(FfmpegJobOutcome::Interrupted);
            }
            child.wait().await.map_err(|err| FfmpegJobError {
                detail: format!("等待FFmpeg退出失败: {err}"),
            })?
        }
        wait_res = child.wait() => {
            wait_res.map_err(|err| FfmpegJobError {
                detail: format!("等待FFmpeg退出失败: {err}"),
            })?
        }
    };

    let stderr_text = stderr_handle.await.unwrap_or_default();

    if !status.success() {
        let fallback = format!("FFmpeg退出异常: {status}");
        let detail = extract_concise_stderr(&stderr_text, &fallback);
        return Err(FfmpegJobError { detail });
    }

    let tmp_len = std::fs::metadata(&job.tmp_output_path)
        .map(|m| m.len())
        .unwrap_or(0);
    if tmp_len == 0 {
        let detail = extract_concise_stderr(&stderr_text, "FFmpeg输出文件为空");
        return Err(FfmpegJobError { detail });
    }

    replace_file(&job.tmp_output_path, &job.final_output_path).map_err(|err| FfmpegJobError {
        detail: format!(
            "将临时文件`{}`替换为`{}`失败: {err}",
            job.tmp_output_path.display(),
            job.final_output_path.display()
        ),
    })?;
    tmp_guard.disarm();

    if job.input_path != job.final_output_path
        && let Err(err) = std::fs::remove_file(&job.input_path)
    {
        tracing::warn!("删除中间音频文件`{}`失败: {err}", job.input_path.display());
    }

    on_progress(100.0);

    Ok(FfmpegJobOutcome::Completed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ffmpeg_progress_line_clamps_and_handles_edge_cases() {
        assert_eq!(
            parse_ffmpeg_progress_line("out_time_us=5000000", 10_000_000),
            Some(50.0)
        );
        assert_eq!(
            parse_ffmpeg_progress_line("out_time_us=15000000", 10_000_000),
            Some(100.0)
        );
        assert_eq!(
            parse_ffmpeg_progress_line("out_time_us=-100", 10_000_000),
            Some(0.0)
        );
        assert_eq!(
            parse_ffmpeg_progress_line("out_time_us=N/A", 10_000_000),
            None
        );
        assert_eq!(
            parse_ffmpeg_progress_line("out_time_ms=2500000", 10_000_000),
            Some(25.0)
        );
        assert_eq!(
            parse_ffmpeg_progress_line("out_time_us=5000000", 0),
            Some(0.0)
        );
        assert_eq!(
            parse_ffmpeg_progress_line("progress=continue", 10_000_000),
            None
        );
    }

    #[test]
    fn extract_audio_metadata_follows_priority_and_omits_empty_fields() {
        let mut progress = DownloadProgress {
            collection_title: "My Collection".to_string(),
            episode_title: "Episode One".to_string(),
            episode_order: 2,
            part_title: Some("Part B".to_string()),
            part_order: Some(5),
            up_name: Some("UP Master".to_string()),
            fav_title: Some("Fav Playlist".to_string()),
            ..Default::default()
        };

        let tags = extract_audio_metadata(&progress);
        assert_eq!(tags.title.as_deref(), Some("Part B"));
        assert_eq!(tags.artist.as_deref(), Some("UP Master"));
        assert_eq!(tags.album.as_deref(), Some("Fav Playlist"));
        assert_eq!(tags.track.as_deref(), Some("5"));

        // Video tasks keep artist = up_name even if audio_singer is populated
        progress.audio_singer = Some("Ignored Singer".to_string());
        assert_eq!(
            extract_audio_metadata(&progress).artist.as_deref(),
            Some("UP Master")
        );

        // Audio zone tasks use audio_singer when non-empty, falling back to up_name
        progress.episode_type = EpisodeType::Audio;
        progress.audio_singer = Some("茶理理".to_string());
        assert_eq!(
            extract_audio_metadata(&progress).artist.as_deref(),
            Some("茶理理")
        );
        progress.audio_singer = Some("   ".to_string());
        assert_eq!(
            extract_audio_metadata(&progress).artist.as_deref(),
            Some("UP Master")
        );
        progress.audio_singer = None;
        assert_eq!(
            extract_audio_metadata(&progress).artist.as_deref(),
            Some("UP Master")
        );
        progress.episode_type = EpisodeType::Normal;

        // Without fav_title, falls back to collection_title
        progress.fav_title = None;
        assert_eq!(
            extract_audio_metadata(&progress).album.as_deref(),
            Some("My Collection")
        );

        // Without fav_title & collection_title, multi-part falls back to episode_title
        progress.collection_title.clear();
        assert_eq!(
            extract_audio_metadata(&progress).album.as_deref(),
            Some("Episode One")
        );

        // Without part_order, falls back to episode_order; empty up_name omitted
        progress.part_order = None;
        progress.up_name = Some("   ".to_string());
        let tags2 = extract_audio_metadata(&progress);
        assert_eq!(tags2.artist, None);
        assert_eq!(tags2.track.as_deref(), Some("2"));
    }

    #[test]
    fn temp_file_guard_deletes_on_drop_unless_disarmed() {
        let dir = std::env::temp_dir().join(format!("bvd-guard-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let p1 = dir.join("removed.tmp");
        std::fs::write(&p1, b"abc").unwrap();
        {
            let _guard = TempFileGuard::new(p1.clone());
        }
        assert!(!p1.exists());

        let p2 = dir.join("kept.tmp");
        std::fs::write(&p2, b"abc").unwrap();
        {
            let mut guard = TempFileGuard::new(p2.clone());
            guard.disarm();
        }
        assert!(p2.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    mod ffmpeg_integration_tests {
        use std::process::Command as StdCommand;

        use super::*;

        struct TempDirGuard(PathBuf);

        impl TempDirGuard {
            fn new(prefix: &str) -> Self {
                let dir =
                    std::env::temp_dir().join(format!("bvd-{prefix}-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&dir).expect("create temp test dir");
                Self(dir)
            }
            fn path(&self) -> &Path {
                &self.0
            }
        }

        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        fn sidecar_ffmpeg_path() -> PathBuf {
            let arch = if cfg!(target_arch = "aarch64") {
                "aarch64-apple-darwin"
            } else {
                "x86_64-apple-darwin"
            };
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("ffmpeg")
                .join(format!(
                    "com.lanyeeee.bilibili-video-downloader-ffmpeg-{arch}"
                ))
        }

        /// Write a minimal valid 1-second 44.1kHz stereo 16-bit PCM WAV (sine wave).
        fn write_test_wav(path: &Path, sample_rate: u32, bits_per_sample: u16, duration_sec: u32) {
            let channels: u16 = 2;
            let num_samples = sample_rate * duration_sec;
            let bytes_per_sample = u32::from(bits_per_sample / 8);
            let block_align = channels * (bits_per_sample / 8);
            let byte_rate = sample_rate * u32::from(block_align);
            let data_size = num_samples * u32::from(channels) * bytes_per_sample;
            let riff_size = 36 + data_size;

            let mut buf = Vec::with_capacity((44 + data_size) as usize);
            buf.extend_from_slice(b"RIFF");
            buf.extend_from_slice(&riff_size.to_le_bytes());
            buf.extend_from_slice(b"WAVE");
            buf.extend_from_slice(b"fmt ");
            buf.extend_from_slice(&16u32.to_le_bytes());
            buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
            buf.extend_from_slice(&channels.to_le_bytes());
            buf.extend_from_slice(&sample_rate.to_le_bytes());
            buf.extend_from_slice(&byte_rate.to_le_bytes());
            buf.extend_from_slice(&block_align.to_le_bytes());
            buf.extend_from_slice(&bits_per_sample.to_le_bytes());
            buf.extend_from_slice(b"data");
            buf.extend_from_slice(&data_size.to_le_bytes());

            for i in 0..num_samples {
                let t = i as f64 / f64::from(sample_rate);
                let sample = (t * 440.0 * std::f64::consts::TAU).sin();
                for _ in 0..channels {
                    if bits_per_sample == 16 {
                        #[allow(clippy::cast_possible_truncation)]
                        let v = (sample * 16000.0) as i16;
                        buf.extend_from_slice(&v.to_le_bytes());
                    } else {
                        #[allow(clippy::cast_possible_truncation)]
                        let v = (sample * 4_000_000.0) as i32;
                        let bytes = v.to_le_bytes();
                        buf.extend_from_slice(&bytes[0..3]);
                    }
                }
            }
            std::fs::write(path, buf).expect("write wav");
        }

        /// Write a minimal valid 2x2 solid red RGB PNG using standard zlib/DEFLATE stored block.
        fn write_test_png(path: &Path) {
            fn crc32(data: &[u8]) -> u32 {
                let mut crc = 0xFFFF_FFFFu32;
                for &b in data {
                    crc ^= u32::from(b);
                    for _ in 0..8 {
                        if (crc & 1) != 0 {
                            crc = (crc >> 1) ^ 0xEDB8_8320;
                        } else {
                            crc >>= 1;
                        }
                    }
                }
                !crc
            }
            fn adler32(data: &[u8]) -> u32 {
                let mut a = 1u32;
                let mut b = 0u32;
                for &byte in data {
                    a = (a + u32::from(byte)) % 65521;
                    b = (b + a) % 65521;
                }
                (b << 16) | a
            }
            fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
                #[allow(clippy::cast_possible_truncation)]
                out.extend_from_slice(&(data.len() as u32).to_be_bytes());
                let start = out.len();
                out.extend_from_slice(chunk_type);
                out.extend_from_slice(data);
                let crc = crc32(&out[start..]);
                out.extend_from_slice(&crc.to_be_bytes());
            }

            let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
            // IHDR: 2x2, 8-bit RGB
            let mut ihdr = Vec::new();
            ihdr.extend_from_slice(&2u32.to_be_bytes());
            ihdr.extend_from_slice(&2u32.to_be_bytes());
            ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
            push_chunk(&mut png, b"IHDR", &ihdr);

            // Raw scanlines: 2 rows * (1 filter byte + 2*3 RGB bytes) = 14 bytes
            let raw: [u8; 14] = [0, 255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0];
            let mut zlib = Vec::new();
            zlib.extend_from_slice(&[0x78, 0x01]); // zlib header
            zlib.push(0x01); // final stored block
            let len = raw.len() as u16;
            zlib.extend_from_slice(&len.to_le_bytes());
            zlib.extend_from_slice(&(!len).to_le_bytes());
            zlib.extend_from_slice(&raw);
            zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
            push_chunk(&mut png, b"IDAT", &zlib);
            push_chunk(&mut png, b"IEND", &[]);
            std::fs::write(path, png).expect("write png");
        }

        fn make_m4a_with_afconvert(wav_path: &Path, out_m4a: &Path, data_format: &str) {
            let status = StdCommand::new("/usr/bin/afconvert")
                .args(["-f", "m4af", "-d", data_format])
                .arg(wav_path)
                .arg(out_m4a)
                .status()
                .expect("run afconvert");
            assert!(
                status.success(),
                "afconvert failed for format {data_format}"
            );
        }

        fn make_eac3_m4a_with_system_ffmpeg(wav_path: &Path, out_m4a: &Path) -> bool {
            let candidates = [
                "ffmpeg",
                "/opt/homebrew/bin/ffmpeg",
                "/usr/local/bin/ffmpeg",
            ];
            for bin in candidates {
                if let Ok(status) = StdCommand::new(bin)
                    .args(["-y", "-loglevel", "error", "-i"])
                    .arg(wav_path)
                    .args(["-c:a", "eac3", "-b:a", "192k", "-f", "mp4"])
                    .arg(out_m4a)
                    .status()
                    && status.success()
                {
                    return true;
                }
            }
            false
        }

        fn sample_tags() -> AudioMetadataTags {
            AudioMetadataTags {
                title: Some("Test Song".to_string()),
                artist: Some("Bili Artist".to_string()),
                album: Some("Fav Album".to_string()),
                track: Some("1".to_string()),
            }
        }

        #[tokio::test]
        async fn real_ffmpeg_mp3_320k_with_cover_and_metadata_deletes_m4a() {
            let dir = TempDirGuard::new("mp3");
            let wav = dir.path().join("src.wav");
            let input_m4a = dir.path().join("track.m4a");
            let cover_png = dir.path().join("cover.png");
            let tmp_mp3 = dir.path().join("track.tmp.mp3");
            let final_mp3 = dir.path().join("track.mp3");

            write_test_wav(&wav, 44100, 16, 1);
            make_m4a_with_afconvert(&wav, &input_m4a, "aac");
            write_test_png(&cover_png);

            let tags = sample_tags();
            let args = build_ffmpeg_audio_args(
                &input_m4a,
                Some(&cover_png),
                &tmp_mp3,
                AudioOutputFormat::Mp3,
                AudioBitrate::K320,
                AudioQuality::Audio192K,
                false,
                Some(&tags),
            );

            let job = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: input_m4a.clone(),
                tmp_output_path: tmp_mp3.clone(),
                final_output_path: final_mp3.clone(),
                args,
                duration_us: 1_000_000,
            };

            let (_tx, mut rx) = watch::channel(false);
            let mut progress_ticks = Vec::new();
            let outcome = run_ffmpeg_audio_job(&job, |p| progress_ticks.push(p), &mut rx)
                .await
                .expect("mp3 transcode should succeed");

            assert_eq!(outcome, FfmpegJobOutcome::Completed);
            assert!(final_mp3.is_file());
            assert!(std::fs::metadata(&final_mp3).unwrap().len() > 0);
            assert!(!tmp_mp3.exists());
            assert!(!input_m4a.exists(), "intermediate .m4a should be deleted");
            assert_eq!(progress_ticks.last().copied(), Some(100.0));
            // Verify ID3v2.3 header
            let bytes = std::fs::read(&final_mp3).unwrap();
            assert_eq!(&bytes[0..5], b"ID3\x03\x00");
        }

        #[tokio::test]
        async fn real_ffmpeg_m4a_hires_flac_and_dolby_eac3_with_f_mp4() {
            let dir = TempDirGuard::new("m4a");
            let cover_png = dir.path().join("cover.png");
            write_test_png(&cover_png);
            let tags = sample_tags();

            // 1. Hi-Res 24-bit 96kHz FLAC-in-MP4
            let hires_wav = dir.path().join("hires.wav");
            let hires_m4a = dir.path().join("hires.m4a");
            let hires_tmp = dir.path().join("hires.tmp.m4a");
            write_test_wav(&hires_wav, 96000, 24, 1);
            make_m4a_with_afconvert(&hires_wav, &hires_m4a, "flac");

            let hires_args = build_ffmpeg_audio_args(
                &hires_m4a,
                Some(&cover_png),
                &hires_tmp,
                AudioOutputFormat::Original,
                AudioBitrate::K320,
                AudioQuality::AudioHiRes,
                false,
                Some(&tags),
            );
            let hires_job = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: hires_m4a.clone(),
                tmp_output_path: hires_tmp.clone(),
                final_output_path: hires_m4a.clone(),
                args: hires_args,
                duration_us: 1_000_000,
            };
            let (_tx1, mut rx1) = watch::channel(false);
            let outcome = run_ffmpeg_audio_job(&hires_job, |_| {}, &mut rx1)
                .await
                .expect("Hi-Res M4A -f mp4 remux with cover+metadata should succeed");
            assert_eq!(outcome, FfmpegJobOutcome::Completed);
            assert!(hires_m4a.is_file());
            assert!(std::fs::metadata(&hires_m4a).unwrap().len() > 0);
            assert!(!hires_tmp.exists());

            // 2. Dolby Atmos E-AC-3 in MP4
            let dolby_wav = dir.path().join("dolby.wav");
            let dolby_m4a = dir.path().join("dolby.m4a");
            let dolby_tmp = dir.path().join("dolby.tmp.m4a");
            write_test_wav(&dolby_wav, 48000, 16, 1);
            assert!(
                make_eac3_m4a_with_system_ffmpeg(&dolby_wav, &dolby_m4a),
                "system ffmpeg required to synthesize E-AC-3 test input"
            );

            let dolby_args = build_ffmpeg_audio_args(
                &dolby_m4a,
                Some(&cover_png),
                &dolby_tmp,
                AudioOutputFormat::Original,
                AudioBitrate::K320,
                AudioQuality::AudioDolby,
                false,
                Some(&tags),
            );
            let dolby_job = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: dolby_m4a.clone(),
                tmp_output_path: dolby_tmp.clone(),
                final_output_path: dolby_m4a.clone(),
                args: dolby_args,
                duration_us: 1_000_000,
            };
            let (_tx2, mut rx2) = watch::channel(false);
            let outcome = run_ffmpeg_audio_job(&dolby_job, |_| {}, &mut rx2)
                .await
                .expect("Dolby E-AC-3 M4A -f mp4 remux with cover+metadata should succeed");
            assert_eq!(outcome, FfmpegJobOutcome::Completed);
            assert!(dolby_m4a.is_file());
            assert!(std::fs::metadata(&dolby_m4a).unwrap().len() > 0);
            assert!(!dolby_tmp.exists());
        }

        #[tokio::test]
        async fn real_ffmpeg_flac_hires_copy_and_aac_s16_both_succeed() {
            let dir = TempDirGuard::new("flac");
            let cover_png = dir.path().join("cover.png");
            write_test_png(&cover_png);
            let tags = sample_tags();

            // 1. Hi-Res FLAC-in-MP4 -> FLAC via -c:a copy
            let hires_wav = dir.path().join("hires.wav");
            let hires_m4a = dir.path().join("hires.m4a");
            let hires_tmp = dir.path().join("hires.tmp.flac");
            let hires_flac = dir.path().join("hires.flac");
            write_test_wav(&hires_wav, 96000, 24, 1);
            make_m4a_with_afconvert(&hires_wav, &hires_m4a, "flac");

            let hires_args = build_ffmpeg_audio_args(
                &hires_m4a,
                Some(&cover_png),
                &hires_tmp,
                AudioOutputFormat::Flac,
                AudioBitrate::K320,
                AudioQuality::AudioHiRes,
                false,
                Some(&tags),
            );
            assert!(hires_args.iter().any(|a| a == "copy"));
            let hires_job = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: hires_m4a.clone(),
                tmp_output_path: hires_tmp.clone(),
                final_output_path: hires_flac.clone(),
                args: hires_args,
                duration_us: 1_000_000,
            };
            let (_tx1, mut rx1) = watch::channel(false);
            let outcome = run_ffmpeg_audio_job(&hires_job, |_| {}, &mut rx1)
                .await
                .expect("Hi-Res FLAC copy should succeed");
            assert_eq!(outcome, FfmpegJobOutcome::Completed);
            assert!(hires_flac.is_file());
            assert!(!hires_m4a.exists());
            assert_eq!(&std::fs::read(&hires_flac).unwrap()[0..4], b"fLaC");

            // 2. AAC-in-MP4 -> FLAC via -c:a flac -sample_fmt s16
            let aac_wav = dir.path().join("aac.wav");
            let aac_m4a = dir.path().join("aac.m4a");
            let aac_tmp = dir.path().join("aac.tmp.flac");
            let aac_flac = dir.path().join("aac.flac");
            write_test_wav(&aac_wav, 44100, 16, 1);
            make_m4a_with_afconvert(&aac_wav, &aac_m4a, "aac");

            let aac_args = build_ffmpeg_audio_args(
                &aac_m4a,
                Some(&cover_png),
                &aac_tmp,
                AudioOutputFormat::Flac,
                AudioBitrate::K320,
                AudioQuality::Audio192K,
                false,
                Some(&tags),
            );
            assert!(aac_args.iter().any(|a| a == "s16"));
            let aac_job = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: aac_m4a.clone(),
                tmp_output_path: aac_tmp.clone(),
                final_output_path: aac_flac.clone(),
                args: aac_args,
                duration_us: 1_000_000,
            };
            let (_tx2, mut rx2) = watch::channel(false);
            let outcome = run_ffmpeg_audio_job(&aac_job, |_| {}, &mut rx2)
                .await
                .expect("AAC->FLAC s16 transcode should succeed");
            assert_eq!(outcome, FfmpegJobOutcome::Completed);
            assert!(aac_flac.is_file());
            assert!(!aac_m4a.exists());
            assert_eq!(&std::fs::read(&aac_flac).unwrap()[0..4], b"fLaC");
        }

        #[tokio::test]
        async fn real_ffmpeg_transcode_failure_retains_m4a_and_cleans_tmp() {
            let dir = TempDirGuard::new("fail");
            let corrupt_m4a = dir.path().join("broken.m4a");
            let tmp_mp3 = dir.path().join("broken.tmp.mp3");
            let final_mp3 = dir.path().join("broken.mp3");

            std::fs::write(&corrupt_m4a, b"not a valid mp4 or audio stream").unwrap();

            let args = build_ffmpeg_audio_args(
                &corrupt_m4a,
                None,
                &tmp_mp3,
                AudioOutputFormat::Mp3,
                AudioBitrate::K320,
                AudioQuality::Audio192K,
                false,
                None,
            );
            let job = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: corrupt_m4a.clone(),
                tmp_output_path: tmp_mp3.clone(),
                final_output_path: final_mp3.clone(),
                args,
                duration_us: 1_000_000,
            };

            let (_tx, mut rx) = watch::channel(false);
            let err = run_ffmpeg_audio_job(&job, |_| {}, &mut rx)
                .await
                .expect_err("corrupt input should fail transcode");

            assert!(!err.detail.is_empty());
            assert!(
                corrupt_m4a.is_file(),
                "original .m4a MUST be retained on failure"
            );
            assert!(!tmp_mp3.exists(), "temp file MUST be deleted on failure");
            assert!(!final_mp3.exists());
        }

        #[tokio::test]
        async fn real_ffmpeg_interruption_retains_m4a_and_cleans_tmp() {
            let dir = TempDirGuard::new("interrupt");
            let wav = dir.path().join("src.wav");
            let input_m4a = dir.path().join("track.m4a");
            let tmp_mp3 = dir.path().join("track.tmp.mp3");
            let final_mp3 = dir.path().join("track.mp3");

            write_test_wav(&wav, 44100, 16, 1);
            make_m4a_with_afconvert(&wav, &input_m4a, "aac");

            let args = build_ffmpeg_audio_args(
                &input_m4a,
                None,
                &tmp_mp3,
                AudioOutputFormat::Mp3,
                AudioBitrate::K320,
                AudioQuality::Audio192K,
                false,
                None,
            );
            let job = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: input_m4a.clone(),
                tmp_output_path: tmp_mp3.clone(),
                final_output_path: final_mp3.clone(),
                args,
                duration_us: 1_000_000,
            };

            let (_tx, mut rx) = watch::channel(true);
            let outcome = run_ffmpeg_audio_job(&job, |_| {}, &mut rx)
                .await
                .expect("interrupted job should return Ok(Interrupted)");
            assert_eq!(outcome, FfmpegJobOutcome::Interrupted);
            assert!(
                input_m4a.is_file(),
                "original .m4a MUST be retained on interruption"
            );
            assert!(
                !tmp_mp3.exists(),
                "temp file MUST be deleted on interruption"
            );
            assert!(!final_mp3.exists());
        }

        #[tokio::test]
        async fn real_ffmpeg_raw_flac_source_to_flac_copy_and_mp3_320k_with_cover_and_tags() {
            let dir = TempDirGuard::new("raw-flac");
            let wav = dir.path().join("src.wav");
            let src_m4a = dir.path().join("src_hires.m4a");
            let raw_flac = dir.path().join("lossless.flac");
            let cover_png = dir.path().join("cover.png");
            write_test_wav(&wav, 44100, 16, 1);
            make_m4a_with_afconvert(&wav, &src_m4a, "flac");
            write_test_png(&cover_png);

            // Create a genuine raw .flac file (magic bytes "fLaC") using sidecar ffmpeg
            let status = StdCommand::new(sidecar_ffmpeg_path())
                .args(["-y", "-loglevel", "error", "-i"])
                .arg(&src_m4a)
                .args(["-c:a", "copy", "-f", "flac"])
                .arg(&raw_flac)
                .status()
                .expect("create raw flac");
            assert!(status.success(), "sidecar ffmpeg failed to emit raw flac");
            let raw_len = std::fs::metadata(&raw_flac).unwrap().len();
            assert!(utils::is_flac_complete(&raw_flac, raw_len).unwrap());
            assert!(!utils::is_mp4_complete(&raw_flac).unwrap());

            let tags = sample_tags();

            // 1. Raw .flac + Original format with cover + tags -> -c:a copy -f flac (in-place replace)
            let tmp_flac = dir.path().join("lossless.tmp.flac");
            let args_orig = build_ffmpeg_audio_args(
                &raw_flac,
                Some(&cover_png),
                &tmp_flac,
                AudioOutputFormat::Original,
                AudioBitrate::K320,
                AudioQuality::Unknown,
                true,
                Some(&tags),
            );
            assert!(args_orig.iter().any(|a| a == "copy"));
            assert!(args_orig.iter().any(|a| a == "flac"));
            assert!(!args_orig.iter().any(|a| a == "mp4"));

            let job_orig = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: raw_flac.clone(),
                tmp_output_path: tmp_flac.clone(),
                final_output_path: raw_flac.clone(),
                args: args_orig,
                duration_us: 1_000_000,
            };
            let (_tx1, mut rx1) = watch::channel(false);
            let outcome = run_ffmpeg_audio_job(&job_orig, |_| {}, &mut rx1)
                .await
                .expect("raw .flac Original remux with cover+tags should succeed");
            assert_eq!(outcome, FfmpegJobOutcome::Completed);
            assert!(raw_flac.is_file(), "in-place .flac must remain on disk");
            assert!(!tmp_flac.exists());
            let new_flac_len = std::fs::metadata(&raw_flac).unwrap().len();
            assert!(utils::is_flac_complete(&raw_flac, new_flac_len).unwrap());

            // 2. Raw .flac -> MP3 320k with cover + tags (deletes intermediate .flac)
            let tmp_mp3 = dir.path().join("lossless.tmp.mp3");
            let final_mp3 = dir.path().join("lossless.mp3");
            let args_mp3 = build_ffmpeg_audio_args(
                &raw_flac,
                Some(&cover_png),
                &tmp_mp3,
                AudioOutputFormat::Mp3,
                AudioBitrate::K320,
                AudioQuality::Unknown,
                true,
                Some(&tags),
            );
            let job_mp3 = FfmpegAudioJob {
                ffmpeg_program: sidecar_ffmpeg_path(),
                input_path: raw_flac.clone(),
                tmp_output_path: tmp_mp3.clone(),
                final_output_path: final_mp3.clone(),
                args: args_mp3,
                duration_us: 1_000_000,
            };
            let (_tx2, mut rx2) = watch::channel(false);
            let outcome = run_ffmpeg_audio_job(&job_mp3, |_| {}, &mut rx2)
                .await
                .expect("raw .flac -> MP3 320k with cover+tags should succeed");
            assert_eq!(outcome, FfmpegJobOutcome::Completed);
            assert!(final_mp3.is_file());
            assert!(!tmp_mp3.exists());
            assert!(
                !raw_flac.exists(),
                "intermediate raw .flac should be deleted after successful MP3 transcode"
            );
            let mp3_bytes = std::fs::read(&final_mp3).unwrap();
            assert_eq!(&mp3_bytes[0..5], b"ID3\x03\x00");
        }
    }
}
