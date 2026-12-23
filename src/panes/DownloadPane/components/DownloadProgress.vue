<script setup lang="tsx">
import { commands, TaskFailReason, TaskNotice } from '../../../bindings.ts'
import {
  PhWarningCircle,
  PhCloudArrowDown,
  PhPause,
  PhClock,
  PhGoogleChromeLogo,
  PhFolderOpen,
  PhFileVideo,
  PhFileAudio,
  PhMagnifyingGlass,
  PhWrench,
} from '@phosphor-icons/vue'
import { NIcon, NProgress, NTime, NTooltip, ProgressProps, useDialog, useMessage } from 'naive-ui'
import UpInfoBadge from '../../../components/UpInfoBadge.vue'
import { computed, DeepReadonly, inject } from 'vue'
import ColorfulTag from '../../../components/ColorfulTag.vue'
import { searchPaneRefKey } from '../../../injection_keys.ts'
import { ProgressData } from '../DownloadPane.vue'
import { ensureHttps, getAudioQualityName, getCodecTypeName, getVideoQualityName } from '../../../utils.tsx'
import IconButton from '../../../components/IconButton.vue'
import ModifyProgressDialogContent from './ModifyProgressDialogContent.vue'
import {
  getAudioOutputShortLabel,
  getAudioQualityTagName,
  isAudioOnlyTask,
  resolveTaskOutputFilename,
  retainedAudioFilename,
} from '../../../downloadMode.ts'
import {
  getAudioZoneFailDetailText,
  getAudioZoneFailProgressText,
  getAudioZoneQualityLabel,
  getVipQualityFallbackLabel,
  getVipQualityFallbackTooltip,
  isAudioZoneTask,
} from '../../../audioZone.ts'

const dialog = useDialog()
const message = useMessage()

const searchPaneRef = inject(searchPaneRefKey)

const props = defineProps<{
  p: DeepReadonly<ProgressData>
}>()

const selectedIds = defineModel<Set<string>>('selectedIds', { required: true })

const audioOnly = computed(() => isAudioOnlyTask(props.p))
const audioZone = computed(() => isAudioZoneTask(props.p))
const audioProcessTask = computed(() => props.p.audio_process_task)
const lyricTask = computed(() => props.p.lyric_task)
const notices = computed(() => props.p.notices ?? [])
const failReason = computed(() => props.p.fail_reason ?? null)

function handleProgressContextMenu() {
  const taskId = props.p.task_id
  if (selectedIds.value.has(taskId)) {
    return
  }
  selectedIds.value.clear()
  selectedIds.value.add(taskId)
}

async function handleProgressDoubleClick() {
  const state = props.p.state
  const taskId = props.p.task_id

  if (state === 'Downloading' || state === 'Pending') {
    await commands.pauseDownloadTasks([taskId])
  } else if (state === 'Failed' || state === 'Paused') {
    await commands.resumeDownloadTasks([taskId])
  }
}

const progressStatus = computed<ProgressProps['status']>(() => {
  const state = props.p.state

  if (state === 'Completed') {
    return 'success'
  } else if (state === 'Paused') {
    return 'warning'
  } else if (state === 'Failed') {
    return 'error'
  } else {
    return 'default'
  }
})

const colorClass = computed<string>(() => {
  const state = props.p.state

  if (state === 'Downloading') {
    return 'text-blue-500'
  } else if (state === 'Pending') {
    return 'text-gray-500'
  } else if (state === 'Paused') {
    return 'text-yellow-500'
  } else if (state === 'Failed') {
    return 'text-red-500'
  } else if (state === 'Completed') {
    return 'text-green-500'
  }

  return ''
})

const audioTagText = computed(() => {
  if (audioZone.value) {
    const sourceName = getAudioZoneQualityLabel(props.p.audio_zone_quality)
    const outputFormat = audioProcessTask.value?.actual_output_format ?? audioProcessTask.value?.output_format
    if (outputFormat === 'Mp3' || outputFormat === 'Flac') {
      return `音频(${sourceName} → ${getAudioOutputShortLabel(outputFormat, audioProcessTask.value?.mp3_bitrate)})`
    }
    if (outputFormat === 'Original') {
      const lossless =
        props.p.audio_zone_quality === 'Lossless'
          ? true
          : props.p.audio_zone_quality === null || props.p.audio_zone_quality === 'Unknown'
            ? 'unknown'
            : false
      return `音频(${sourceName} → ${getAudioOutputShortLabel(outputFormat, audioProcessTask.value?.mp3_bitrate, {
        audioZone: true,
        lossless,
      })})`
    }
    return `音频(${sourceName})`
  }

  const qualityName = getAudioQualityName(props.p.audio_task.audio_quality)
  if (!audioOnly.value) {
    return `音频(${qualityName})`
  }

  const keptOriginal =
    notices.value.some((notice) => notice.type === 'DolbyKeptOriginal') ||
    (props.p.audio_task.audio_quality === 'Dolby' &&
      (audioProcessTask.value?.actual_output_format ?? audioProcessTask.value?.output_format) === 'Original')

  if (keptOriginal) {
    return '音频(杜比全景声 · 保持原始)'
  }

  const outputFormat = audioProcessTask.value?.actual_output_format ?? audioProcessTask.value?.output_format
  const sourceName = getAudioQualityTagName(props.p.audio_task.audio_quality)
  if (outputFormat === 'Mp3' || outputFormat === 'Flac') {
    return `音频(${sourceName} → ${getAudioOutputShortLabel(outputFormat, audioProcessTask.value?.mp3_bitrate)})`
  }

  return `音频(${sourceName})`
})

const failProgressText = computed(() => {
  const reason = failReason.value
  if (reason === null) {
    return props.p.stateIndicator
  }
  if (reason.type === 'NoAudioTrack') {
    return '下载失败 · 无独立音轨'
  }
  if (reason.type === 'DrmProtected') {
    return '下载失败 · 受版权保护'
  }
  if (reason.type === 'TranscodeFailed') {
    const format = audioProcessTask.value?.output_format === 'Flac' ? 'FLAC' : 'MP3'
    return `下载失败 · 转码 ${format} 失败`
  }
  const audioZoneText = getAudioZoneFailProgressText(reason)
  if (audioZoneText !== null) {
    return audioZoneText
  }
  return '下载失败'
})

const failDetailText = computed(() => {
  const reason = failReason.value
  if (reason === null) {
    return ''
  }
  return getFailDetailText(reason)
})

function getFailDetailText(reason: TaskFailReason): string {
  if (reason.type === 'NoAudioTrack') {
    return '该视频只提供音视频混合流，暂时无法单独下载音频。可以点「修改下载内容」改为下载视频。'
  }
  if (reason.type === 'DrmProtected') {
    return '该课程受版权保护（DRM），下载的音频无法播放。'
  }
  if (reason.type === 'TranscodeFailed') {
    return `已保留原始音频 ${retainedAudioFilename(reason.retained_filename)}。原因：${reason.detail}`
  }
  if (reason.type === 'AudioOfflined' || reason.type === 'AudioUnplayable') {
    return getAudioZoneFailDetailText(reason, props.p.song_id) ?? ''
  }
  if (reason.detail.trim() === '') {
    return '未知错误，可以双击任务卡片或右键「继续」重试，多次失败请查看日志。'
  }
  return `${reason.detail}。可以双击任务卡片或右键「继续」重试，多次失败请查看日志。`
}

function getNoticeLabel(notice: TaskNotice): string {
  if (notice.type === 'QualityFallback') {
    return `已改用 ${getAudioQualityTagName(notice.actual)}`
  }
  const vipLabel = getVipQualityFallbackLabel(notice)
  if (vipLabel !== null) {
    return `ⓘ ${vipLabel}`
  }
  return 'ⓘ'
}

function getNoticeTooltip(notice: TaskNotice): string {
  if (notice.type === 'DolbyKeptOriginal') {
    return '杜比全景声转码会丢失环绕声，已保留原始格式（.m4a）。'
  }
  const vipTooltip = getVipQualityFallbackTooltip(notice)
  if (vipTooltip !== null) {
    return vipTooltip
  }
  if (notice.type === 'QualityFallback') {
    return `指定的音质不可用，已按优先级改用 ${getAudioQualityTagName(notice.actual)}。`
  }
  return ''
}

async function revealTaskOutput() {
  const result = await commands.revealTaskOutput(props.p.task_id)
  if (result.status === 'error') {
    message.error(`无法打开文件位置：${result.error.message}`)
    return
  }

  if (result.data.status === 'Revealed') {
    return
  }
  if (result.data.status === 'MissingOpenedDir') {
    message.warning(`找不到 ${result.data.expected_filename}，可能已被移动或删除，已为你打开所在目录。`)
    return
  }
  if (result.data.status === 'DirMissing') {
    message.error(`找不到下载目录 ${props.p.episode_dir}，可能已被移动或删除。`)
  }
}

async function showEpisodeDirInFileManager(episodeDir: string) {
  const result = await commands.showPathInFileManager(episodeDir)
  if (result.status === 'error') {
    console.error(result.error)
  }
}

const href = computed<string>(() => {
  if (props.p.episode_type === 'Normal') {
    let href = `https://www.bilibili.com/video/${props.p.bvid}/`
    if (props.p.part_order !== null) {
      href += `?p=${props.p.part_order}`
    }
    return href
  } else if (props.p.episode_type === 'Bangumi') {
    return `https://www.bilibili.com/bangumi/play/ep${props.p.ep_id}`
  } else if (props.p.episode_type === 'Cheese') {
    return `https://www.bilibili.com/cheese/play/ep${props.p.ep_id}`
  } else if (props.p.episode_type === 'Audio' && props.p.song_id !== null) {
    return `https://www.bilibili.com/audio/au${props.p.song_id}`
  }
  return 'https://www.bilibili.com/'
})

const revealTitle = computed(() => {
  if (audioOnly.value) {
    return `定位音频文件（${resolveTaskOutputFilename(props.p)}）`
  }
  return '定位视频文件'
})

function handleSearchClick() {
  if (props.p.episode_type === 'Normal' && props.p.bvid !== null) {
    searchPaneRef?.value?.search(props.p.bvid, 'Normal')
  } else if (props.p.episode_type === 'Bangumi' && props.p.ep_id !== null) {
    searchPaneRef?.value?.search(`ep${props.p.ep_id}`, 'Bangumi')
  } else if (props.p.episode_type === 'Cheese' && props.p.ep_id !== null) {
    searchPaneRef?.value?.search(`ep${props.p.ep_id}`, 'Cheese')
  } else if (props.p.episode_type === 'Audio' && props.p.song_id !== null) {
    searchPaneRef?.value?.search(`au${props.p.song_id}`, 'AudioSingle')
  }
}

function handleModifyClick() {
  const dialogReactive = dialog.create({
    title: '修改下载内容',
    showIcon: false,
    draggable: true,
    content: () => <ModifyProgressDialogContent p={props.p} destroyDialog={() => dialogReactive.destroy()} />,
  })
}
</script>

<template>
  <div
    class="selectable p-2 mb-2 rounded-lg flex flex-col border border-solid border-gray-2"
    :class="selectedIds.has(p.task_id) ? 'selected shadow-md' : 'hover:bg-gray-1'"
    @contextmenu="handleProgressContextMenu"
    @dblclick="handleProgressDoubleClick">
    <div class="flex">
      <div class="relative">
        <img
          class="w-224px h-140px rounded-lg object-cover lazyload"
          :data-src="`${ensureHttps(p.cover_task.url)}@672w_378h_1c.webp`"
          :key="p.cover_task.url"
          alt=""
          draggable="false" />
        <div class="absolute top-3 left-3 z-1 flex gap-2">
          <div v-if="audioOnly" class="bg-teal-5 text-white px-1 rounded" title="仅音频任务">🎵音频</div>
          <div v-if="p.is_drm" class="bg-red-5 text-white px-1 rounded" title="该资源受版权保护(DRM)">🔒DRM</div>
          <div v-if="p.is_preview" class="bg-[#ff6699] text-white px-1 rounded" title="该资源为试看部分">试看</div>
        </div>
      </div>

      <div class="ml-2 flex flex-col w-full overflow-hidden">
        <div class="text-lg font-bold line-clamp-2" :title="p.episode_title">{{ p.episode_title }}</div>

        <ColorfulTag
          color="violet"
          class="bg-violet-2 w-fit font-bold line-clamp-1"
          v-if="p.part_title !== null"
          :title="p.part_title">
          P{{ p.part_order }} {{ p.part_title }}
        </ColorfulTag>

        <div class="mt-auto flex gap-1 flex-wrap pt-2" title="任务内容">
          <ColorfulTag v-if="p.video_task.selected" color="blue">
            <span :class="{ 'text-gray': p.video_task.skipped }">
              <span>
                <span>视频(</span>
                <span>{{ getVideoQualityName(p.video_task.video_quality) }}</span>
                <span>&nbsp;-&nbsp;</span>
                <span>{{ getCodecTypeName(p.video_task.codec_type) }})</span>
              </span>
              <span v-if="p.video_task.skipped">(跳过)</span>
            </span>
          </ColorfulTag>

          <ColorfulTag v-if="p.audio_task.selected" color="blue">
            <span :class="{ 'text-gray': p.audio_task.skipped }">
              <span>{{ audioTagText }}</span>
              <span v-if="p.audio_task.skipped">(跳过)</span>
            </span>
          </ColorfulTag>

          <n-tooltip
            v-for="(notice, index) in notices"
            :key="`${notice.type}-${index}`"
            placement="top"
            trigger="hover">
            {{ getNoticeTooltip(notice) }}
            <template #trigger>
              <ColorfulTag color="gray" class="text-12px">{{ getNoticeLabel(notice) }}</ColorfulTag>
            </template>
          </n-tooltip>

          <template v-if="audioOnly">
            <ColorfulTag v-if="audioProcessTask?.embed_metadata" color="purple">
              <span :class="{ 'text-gray': audioProcessTask?.skipped }">
                <span>写入标签</span>
                <span v-if="audioProcessTask?.skipped">(跳过)</span>
              </span>
            </ColorfulTag>
            <ColorfulTag v-if="audioProcessTask?.embed_cover" color="purple">
              <span :class="{ 'text-gray': audioProcessTask?.skipped }">
                <span>嵌入封面</span>
                <span v-if="audioProcessTask?.skipped">(跳过)</span>
              </span>
            </ColorfulTag>
          </template>
          <template v-else>
            <ColorfulTag v-if="p.video_process_task.merge_selected" color="purple">
              <span :class="{ 'text-gray': p.video_process_task.skipped }">
                <span>自动合并</span>
                <span v-if="p.video_process_task.skipped">(跳过)</span>
              </span>
            </ColorfulTag>
            <ColorfulTag v-if="p.video_process_task.embed_chapter_selected" color="purple">
              <span :class="{ 'text-gray': p.video_process_task.skipped }">
                <span>标记章节</span>
                <span v-if="p.video_process_task.skipped">(跳过)</span>
              </span>
            </ColorfulTag>
            <ColorfulTag v-if="p.video_process_task.embed_skip_selected" color="purple">
              <span :class="{ 'text-gray': p.video_process_task.skipped }">
                <span>标记广告</span>
                <span v-if="p.video_process_task.skipped">(跳过)</span>
              </span>
            </ColorfulTag>
          </template>

          <ColorfulTag v-if="audioZone && lyricTask?.no_lyric" color="gray">无歌词</ColorfulTag>
          <ColorfulTag v-else-if="audioZone && lyricTask?.selected" color="amber">
            <span :class="{ 'text-gray': lyricTask?.skipped }">
              <span>歌词</span>
              <span v-if="lyricTask?.skipped">(跳过)</span>
            </span>
          </ColorfulTag>

          <ColorfulTag v-if="!audioZone && p.danmaku_task.xml_selected" color="green">
            <span :class="{ 'text-gray': p.danmaku_task.skipped }">
              <span>xml弹幕</span>
              <span v-if="p.danmaku_task.skipped">(跳过)</span>
            </span>
          </ColorfulTag>
          <ColorfulTag v-if="!audioZone && p.danmaku_task.ass_selected" color="green">
            <span :class="{ 'text-gray': p.danmaku_task.skipped }">
              <span>ass弹幕</span>
              <span v-if="p.danmaku_task.skipped">(跳过)</span>
            </span>
          </ColorfulTag>
          <ColorfulTag v-if="!audioZone && p.danmaku_task.json_selected" color="green">
            <span :class="{ 'text-gray': p.danmaku_task.skipped }">
              <span>json弹幕</span>
              <span v-if="p.danmaku_task.skipped">(跳过)</span>
            </span>
          </ColorfulTag>

          <ColorfulTag v-if="!audioZone && p.subtitle_task.selected" color="amber">字幕</ColorfulTag>
          <ColorfulTag v-if="!audioZone && p.cover_task.selected" color="amber">封面</ColorfulTag>

          <ColorfulTag v-if="!audioZone && p.nfo_task.selected" color="rose">
            <span :class="{ 'text-gray': p.nfo_task.skipped }">
              <span>nfo刮削</span>
              <span v-if="p.nfo_task.skipped">(跳过)</span>
            </span>
          </ColorfulTag>
          <ColorfulTag v-if="!audioZone && p.json_task.selected" color="rose">json刮削</ColorfulTag>
        </div>
      </div>
    </div>
    <div class="flex mt-2 gap-2">
      <UpInfoBadge
        class="w-40"
        v-if="p.up_name !== null && p.up_avatar !== null && p.up_uid !== null"
        :up-name="p.up_name"
        :up-avatar="p.up_avatar"
        :up-uid="p.up_uid" />

      <n-tooltip v-if="p.state !== 'Completed'" placement="top" trigger="hover" :disabled="failDetailText === ''">
        {{ failDetailText }}
        <template #trigger>
          <div :class="[colorClass, 'flex items-center w-100']" :title="failDetailText || undefined">
            <n-icon :size="22">
              <PhCloudArrowDown v-if="p.state === 'Downloading'" />
              <PhClock v-else-if="p.state === 'Pending'" />
              <PhPause v-else-if="p.state === 'Paused'" />
              <PhWarningCircle v-else-if="p.state === 'Failed'" />
            </n-icon>
            <span class="whitespace-nowrap mr-2">{{ p.state === 'Failed' ? failProgressText : p.stateIndicator }}</span>
            <n-progress
              v-if="p.taskIndicator !== '' && p.state !== 'Failed'"
              :status="progressStatus"
              :percentage="p.progressIndeterminate ? 100 : p.percentage"
              :processing="p.state === 'Downloading' || p.progressIndeterminate"
              :show-indicator="!p.progressIndeterminate">
              {{ p.taskIndicator }}
            </n-progress>
          </div>
        </template>
      </n-tooltip>
      <div v-else-if="p.completed_ts !== null" title="完成时间" class="flex items-center">
        <n-time class="font-bold" unix :time="p.completed_ts" />
      </div>

      <div class="ml-auto flex gap-2 items-center">
        <IconButton v-if="p.state === 'Completed'" :title="revealTitle" @click="revealTaskOutput">
          <PhFileAudio v-if="audioOnly" :size="24" />
          <PhFileVideo v-else :size="24" />
        </IconButton>
        <IconButton
          v-if="p.state === 'Completed'"
          title="打开下载目录"
          @click="showEpisodeDirInFileManager(p.episode_dir)">
          <PhFolderOpen :size="24" />
        </IconButton>
        <IconButton title="在下载器内搜索" @click="handleSearchClick">
          <PhMagnifyingGlass :size="24" />
        </IconButton>
        <IconButton title="在浏览器中打开" :href="href">
          <PhGoogleChromeLogo :size="24" />
        </IconButton>
        <IconButton title="修改下载内容" @click="handleModifyClick">
          <PhWrench :size="24" />
        </IconButton>
      </div>
    </div>
  </div>
</template>
