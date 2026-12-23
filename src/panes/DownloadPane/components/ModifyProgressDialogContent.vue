<script setup lang="ts">
import { computed, DeepReadonly, onMounted, ref, watch } from 'vue'
import {
  AudioBitrate,
  AudioOutputFormat,
  AudioQuality,
  AudioSongQuality,
  AudioZoneQuality,
  AvailableMediaFormats,
  CodecType,
  commands,
  DownloadMode,
  GetAvailableMediaFormatsParams,
  VideoQuality,
} from '../../../bindings'
import { ProgressData } from '../DownloadPane.vue'
import { NAlert, NButton, NCheckbox, NRadioButton, NRadioGroup, NSelect, NTooltip, SelectOption } from 'naive-ui'
import { getAudioQualityName, getCodecTypeName, getVideoQualityName } from '../../../utils'
import AudioOutputControls from '../../../components/AudioOutputControls.vue'
import { inferTaskDownloadMode, normalizeAudioProcessTask } from '../../../downloadMode.ts'
import { getAudioZoneQualityLabel, isVipUser, normalizeLyricTask } from '../../../audioZone.ts'
import { useStore } from '../../../store.ts'

type VideoFormatOption = SelectOption & {
  videoQuality: VideoQuality
  codecType: CodecType
}
type AudioFormatOption = SelectOption & { value: AudioQuality }
type AudioZoneFormatOption = SelectOption & { value: AudioZoneQuality }

const props = defineProps<{
  p: DeepReadonly<ProgressData>
  destroyDialog: () => void
}>()

const store = useStore()
const progressData = ref<ProgressData>(JSON.parse(JSON.stringify(props.p)))
progressData.value.audio_process_task = normalizeAudioProcessTask(progressData.value.audio_process_task)
progressData.value.lyric_task = normalizeLyricTask(progressData.value.lyric_task)
progressData.value.notices = progressData.value.notices ?? []
progressData.value.fail_reason = progressData.value.fail_reason ?? null
lockDolbyOutputFormat()

const availableMediaFormats = ref<AvailableMediaFormats>()
const downloadMode = ref<DownloadMode>(inferTaskDownloadMode(progressData.value))
const originalHadVideo = props.p.video_task?.selected !== false
const isAudioZone = computed(() => progressData.value.episode_type === 'Audio')
const audioZoneQualities = ref<AudioSongQuality[]>([])
const selectedAudioZoneQuality = ref<AudioZoneQuality>(progressData.value.audio_zone_quality ?? 'Unknown')
const downloadLyric = ref<boolean>(progressData.value.lyric_task.selected)
const isVip = computed(() => isVipUser(store.userInfo?.vipStatus))

const isAudioOnly = computed(() => downloadMode.value === 'AudioOnly' || isAudioZone.value)
const showAudioSettings = computed(() => downloadMode.value !== 'VideoOnly' || isAudioZone.value)
const switchedToAudioOnly = computed(() => originalHadVideo && isAudioOnly.value && !isAudioZone.value)
const dolbyLocked = computed(() => !isAudioZone.value && progressData.value.audio_task.audio_quality === 'Dolby')
const showHiResMp3Hint = computed(() => {
  if (progressData.value.audio_process_task.output_format !== 'Mp3') {
    return false
  }
  if (isAudioZone.value) {
    return selectedAudioZoneQuality.value === 'Lossless'
  }
  return progressData.value.audio_task.audio_quality === 'HiRes'
})
const audioZoneOriginalKind = computed<'m4a' | 'flac' | 'generic'>(() => {
  if (selectedAudioZoneQuality.value === 'Lossless') {
    return 'flac'
  }
  if (selectedAudioZoneQuality.value === 'Unknown') {
    return 'generic'
  }
  return 'm4a'
})

const videoFormatOptions = computed<VideoFormatOption[]>(() => {
  const priorityOption: VideoFormatOption = {
    label: '根据优先级自动选择',
    value: toVideoFormatSelectValue('Unknown', 'Unknown'),
    videoQuality: 'Unknown',
    codecType: 'Unknown',
  }

  if (availableMediaFormats.value === undefined) {
    return [priorityOption]
  }

  const videoQualitiesAndCodecTypes = availableMediaFormats.value.video_qualities_and_codec_types

  const options: VideoFormatOption[] = videoQualitiesAndCodecTypes.map((videoQualityAndCodecType) => {
    const videoQuality = videoQualityAndCodecType.video_quality
    const codecType = videoQualityAndCodecType.codec_type
    return {
      label: `${getVideoQualityName(videoQuality)} - ${getCodecTypeName(codecType)}`,
      value: toVideoFormatSelectValue(videoQuality, codecType),
      videoQuality: videoQuality,
      codecType: codecType,
    }
  })

  return [priorityOption, ...options]
})

const audioFormatOptions = computed<AudioFormatOption[]>(() => {
  const priorityOption: AudioFormatOption = {
    label: '根据优先级自动选择',
    value: 'Unknown',
  }

  if (availableMediaFormats.value === undefined) {
    return [priorityOption]
  }

  const options: AudioFormatOption[] = availableMediaFormats.value.audio_qualities.map((quality) => {
    return { label: getAudioQualityName(quality), value: quality }
  })

  return [priorityOption, ...options]
})

const audioZoneFormatOptions = computed<AudioZoneFormatOption[]>(() => {
  const highestOption: AudioZoneFormatOption = {
    label: '最高可用音质',
    value: 'Unknown',
  }
  const source =
    audioZoneQualities.value.length > 0
      ? audioZoneQualities.value.map((item) => item.quality)
      : (['128K', '192K', '320K', 'Lossless'] as AudioZoneQuality[])

  const uniqueQualities = Array.from(new Set(source.filter((quality) => quality !== 'Unknown')))
  const options: AudioZoneFormatOption[] = uniqueQualities.map((quality) => {
    const losslessLocked = quality === 'Lossless' && !isVip.value
    return {
      label: losslessLocked ? '无损（需大会员）' : getAudioZoneQualityLabel(quality),
      value: quality,
    }
  })
  return [highestOption, ...options]
})

watch(downloadMode, (mode) => {
  if (mode === 'VideoAndAudio') {
    progressData.value.video_task.selected = true
    progressData.value.audio_task.selected = true
  } else if (mode === 'VideoOnly') {
    progressData.value.video_task.selected = true
    progressData.value.audio_task.selected = false
  } else {
    progressData.value.video_task.selected = false
    progressData.value.audio_task.selected = true
    progressData.value.video_process_task.merge_selected = false
    progressData.value.video_process_task.embed_chapter_selected = false
    progressData.value.video_process_task.embed_skip_selected = false
  }
})

watch(
  () => progressData.value.audio_task.audio_quality,
  () => {
    lockDolbyOutputFormat()
  },
  { immediate: true },
)

onMounted(async () => {
  const { episode_type, bvid, cid, ep_id, song_id } = progressData.value

  if (episode_type === 'Audio') {
    downloadMode.value = 'AudioOnly'
    if (song_id !== null) {
      const songResult = await commands.getAudioSongInfo(song_id)
      if (songResult.status === 'ok' && songResult.data.status === 'Available') {
        audioZoneQualities.value = songResult.data.song.qualities
      } else if (songResult.status === 'error') {
        console.error(songResult.error)
      }
    }
    return
  }

  let params: GetAvailableMediaFormatsParams | undefined
  if (episode_type === 'Normal') {
    if (bvid === null) {
      return
    }
    params = { Normal: { bvid, cid } }
  } else if (episode_type === 'Bangumi') {
    params = { Bangumi: { cid } }
  } else if (episode_type === 'Cheese') {
    if (ep_id === null) {
      return
    }
    params = { Cheese: { ep_id } }
  }

  if (params === undefined) {
    return
  }

  const result = await commands.getAvailableMediaFormats(params)
  if (result.status === 'error') {
    console.error(result.error)
    return
  }

  availableMediaFormats.value = result.data
  lockDolbyOutputFormat()
})

function lockDolbyOutputFormat() {
  if (progressData.value.audio_task.audio_quality === 'Dolby') {
    progressData.value.audio_process_task.output_format = 'Original'
  }
}

async function restartDownloadTask() {
  lockDolbyOutputFormat()
  await commands.restartDownloadTask({
    task_id: progressData.value.task_id,

    video_task_selected: isAudioZone.value ? false : progressData.value.video_task.selected,
    audio_task_selected: isAudioZone.value ? true : progressData.value.audio_task.selected,
    merge_selected: isAudioZone.value ? false : progressData.value.video_process_task.merge_selected,
    embed_chapter_selected: isAudioZone.value ? false : progressData.value.video_process_task.embed_chapter_selected,
    embed_skip_selected: isAudioZone.value ? false : progressData.value.video_process_task.embed_skip_selected,
    subtitle_task_selected: isAudioZone.value ? false : progressData.value.subtitle_task.selected,
    xml_danmaku_selected: isAudioZone.value ? false : progressData.value.danmaku_task.xml_selected,
    ass_danmaku_selected: isAudioZone.value ? false : progressData.value.danmaku_task.ass_selected,
    json_danmaku_selected: isAudioZone.value ? false : progressData.value.danmaku_task.json_selected,
    cover_task_selected: progressData.value.cover_task.selected,
    nfo_task_selected: isAudioZone.value ? false : progressData.value.nfo_task.selected,
    json_task_selected: progressData.value.json_task.selected,

    video_quality: progressData.value.video_task.video_quality,
    codec_type: progressData.value.video_task.codec_type,
    audio_quality: progressData.value.audio_task.audio_quality,
    download_mode: isAudioZone.value ? 'AudioOnly' : downloadMode.value,
    audio_zone_quality: isAudioZone.value ? selectedAudioZoneQuality.value : null,
    audio_output_format: progressData.value.audio_process_task.output_format,
    audio_mp3_bitrate: progressData.value.audio_process_task.mp3_bitrate,
    audio_embed_metadata: progressData.value.audio_process_task.embed_metadata,
    audio_embed_cover: progressData.value.audio_process_task.embed_cover,
    download_lyric: isAudioZone.value ? downloadLyric.value : null,
  })

  props.destroyDialog()
}

function handleVideoFormatSelectUpdate(_value: string, option: VideoFormatOption) {
  progressData.value.video_task.video_quality = option.videoQuality
  progressData.value.video_task.codec_type = option.codecType
}

function toVideoFormatSelectValue(videoQuality: VideoQuality, codecType: CodecType) {
  return `${videoQuality} ${codecType}`
}

function switchToFlac() {
  if (!isAudioZone.value && progressData.value.audio_task.audio_quality === 'Dolby') {
    progressData.value.audio_process_task.output_format = 'Original'
    return
  }
  progressData.value.audio_process_task.output_format = 'Flac'
}

function handleDownloadModeUpdate(value: string | number) {
  if (value === 'VideoAndAudio' || value === 'VideoOnly' || value === 'AudioOnly') {
    downloadMode.value = value
  }
}

function handleOutputFormatUpdate(value: AudioOutputFormat) {
  if (!isAudioZone.value && progressData.value.audio_task.audio_quality === 'Dolby') {
    progressData.value.audio_process_task.output_format = 'Original'
    return
  }
  progressData.value.audio_process_task.output_format = value
}

function handleMp3BitrateUpdate(value: AudioBitrate) {
  progressData.value.audio_process_task.mp3_bitrate = value
}
</script>

<template>
  <div class="flex flex-col gap-row-1">
    <template v-if="isAudioZone">
      <div class="flex gap-2 items-center">
        <span class="w-15 font-bold">音质</span>
        <n-select
          class="flex-1"
          :consistent-menu-width="false"
          size="small"
          menu-size="small"
          v-model:value="selectedAudioZoneQuality"
          :options="audioZoneFormatOptions" />
      </div>

      <div class="flex gap-2 items-start">
        <span class="w-15 font-bold">音频输出</span>
        <div class="flex flex-col gap-1">
          <AudioOutputControls
            compact
            :original-kind="audioZoneOriginalKind"
            :output-format="progressData.audio_process_task.output_format"
            :mp3-bitrate="progressData.audio_process_task.mp3_bitrate"
            @update:output-format="handleOutputFormatUpdate"
            @update:mp3-bitrate="handleMp3BitrateUpdate" />
          <div v-if="showHiResMp3Hint" class="flex items-center gap-2 text-amber-6 text-12px">
            <span>无损音源推荐 FLAC</span>
            <n-button text type="primary" size="tiny" @click="switchToFlac">改用 FLAC</n-button>
          </div>
        </div>
      </div>

      <div class="flex gap-2 items-center">
        <span class="w-15 font-bold">音频处理</span>
        <n-checkbox class="w-22" v-model:checked="progressData.audio_process_task.embed_metadata">写入标签</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="progressData.audio_process_task.embed_cover">嵌入封面</n-checkbox>
      </div>

      <div class="flex gap-2 items-center">
        <span class="w-15 font-bold">歌词</span>
        <n-checkbox v-model:checked="downloadLyric">保存歌词（.lrc）</n-checkbox>
      </div>
    </template>

    <template v-else>
      <div class="flex gap-2 items-center">
        <span class="w-15 font-bold">下载模式</span>
        <n-radio-group :value="downloadMode" size="small" @update:value="handleDownloadModeUpdate">
          <n-radio-button value="VideoAndAudio">视频+音频</n-radio-button>
          <n-radio-button value="VideoOnly">仅视频</n-radio-button>
          <n-radio-button value="AudioOnly">仅音频</n-radio-button>
        </n-radio-group>
      </div>

      <div v-if="showAudioSettings" class="flex gap-2 items-start">
        <span class="w-15 font-bold">音频输出</span>
        <div class="flex flex-col gap-1">
          <AudioOutputControls
            compact
            :dolby-locked="dolbyLocked"
            :output-format="progressData.audio_process_task.output_format"
            :mp3-bitrate="progressData.audio_process_task.mp3_bitrate"
            @update:output-format="handleOutputFormatUpdate"
            @update:mp3-bitrate="handleMp3BitrateUpdate" />
          <div v-if="dolbyLocked" class="text-gray text-12px">杜比全景声会保持原始格式，避免丢失环绕声</div>
          <div v-else class="text-gray text-12px">ⓘ 杜比全景声音源会保持原始格式</div>
          <div v-if="showHiResMp3Hint" class="flex items-center gap-2 text-amber-6 text-12px">
            <span>Hi-Res 音源推荐 FLAC</span>
            <n-button text type="primary" size="tiny" @click="switchToFlac">改用 FLAC</n-button>
          </div>
        </div>
      </div>

      <div v-if="showAudioSettings" class="flex gap-2 items-center">
        <span class="w-15 font-bold">音频处理</span>
        <n-tooltip placement="top" trigger="hover">
          <div>
            标题＝分P标题或视频标题；艺术家＝UP 主；专辑＝收藏夹名 > 合集/番剧/课程名 > 视频标题；音轨号＝分P序号或集数
          </div>
          <template #trigger>
            <n-checkbox class="w-22" v-model:checked="progressData.audio_process_task.embed_metadata">
              写入标签
            </n-checkbox>
          </template>
        </n-tooltip>
        <n-checkbox class="w-22" v-model:checked="progressData.audio_process_task.embed_cover">嵌入封面</n-checkbox>
      </div>

      <div class="flex gap-2">
        <span class="w-15 font-bold">视频处理</span>
        <n-tooltip placement="top" trigger="hover">
          <div>{{ isAudioOnly ? '仅音频模式不合并' : '自动合并音频和视频' }}</div>
          <template #trigger>
            <n-checkbox
              class="w-22"
              v-model:checked="progressData.video_process_task.merge_selected"
              :disabled="isAudioOnly">
              自动合并
            </n-checkbox>
          </template>
        </n-tooltip>
        <n-tooltip placement="top" trigger="hover">
          <div v-if="isAudioOnly">仅音频模式不合并</div>
          <template v-else>
            <div>如果视频有章节分段，则将章节信息嵌入mp4文件的元数据中</div>
            <div>使视频在各类播放器中支持章节导航(例如进度条分段)</div>
          </template>
          <template #trigger>
            <n-checkbox
              class="w-22"
              v-model:checked="progressData.video_process_task.embed_chapter_selected"
              :disabled="isAudioOnly">
              标记章节
            </n-checkbox>
          </template>
        </n-tooltip>
        <n-tooltip placement="top" trigger="hover">
          <div v-if="isAudioOnly">仅音频模式不合并</div>
          <template v-else>
            <div>将视频的广告部分以章节的形式嵌入mp4文件的元数据中</div>
            <div>可以实现自动跳过广告(如果播放器支持的话)</div>
          </template>
          <template #trigger>
            <n-checkbox
              class="w-22"
              v-model:checked="progressData.video_process_task.embed_skip_selected"
              :disabled="isAudioOnly">
              标记广告
            </n-checkbox>
          </template>
        </n-tooltip>
      </div>

      <div class="flex gap-2">
        <span class="w-15 font-bold">下载弹幕</span>
        <n-checkbox class="w-22" v-model:checked="progressData.danmaku_task.xml_selected">xml弹幕</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="progressData.danmaku_task.ass_selected">ass弹幕</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="progressData.danmaku_task.json_selected">json弹幕</n-checkbox>
      </div>

      <div class="flex gap-2">
        <span class="w-15 font-bold">其他内容</span>
        <n-checkbox class="w-22" v-model:checked="progressData.subtitle_task.selected">下载字幕</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="progressData.cover_task.selected">下载封面</n-checkbox>
      </div>

      <div class="flex gap-2">
        <span class="w-15 font-bold">元数据</span>
        <n-tooltip placement="top" trigger="hover">
          <div>还会顺便下载poster和fanart(如果有的话)</div>
          <template #trigger>
            <n-checkbox class="w-22" v-model:checked="progressData.nfo_task.selected">nfo刮削</n-checkbox>
          </template>
        </n-tooltip>
        <n-checkbox class="w-22" v-model:checked="progressData.json_task.selected">json刮削</n-checkbox>
      </div>

      <div class="flex gap-2 justify-between">
        <div class="flex flex-col w-full">
          <span class="font-bold">画质</span>
          <n-select
            :consistent-menu-width="false"
            size="small"
            menu-size="small"
            :disabled="isAudioOnly"
            :placeholder="isAudioOnly ? '仅音频模式不下载视频' : undefined"
            :theme-overrides="{
              peers: {
                InternalSelectMenu: {
                  height: '180px',
                },
              },
            }"
            :value="
              isAudioOnly
                ? null
                : toVideoFormatSelectValue(progressData.video_task.video_quality, progressData.video_task.codec_type)
            "
            :options="videoFormatOptions"
            @update:value="handleVideoFormatSelectUpdate" />
        </div>

        <div class="flex flex-col w-full">
          <span class="font-bold">音质</span>
          <n-select
            :consistent-menu-width="false"
            size="small"
            menu-size="small"
            v-model:value="progressData.audio_task.audio_quality"
            :options="audioFormatOptions" />
        </div>
      </div>

      <n-alert v-if="switchedToAudioOnly" class="mt-2" type="warning">已下载的 mp4 会保留，不会被合并或覆盖。</n-alert>
    </template>

    <n-button class="mt-2" type="primary" @click="restartDownloadTask">修改完毕，按照这个配置重新开始下载吧</n-button>
  </div>
</template>
