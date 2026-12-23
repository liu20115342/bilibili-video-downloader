<script setup lang="ts">
import { computed, watch } from 'vue'
import { useStore } from '../../../store.ts'
import { VueDraggable } from 'vue-draggable-plus'
import ColorfulTag from '../../../components/ColorfulTag.vue'
import AudioOutputControls from '../../../components/AudioOutputControls.vue'
import { getVideoQualityName, getAudioQualityName, getCodecTypeName } from '../../../utils.tsx'
import { inferDownloadMode, syncLegacyDownloadFlags } from '../../../downloadMode.ts'
import { NTooltip, NCheckbox, NRadioGroup, NRadioButton } from 'naive-ui'
import { DownloadMode } from '../../../bindings.ts'

const store = useStore()

const downloadMode = computed<DownloadMode>(() => {
  if (store.config === undefined) {
    return 'VideoAndAudio'
  }
  return inferDownloadMode(store.config.download_mode, store.config.download_video, store.config.download_audio)
})

const isAudioOnly = computed(() => downloadMode.value === 'AudioOnly')
const showAudioSettings = computed(() => downloadMode.value !== 'VideoOnly')

watch(downloadMode, () => {
  if (store.config === undefined) {
    return
  }
  syncLegacyDownloadFlags(store.config)
})

function handleDownloadModeUpdate(value: string | number) {
  if (store.config === undefined) {
    return
  }
  if (value === 'VideoAndAudio' || value === 'VideoOnly' || value === 'AudioOnly') {
    store.config.download_mode = value
    syncLegacyDownloadFlags(store.config)
  }
}
</script>

<template>
  <div v-if="store.config !== undefined" class="flex flex-col gap-row-1">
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
          v-model:output-format="store.config.audio_output_format"
          v-model:mp3-bitrate="store.config.audio_mp3_bitrate" />
        <div class="text-gray text-12px">ⓘ 杜比全景声音源会保持原始格式</div>
      </div>
    </div>

    <div v-if="showAudioSettings" class="flex gap-2 items-center">
      <span class="w-15 font-bold">音频处理</span>
      <n-tooltip placement="top" trigger="hover">
        <div>
          标题＝分P标题或视频标题；艺术家＝UP 主；专辑＝收藏夹名 > 合集/番剧/课程名 > 视频标题；音轨号＝分P序号或集数
        </div>
        <template #trigger>
          <n-checkbox class="w-22" v-model:checked="store.config.audio_embed_metadata">写入标签</n-checkbox>
        </template>
      </n-tooltip>
      <n-checkbox class="w-22" v-model:checked="store.config.audio_embed_cover">嵌入封面</n-checkbox>
    </div>

    <div class="flex gap-2 items-center">
      <span class="w-15 font-bold">歌词</span>
      <n-checkbox v-model:checked="store.config.download_lyric">保存歌词（.lrc）</n-checkbox>
      <span class="text-gray text-12px">仅音频区歌曲</span>
    </div>

    <div class="flex gap-2">
      <span class="w-15 font-bold">视频处理</span>
      <n-tooltip placement="top" trigger="hover">
        <div>{{ isAudioOnly ? '仅音频模式不合并' : '自动合并音频和视频' }}</div>
        <template #trigger>
          <n-checkbox class="w-22" v-model:checked="store.config.auto_merge" :disabled="isAudioOnly">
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
          <n-checkbox class="w-22" v-model:checked="store.config.embed_chapter" :disabled="isAudioOnly">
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
          <n-checkbox class="w-22" v-model:checked="store.config.embed_skip" :disabled="isAudioOnly">
            标记广告
          </n-checkbox>
        </template>
      </n-tooltip>
    </div>

    <div v-if="isAudioOnly" class="text-gray text-12px">仅音频模式附带下载（与视频模式的勾选互不影响）</div>

    <div class="flex gap-2">
      <span class="w-15 font-bold">下载弹幕</span>
      <template v-if="isAudioOnly">
        <n-checkbox class="w-22" v-model:checked="store.config.audio_only_extra.download_xml_danmaku">
          xml弹幕
        </n-checkbox>
        <n-checkbox class="w-22" v-model:checked="store.config.audio_only_extra.download_ass_danmaku">
          ass弹幕
        </n-checkbox>
        <n-checkbox class="w-22" v-model:checked="store.config.audio_only_extra.download_json_danmaku">
          json弹幕
        </n-checkbox>
      </template>
      <template v-else>
        <n-checkbox class="w-22" v-model:checked="store.config.download_xml_danmaku">xml弹幕</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="store.config.download_ass_danmaku">ass弹幕</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="store.config.download_json_danmaku">json弹幕</n-checkbox>
      </template>
    </div>

    <div class="flex gap-2">
      <span class="w-15 font-bold">其他内容</span>
      <template v-if="isAudioOnly">
        <n-checkbox class="w-22" v-model:checked="store.config.audio_only_extra.download_subtitle">下载字幕</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="store.config.audio_only_extra.download_cover">
          单独保存封面
        </n-checkbox>
      </template>
      <template v-else>
        <n-checkbox class="w-22" v-model:checked="store.config.download_subtitle">下载字幕</n-checkbox>
        <n-checkbox class="w-22" v-model:checked="store.config.download_cover">下载封面</n-checkbox>
      </template>
    </div>

    <div class="flex gap-2">
      <span class="w-15 font-bold">元数据</span>
      <n-tooltip placement="top" trigger="hover">
        <div>还会顺便下载poster和fanart(如果有的话)</div>
        <template #trigger>
          <n-checkbox class="w-22" v-if="isAudioOnly" v-model:checked="store.config.audio_only_extra.download_nfo">
            nfo刮削
          </n-checkbox>
          <n-checkbox class="w-22" v-else v-model:checked="store.config.download_nfo">nfo刮削</n-checkbox>
        </template>
      </n-tooltip>
      <n-checkbox v-if="isAudioOnly" class="w-22" v-model:checked="store.config.audio_only_extra.download_json">
        json刮削
      </n-checkbox>
      <n-checkbox v-else class="w-22" v-model:checked="store.config.download_json">json刮削</n-checkbox>
    </div>

    <div class="flex flex-justify-between">
      <div :class="{ 'opacity-50 pointer-events-none': isAudioOnly }">
        <span class="whitespace-nowrap font-bold">画质优先级</span>
        <span v-if="isAudioOnly" class="ml-1 text-gray text-12px">仅音频模式下不生效</span>
        <div class="overflow-auto overflow-x-hidden h-36">
          <VueDraggable
            :force-fallback="true"
            :fallback-on-body="true"
            :animation="300"
            :disabled="isAudioOnly"
            v-model="store.config.video_quality_priority"
            ghostClass="draggable-ghost"
            class="select-none flex flex-col gap-2">
            <ColorfulTag
              class="whitespace-nowrap"
              :class="isAudioOnly ? '' : 'cursor-move'"
              color="blue"
              v-for="videoQuality in store.config.video_quality_priority"
              :key="videoQuality">
              {{ getVideoQualityName(videoQuality) }}
            </ColorfulTag>
          </VueDraggable>
        </div>
      </div>

      <div>
        <span class="whitespace-nowrap font-bold">音质优先级</span>
        <VueDraggable
          :force-fallback="true"
          :fallback-on-body="true"
          v-model="store.config.audio_quality_priority"
          :animation="300"
          ghostClass="draggable-ghost"
          class="select-none flex flex-col gap-2">
          <ColorfulTag
            class="whitespace-nowrap cursor-move"
            color="blue"
            v-for="audioQuality in store.config.audio_quality_priority"
            :key="audioQuality">
            {{ getAudioQualityName(audioQuality) }}
          </ColorfulTag>
        </VueDraggable>
        <div class="text-gray text-12px mt-1">番剧和课程只有 64K～192K</div>
        <div class="text-gray text-12px">音频区歌曲默认取最高可用音质</div>
      </div>

      <div :class="{ 'opacity-50 pointer-events-none': isAudioOnly }">
        <span class="whitespace-nowrap font-bold">编码优先级</span>
        <span v-if="isAudioOnly" class="ml-1 text-gray text-12px">仅音频模式下不生效</span>
        <VueDraggable
          :force-fallback="true"
          :fallback-on-body="true"
          v-model="store.config.codec_type_priority"
          :animation="300"
          :disabled="isAudioOnly"
          ghostClass="draggable-ghost"
          class="select-none flex flex-col gap-2">
          <ColorfulTag
            class="whitespace-nowrap"
            :class="isAudioOnly ? '' : 'cursor-move'"
            color="blue"
            v-for="codecType in store.config.codec_type_priority"
            :key="codecType">
            {{ getCodecTypeName(codecType, { AVC: 'AVC (H.264)', HEVC: 'HEVC (H.265)' }) }}
          </ColorfulTag>
        </VueDraggable>
      </div>
    </div>

    <div class="flex flex-col">
      <span class="font-bold">文件已存在时</span>
      <n-radio-group v-model:value="store.config.file_exist_action" size="small">
        <n-radio-button value="Overwrite">覆盖旧文件</n-radio-button>
        <n-radio-button value="Skip">跳过下载</n-radio-button>
      </n-radio-group>
    </div>

    <div class="flex flex-col">
      <span class="font-bold">其他</span>
      <n-checkbox class="w-fit" v-model:checked="store.config.auto_start_download_task">
        创建下载任务后自动开始
      </n-checkbox>
    </div>
  </div>
</template>

<style scoped>
.draggable-ghost {
  opacity: 0.5;
}
</style>
