import {
  AudioSongInfo,
  AudioSongQuality,
  AudioZoneQuality,
  Config,
  LyricTask,
  TaskFailReason,
  TaskNotice,
} from './bindings.ts'
import { getAudioOutputShortLabel, isAudioOnlyMode } from './downloadMode.ts'

export const AUDIO_ZONE_QUALITY_ORDER: AudioZoneQuality[] = ['128K', '192K', '320K', 'Lossless']

export const DEFAULT_LYRIC_TASK: LyricTask = {
  selected: false,
  url: null,
  no_lyric: false,
  skipped: false,
  completed: true,
}

export type AudioSongUnavailableStatus = '已下架' | '仅试听' | '无法播放'

export function isAudioZoneTask(progress: { episode_type?: string }): boolean {
  return progress.episode_type === 'Audio'
}

export function getAudioZoneQualityLabel(quality: AudioZoneQuality | null | undefined): string {
  if (quality === 'Lossless') {
    return '无损'
  }
  if (quality === undefined || quality === null || quality === 'Unknown') {
    return '未知'
  }
  return quality
}

export function getHighestAudioZoneQuality(qualities: AudioSongQuality[] | null | undefined): AudioZoneQuality | null {
  if (qualities === undefined || qualities === null || qualities.length === 0) {
    return null
  }

  let highest: AudioZoneQuality | null = null
  for (const item of qualities) {
    if (item.quality === 'Unknown') {
      continue
    }
    if (
      highest === null ||
      AUDIO_ZONE_QUALITY_ORDER.indexOf(item.quality) > AUDIO_ZONE_QUALITY_ORDER.indexOf(highest)
    ) {
      highest = item.quality
    }
  }
  return highest
}

export function getAudioSongUnavailableStatus(song: AudioSongInfo): AudioSongUnavailableStatus | null {
  if (song.is_off || song.is_del) {
    return '已下架'
  }
  if (song.is_preview_only) {
    return '仅试听'
  }
  if (!song.is_cacheable || song.limit !== 0) {
    return '无法播放'
  }
  return null
}

export function isAudioSongDownloadable(song: AudioSongInfo): boolean {
  return getAudioSongUnavailableStatus(song) === null
}

export function formatAudioDuration(durationSec: number): string {
  const total = Number.isFinite(durationSec) ? Math.max(0, Math.floor(durationSec)) : 0
  const minutes = Math.floor(total / 60)
  const seconds = total % 60
  return `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
}

export function getAudioSongSingerName(song: AudioSongInfo | null | undefined): string {
  const author = song?.author?.trim() ?? ''
  if (author !== '') {
    return author
  }
  const uploader = song?.uname?.trim() ?? ''
  if (uploader !== '') {
    return uploader
  }
  return '未知'
}

export function getAudioZoneLosslessHint(
  qualities: AudioSongQuality[] | null | undefined,
  vip: boolean,
): boolean | 'possible' | 'unknown' {
  const highest = getHighestAudioZoneQuality(qualities)
  if (highest === null) {
    return 'unknown'
  }
  if (highest === 'Lossless') {
    return vip ? true : 'possible'
  }
  const hasLossless = qualities?.some((item) => item.quality === 'Lossless') === true
  return hasLossless ? 'possible' : false
}

export function getAudioZoneOutputSummary(
  config: Config | undefined,
  hasLyric: boolean,
  lossless: boolean | 'possible' | 'unknown' = 'unknown',
): string {
  const output = getAudioOutputShortLabel(config?.audio_output_format, config?.audio_mp3_bitrate, {
    audioZone: true,
    lossless,
  })
  if (config?.download_lyric !== false && hasLyric) {
    return `${output} + 歌词`
  }
  return output
}

export function getAudioZoneDownloadTitle(
  config: Config | undefined,
  options?: { hasLyric?: boolean; includeOutputSummary?: boolean; lossless?: boolean | 'possible' | 'unknown' },
): string {
  const includeOutputSummary = options?.includeOutputSummary !== false
  const summary = includeOutputSummary
    ? getAudioZoneOutputSummary(config, options?.hasLyric === true, options?.lossless ?? 'unknown')
    : ''
  if (!isAudioOnlyMode(config)) {
    return summary === '' ? '音频区歌曲只下载音频' : `音频区歌曲只下载音频 · ${summary}`
  }
  return summary === '' ? '下载音频' : summary
}

export function getAudioZoneFailProgressText(reason: TaskFailReason): string | null {
  if (reason.type === 'AudioOfflined') {
    return '下载失败 · 已下架'
  }
  if (reason.type === 'AudioUnplayable') {
    return '下载失败 · 仅试听 / 无法播放'
  }
  return null
}

export function getAudioZoneFailDetailText(reason: TaskFailReason, songId: number | null | undefined): string | null {
  if (reason.type === 'AudioOfflined') {
    const id = reason.song_id > 0 ? reason.song_id : songId
    if (id !== null && id !== undefined && id > 0) {
      return `这首歌已下架或不存在（au${id}）。`
    }
    return '这首歌已下架或不存在。'
  }
  if (reason.type === 'AudioUnplayable') {
    return '这首歌只提供试听或暂时不能播放，无法下载完整音频。'
  }
  return null
}

export function getVipQualityFallbackLabel(notice: TaskNotice): string | null {
  if (notice.type !== 'VipQualityFallback') {
    return null
  }
  return `已改用 ${getAudioZoneQualityLabel(notice.actual)}`
}

export function getVipQualityFallbackTooltip(notice: TaskNotice): string | null {
  if (notice.type !== 'VipQualityFallback') {
    return null
  }
  return `无损音质需要大会员，已按可用的最高音质 ${getAudioZoneQualityLabel(notice.actual)} 下载。`
}

export function normalizeLyricTask(task: LyricTask | null | undefined): LyricTask {
  return {
    ...DEFAULT_LYRIC_TASK,
    ...(task ?? {}),
    selected: task?.selected ?? false,
    url: task?.url ?? null,
    no_lyric: task?.no_lyric ?? false,
    skipped: task?.skipped ?? false,
    completed: task?.completed ?? true,
  }
}

export function favMediaKey(media: { type: number; id: number }): string {
  return `${media.type}:${media.id}`
}

export function isVipUser(vipStatus: number | undefined): boolean {
  return vipStatus === 1
}
