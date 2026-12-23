<script setup lang="ts">
import { onMounted, ref, useTemplateRef } from 'vue'
import { commands, DownloadProgress, DownloadTaskState, events } from '../../bindings.ts'
import { useStore } from '../../store.ts'
import UncompletedProgresses from './components/UncompletedProgresses.vue'
import CompletedProgresses from './components/CompletedProgresses.vue'
import DownloadDirInput from './components/DownloadDirInput.vue'
import { PhCheckCircle, PhCloudArrowDown } from '@phosphor-icons/vue'
import { NBadge, NPagination, NTabPane, NTabs } from 'naive-ui'
import { isAudioOnlyTask, normalizeDownloadProgress } from '../../downloadMode.ts'

export type ProgressData = DownloadProgress & {
  state: DownloadTaskState
  percentage: number
  stateIndicator: string
  taskIndicator: string
  audioProcessPercentage: number | null
  progressIndeterminate: boolean
}

function applyProgressIndicators(progressData: ProgressData) {
  const videoTask = progressData.video_task
  const audioTask = progressData.audio_task
  const videoProcessTask = progressData.video_process_task
  const audioProcessTask = progressData.audio_process_task
  const danmakuTask = progressData.danmaku_task
  const subtitleTask = progressData.subtitle_task
  const coverTask = progressData.cover_task
  const nfoTask = progressData.nfo_task
  const jsonTask = progressData.json_task
  const lyricTask = progressData.lyric_task
  const audioOnly = isAudioOnlyTask(progressData)

  const danmakuSelected = danmakuTask.xml_selected || danmakuTask.ass_selected || danmakuTask.json_selected
  progressData.progressIndeterminate = false

  if (videoTask.selected && !videoTask.completed && videoTask.content_length > 0) {
    const chunkCount = progressData.video_task.chunks.length
    const completedChunks = progressData.video_task.chunks.filter((chunk) => chunk.completed).length
    progressData.percentage = chunkCount === 0 ? 0 : (completedChunks / chunkCount) * 100
    progressData.taskIndicator = `视频分片 ${completedChunks}/${chunkCount}`
    return
  }

  if (audioTask.selected && !audioTask.completed && audioTask.content_length > 0) {
    const chunkCount = progressData.audio_task.chunks.length
    const completedChunks = progressData.audio_task.chunks.filter((chunk) => chunk.completed).length
    progressData.percentage = chunkCount === 0 ? 0 : (completedChunks / chunkCount) * 100
    progressData.taskIndicator = `音频分片 ${completedChunks}/${chunkCount}`
    return
  }

  if (audioOnly) {
    const outputFormat = audioProcessTask?.actual_output_format ?? audioProcessTask?.output_format ?? 'Mp3'
    const needsTranscode = outputFormat === 'Mp3' || outputFormat === 'Flac'
    const needsTagOrCover = Boolean(audioProcessTask?.embed_metadata || audioProcessTask?.embed_cover)
    const audioProcessDone =
      audioProcessTask === undefined ||
      !audioProcessTask.selected ||
      audioProcessTask.completed ||
      audioProcessTask.skipped

    if (!audioProcessDone && needsTranscode) {
      if (progressData.audioProcessPercentage !== null) {
        progressData.percentage = progressData.audioProcessPercentage
        progressData.taskIndicator = outputFormat === 'Flac' ? '转码 FLAC' : '转码 MP3'
      } else {
        progressData.percentage = 100
        progressData.progressIndeterminate = true
        progressData.taskIndicator = '转码中…'
      }
      return
    }

    if (!audioProcessDone && needsTagOrCover) {
      progressData.percentage = 100
      progressData.taskIndicator = '写入标签/封面'
      return
    }
  } else if (!videoProcessTask.completed) {
    const embedSelected = videoProcessTask.embed_chapter_selected || videoProcessTask.embed_skip_selected
    if (videoProcessTask.merge_selected && embedSelected) {
      progressData.percentage = 100
      progressData.taskIndicator = '自动合并+嵌入章节元数据'
      return
    } else if (videoProcessTask.merge_selected) {
      progressData.percentage = 100
      progressData.taskIndicator = '自动合并'
      return
    } else if (embedSelected) {
      progressData.percentage = 100
      progressData.taskIndicator = '嵌入章节元数据'
      return
    }
  }

  if (danmakuSelected && !danmakuTask.completed) {
    progressData.percentage = 100
    progressData.taskIndicator = '弹幕'
  } else if (subtitleTask.selected && !subtitleTask.completed) {
    progressData.percentage = 100
    progressData.taskIndicator = '字幕'
  } else if (coverTask.selected && !coverTask.completed) {
    progressData.percentage = 100
    progressData.taskIndicator = '封面'
  } else if (nfoTask.selected && !nfoTask.completed) {
    progressData.percentage = 100
    progressData.taskIndicator = 'nfo刮削'
  } else if (jsonTask.selected && !jsonTask.completed) {
    progressData.percentage = 100
    progressData.taskIndicator = 'json刮削'
  } else if (lyricTask?.selected && !lyricTask.completed && !lyricTask.skipped) {
    progressData.percentage = 100
    progressData.taskIndicator = '歌词'
  }
}

const store = useStore()

const currentTabName = ref<'uncompleted' | 'completed'>('uncompleted')

const uncompletedProgressesRef = useTemplateRef<InstanceType<typeof UncompletedProgresses>>('uncompletedProgressesRef')
const completedProgressesRef = useTemplateRef<InstanceType<typeof CompletedProgresses>>('completedProgressesRef')

onMounted(async () => {
  await events.downloadEvent.listen(({ payload: { event, data } }) => {
    if (event === 'Speed') {
      store.downloadSpeed = data.speed
    } else if (event === 'TaskCreate') {
      const { progress, state } = data
      const taskId = progress.task_id
      const progressData: ProgressData = {
        ...normalizeDownloadProgress(progress),
        state,
        percentage: 0,
        stateIndicator: '',
        taskIndicator: '',
        audioProcessPercentage: null,
        progressIndeterminate: false,
      }
      store.updateProgresses((progresses) => {
        progresses.set(taskId, progressData)
      })
    } else if (event === 'TaskStateUpdate') {
      const { task_id, state } = data

      store.updateProgresses((progresses) => {
        const progressData = progresses.get(task_id)
        if (progressData === undefined) {
          return
        }

        let stateIndicator = ''
        if (state === 'Pending') {
          stateIndicator = '排队中'
        } else if (state === 'Downloading') {
          stateIndicator = '下载中'
        } else if (state === 'Paused') {
          stateIndicator = '已暂停'
        } else if (state === 'Completed') {
          stateIndicator = '下载完成'
        } else if (state === 'Failed') {
          stateIndicator = '下载失败'
        }

        progressData.state = state
        progressData.stateIndicator = stateIndicator
      })
    } else if (event === 'TaskSleeping') {
      const { task_id, remaining_sec } = data
      store.updateProgresses((progresses) => {
        const progressData = progresses.get(task_id)
        if (progressData !== undefined) {
          progressData.taskIndicator = `将在${remaining_sec}秒后继续下载`
        }
      })
    } else if (event === 'TaskDelete') {
      const { task_id } = data
      store.updateProgresses((progresses) => {
        progresses.delete(task_id)
      })
    } else if (event === 'ProgressPreparing') {
      const { task_id } = data
      store.updateProgresses((progresses) => {
        const progressData = progresses.get(task_id)
        if (progressData !== undefined) {
          progressData.taskIndicator = isAudioOnlyTask(progressData) ? '准备中' : '正在准备下载'
        }
      })
    } else if (event === 'ProgressUpdate') {
      const progress = normalizeDownloadProgress(data.progress)
      store.updateProgresses((progresses) => {
        const progressData = progresses.get(progress.task_id)
        if (progressData === undefined) {
          return
        }

        Object.assign(progressData, progress)
        applyProgressIndicators(progressData)
      })
    } else if (event === 'AudioProcessProgress') {
      const { task_id, percentage } = data
      store.updateProgresses((progresses) => {
        const progressData = progresses.get(task_id)
        if (progressData === undefined) {
          return
        }
        progressData.audioProcessPercentage = percentage
        applyProgressIndicators(progressData)
      })
    }
  })

  const result = await commands.restoreDownloadTasks()
  if (result.status === 'error') {
    console.error(result.error)
  }
})
</script>

<template>
  <div class="h-full flex flex-col overflow-auto" v-if="store.config !== undefined">
    <div class="flex items-center m-2 mb-0">
      <DownloadDirInput />
      <span class="ml-2 whitespace-nowrap">下载速度：{{ store.downloadSpeed }}</span>
    </div>
    <n-tabs
      class="h-full overflow-auto"
      type="line"
      v-model:value="currentTabName"
      animated
      size="small"
      placement="bottom">
      <n-tab-pane class="h-full p-0! overflow-auto flex flex-col" name="uncompleted">
        <template #tab>
          <n-badge :value="store.uncompletedProgressesCount" :offset="[5, -3]" class="tab-badge-wrapper">
            <PhCloudArrowDown :weight="currentTabName === 'uncompleted' ? 'fill' : 'regular'" size="20" />
            <span class="ml-1">下载中</span>
          </n-badge>
        </template>
        <UncompletedProgresses ref="uncompletedProgressesRef" />
      </n-tab-pane>

      <n-tab-pane class="h-full p-0! overflow-auto flex flex-col" name="completed">
        <template #tab>
          <PhCheckCircle :weight="currentTabName === 'completed' ? 'fill' : 'regular'" size="20" />
          <span class="ml-1">已完成</span>
        </template>

        <CompletedProgresses ref="completedProgressesRef" />
      </n-tab-pane>

      <template #suffix>
        <n-pagination
          v-if="currentTabName === 'uncompleted' && uncompletedProgressesRef !== null"
          class="ml-auto mr-2"
          :page-count="uncompletedProgressesRef.pageCount"
          v-model:page="uncompletedProgressesRef.currentPage" />

        <n-pagination
          v-else-if="currentTabName === 'completed' && completedProgressesRef !== null"
          class="ml-auto mr-2"
          :page-count="completedProgressesRef.pageCount"
          v-model:page="completedProgressesRef.currentPage" />
      </template>
    </n-tabs>
  </div>
</template>
<style scoped>
:deep(.n-tabs-nav-scroll-wrapper) {
  @apply mt-2 h-9;
}

:deep(.n-tabs-nav__suffix) {
  @apply important-border-0;
}

:deep(.n-tabs-nav-scroll-wrapper) {
  @apply overflow-visible;
}

:deep(.v-x-scroll) {
  @apply overflow-visible;
}
</style>
