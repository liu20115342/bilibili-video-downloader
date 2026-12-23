import {
  AudioBitrate,
  AudioOnlyExtraConfig,
  AudioOutputFormat,
  AudioProcessTask,
  AudioQuality,
  Config,
  DownloadMode,
  DownloadProgress,
} from './bindings.ts'

export const DEFAULT_AUDIO_ONLY_EXTRA: AudioOnlyExtraConfig = {
  download_xml_danmaku: false,
  download_ass_danmaku: false,
  download_json_danmaku: false,
  download_subtitle: false,
  download_cover: false,
  download_nfo: false,
  download_json: false,
}

export const DEFAULT_AUDIO_PROCESS_TASK: AudioProcessTask = {
  selected: false,
  output_format: 'Mp3',
  mp3_bitrate: 'K320',
  embed_metadata: true,
  embed_cover: true,
  actual_output_format: null,
  output_filename: null,
  skipped: false,
  completed: false,
}

export function inferDownloadMode(
  downloadMode: DownloadMode | null | undefined,
  downloadVideo: boolean | undefined,
  downloadAudio: boolean | undefined,
): DownloadMode {
  if (downloadMode === 'VideoAndAudio' || downloadMode === 'VideoOnly' || downloadMode === 'AudioOnly') {
    return downloadMode
  }
  if (downloadVideo === false && downloadAudio === true) {
    return 'AudioOnly'
  }
  if (downloadVideo === true && downloadAudio === false) {
    return 'VideoOnly'
  }
  return 'VideoAndAudio'
}

export function syncLegacyDownloadFlags(config: Config) {
  const mode = inferDownloadMode(config.download_mode, config.download_video, config.download_audio)
  config.download_mode = mode
  if (mode === 'VideoAndAudio') {
    config.download_video = true
    config.download_audio = true
  } else if (mode === 'VideoOnly') {
    config.download_video = true
    config.download_audio = false
  } else {
    config.download_video = false
    config.download_audio = true
  }
}

export function applyDownloadMode(config: Config, mode: DownloadMode) {
  config.download_mode = mode
  syncLegacyDownloadFlags(config)
}

export function normalizeConfig(config: Config): Config {
  const normalized: Config = {
    ...config,
    download_mode: inferDownloadMode(config.download_mode, config.download_video, config.download_audio),
    audio_output_format: config.audio_output_format ?? 'Mp3',
    audio_mp3_bitrate: config.audio_mp3_bitrate ?? 'K320',
    audio_embed_metadata: config.audio_embed_metadata ?? true,
    audio_embed_cover: config.audio_embed_cover ?? true,
    download_lyric: config.download_lyric ?? true,
    audio_only_extra: {
      ...DEFAULT_AUDIO_ONLY_EXTRA,
      ...(config.audio_only_extra ?? {}),
    },
  }
  syncLegacyDownloadFlags(normalized)
  return normalized
}

export function isAudioOnlyMode(config: Config | undefined): boolean {
  if (config === undefined) {
    return false
  }
  return inferDownloadMode(config.download_mode, config.download_video, config.download_audio) === 'AudioOnly'
}

export function isAudioOnlyTask(progress: {
  episode_type?: string
  video_task?: { selected?: boolean }
  audio_task?: { selected?: boolean }
}): boolean {
  if (progress.episode_type === 'Audio') {
    return true
  }
  return progress.video_task?.selected === false && progress.audio_task?.selected === true
}

type TaskOutputProgress = {
  filename: string
  episode_type?: string
  audio_zone_quality?: string | null
  video_task?: { selected?: boolean }
  audio_task?: { selected?: boolean; audio_quality?: AudioQuality }
  audio_process_task?: {
    actual_output_format?: AudioOutputFormat | null
    output_format?: AudioOutputFormat | null
    output_filename?: string | null
  }
}

export type AudioOutputLabelOptions = {
  audioZone?: boolean
  lossless?: boolean | 'possible' | 'unknown'
}

export function inferTaskDownloadMode(progress: {
  video_task?: { selected?: boolean }
  audio_task?: { selected?: boolean }
}): DownloadMode {
  const videoSelected = progress.video_task?.selected !== false
  const audioSelected = progress.audio_task?.selected !== false
  if (!videoSelected && audioSelected) {
    return 'AudioOnly'
  }
  if (videoSelected && !audioSelected) {
    return 'VideoOnly'
  }
  return 'VideoAndAudio'
}

export function getMp3BitrateLabel(bitrate: AudioBitrate | null | undefined): string {
  if (bitrate === 'K128') {
    return '128k'
  }
  if (bitrate === 'K192') {
    return '192k'
  }
  return '320k'
}

export function getAudioOutputShortLabel(
  format: AudioOutputFormat | null | undefined,
  bitrate: AudioBitrate | null | undefined,
  options?: AudioOutputLabelOptions,
): string {
  if (format === 'Original') {
    if (options?.audioZone) {
      if (options.lossless === true) {
        return '原始 FLAC'
      }
      if (options.lossless === false) {
        return '原始 m4a'
      }
      return '原始格式'
    }
    return '原始 m4a'
  }
  if (format === 'Flac') {
    return 'FLAC'
  }
  return `MP3 ${getMp3BitrateLabel(bitrate)}`
}

export function getAudioOutputExtension(
  format: AudioOutputFormat | null | undefined,
  options?: AudioOutputLabelOptions,
): string {
  if (format === 'Flac') {
    return 'flac'
  }
  if (format === 'Original') {
    if (options?.audioZone && options.lossless === true) {
      return 'flac'
    }
    return 'm4a'
  }
  return 'mp3'
}

export function getOneClickDownloadTitle(config: Config | undefined): string {
  if (!isAudioOnlyMode(config)) {
    return '一键下载'
  }
  return `一键下载音频（${getAudioOutputShortLabel(config?.audio_output_format, config?.audio_mp3_bitrate)}）`
}

export function getBatchDownloadLabel(audioOnly: boolean, episodeLabel = false): string {
  if (!audioOnly) {
    return episodeLabel ? '下载勾选剧集' : '下载勾选视频'
  }
  return episodeLabel ? '下载勾选剧集（音频）' : '下载勾选音频'
}

export function getAudioQualityTagName(quality: AudioQuality | null | undefined): string {
  if (quality === 'HiRes') {
    return 'Hi-Res'
  }
  if (quality === 'Dolby') {
    return '杜比全景声'
  }
  if (quality === undefined || quality === null || quality === 'Unknown') {
    return '未知'
  }
  return quality
}

export function normalizeAudioProcessTask(task: AudioProcessTask | null | undefined): AudioProcessTask {
  return {
    ...DEFAULT_AUDIO_PROCESS_TASK,
    ...(task ?? {}),
    output_format: task?.output_format ?? DEFAULT_AUDIO_PROCESS_TASK.output_format,
    mp3_bitrate: task?.mp3_bitrate ?? DEFAULT_AUDIO_PROCESS_TASK.mp3_bitrate,
    embed_metadata: task?.embed_metadata ?? DEFAULT_AUDIO_PROCESS_TASK.embed_metadata,
    embed_cover: task?.embed_cover ?? DEFAULT_AUDIO_PROCESS_TASK.embed_cover,
    actual_output_format: task?.actual_output_format ?? null,
    output_filename: task?.output_filename ?? null,
    selected: task?.selected ?? false,
    skipped: task?.skipped ?? false,
    completed: task?.completed ?? false,
  }
}

export function normalizeDownloadProgress<T extends DownloadProgress>(progress: T): T {
  return {
    ...progress,
    audio_process_task: normalizeAudioProcessTask(progress.audio_process_task),
    fail_reason: progress.fail_reason ?? null,
    notices: progress.notices ?? [],
    fav_title: progress.fav_title ?? null,
    lyric_task: {
      selected: progress.lyric_task?.selected ?? false,
      url: progress.lyric_task?.url ?? null,
      no_lyric: progress.lyric_task?.no_lyric ?? false,
      skipped: progress.lyric_task?.skipped ?? false,
      completed: progress.lyric_task?.completed ?? true,
    },
    song_id: progress.song_id ?? null,
    audio_singer: progress.audio_singer ?? null,
    audio_zone_quality: progress.audio_zone_quality ?? null,
  }
}

export function retainedAudioFilename(retainedFilename: string | null | undefined): string {
  if (retainedFilename === null || retainedFilename === undefined || retainedFilename === '') {
    return '原始音频'
  }
  if (/\.[A-Za-z0-9]+$/.test(retainedFilename)) {
    return retainedFilename
  }
  return `${retainedFilename}.m4a`
}

export function resolveTaskOutputFilename(progress: TaskOutputProgress): string {
  const outputFilename = progress.audio_process_task?.output_filename
  if (outputFilename !== null && outputFilename !== undefined && outputFilename !== '') {
    return outputFilename
  }
  if (isAudioOnlyTask(progress)) {
    const format =
      progress.audio_process_task?.actual_output_format ?? progress.audio_process_task?.output_format ?? 'Original'
    const audioZone = progress.episode_type === 'Audio'
    const lossless = progress.audio_zone_quality === 'Lossless'
    const ext =
      progress.audio_task?.audio_quality === 'Dolby' ? 'm4a' : getAudioOutputExtension(format, { audioZone, lossless })
    return `${progress.filename}.${ext}`
  }
  return `${progress.filename}.mp4`
}
