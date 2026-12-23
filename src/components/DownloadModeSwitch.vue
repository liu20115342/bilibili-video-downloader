<script setup lang="ts">
import { computed } from 'vue'
import { PhCaretDown, PhFilmStrip, PhMusicNotes } from '@phosphor-icons/vue'
import { NCheckbox, NPopover, NRadioButton, NRadioGroup } from 'naive-ui'
import { AudioBitrate, AudioOutputFormat } from '../bindings.ts'
import { useStore } from '../store.ts'
import { inferDownloadMode } from '../downloadMode.ts'
import AudioOutputControls from './AudioOutputControls.vue'
import IconButton from './IconButton.vue'

const store = useStore()

const downloadMode = computed(() => {
  if (store.config === undefined) {
    return 'VideoAndAudio'
  }
  return inferDownloadMode(store.config.download_mode, store.config.download_video, store.config.download_audio)
})

const switchValue = computed(() => (downloadMode.value === 'AudioOnly' ? 'audio' : 'video'))
const showNoAudioHint = computed(() => downloadMode.value === 'VideoOnly')

async function handleSwitchUpdate(value: string | number) {
  if (store.config === undefined) {
    return
  }

  if (value === 'audio') {
    if (downloadMode.value === 'AudioOnly') {
      return
    }
    await store.setDownloadMode('AudioOnly', true)
    return
  }

  if (downloadMode.value === 'VideoOnly' || downloadMode.value === 'VideoAndAudio') {
    return
  }

  await store.setDownloadMode('VideoAndAudio', true)
}

async function updateAudioOutputFormat(value: AudioOutputFormat) {
  if (store.config === undefined) {
    return
  }
  store.beginSilentConfigSave()
  try {
    store.config.audio_output_format = value
    await store.saveConfig()
  } finally {
    await store.endSilentConfigSave()
  }
}

async function updateAudioMp3Bitrate(value: AudioBitrate) {
  if (store.config === undefined) {
    return
  }
  store.beginSilentConfigSave()
  try {
    store.config.audio_mp3_bitrate = value
    await store.saveConfig()
  } finally {
    await store.endSilentConfigSave()
  }
}

async function updateAudioEmbedMetadata(value: boolean) {
  if (store.config === undefined) {
    return
  }
  store.beginSilentConfigSave()
  try {
    store.config.audio_embed_metadata = value
    await store.saveConfig()
  } finally {
    await store.endSilentConfigSave()
  }
}

async function updateAudioEmbedCover(value: boolean) {
  if (store.config === undefined) {
    return
  }
  store.beginSilentConfigSave()
  try {
    store.config.audio_embed_cover = value
    await store.saveConfig()
  } finally {
    await store.endSilentConfigSave()
  }
}

async function updateDownloadLyric(value: boolean) {
  if (store.config === undefined) {
    return
  }
  store.beginSilentConfigSave()
  try {
    store.config.download_lyric = value
    await store.saveConfig()
  } finally {
    await store.endSilentConfigSave()
  }
}
</script>

<template>
  <div v-if="store.config !== undefined" class="flex items-center gap-1">
    <n-radio-group :value="switchValue" size="small" @update:value="handleSwitchUpdate">
      <n-radio-button value="video">
        <span class="inline-flex items-center gap-1">
          <PhFilmStrip :size="16" />
          视频
        </span>
      </n-radio-button>
      <n-radio-button value="audio">
        <span class="inline-flex items-center gap-1">
          <PhMusicNotes :size="16" />
          仅音频
        </span>
      </n-radio-button>
    </n-radio-group>
    <span v-if="showNoAudioHint" class="text-gray text-12px whitespace-nowrap">无音频</span>
    <n-popover trigger="click" placement="bottom-end" :width="260">
      <template #trigger>
        <IconButton title="音频输出设置">
          <PhCaretDown :size="20" />
        </IconButton>
      </template>
      <div class="flex flex-col gap-2">
        <div class="font-bold">音频输出</div>
        <AudioOutputControls
          :output-format="store.config.audio_output_format"
          :mp3-bitrate="store.config.audio_mp3_bitrate"
          @update:output-format="updateAudioOutputFormat"
          @update:mp3-bitrate="updateAudioMp3Bitrate" />
        <div class="border-t border-t-solid border-gray-2 pt-2 flex flex-col gap-1">
          <n-checkbox :checked="store.config.audio_embed_metadata" @update:checked="updateAudioEmbedMetadata">
            写入标签（标题/艺术家/专辑）
          </n-checkbox>
          <n-checkbox :checked="store.config.audio_embed_cover" @update:checked="updateAudioEmbedCover">
            嵌入封面
          </n-checkbox>
          <n-checkbox :checked="store.config.download_lyric" @update:checked="updateDownloadLyric">
            保存歌词（.lrc）
          </n-checkbox>
          <div class="text-gray text-12px">仅音频区歌曲</div>
        </div>
        <div class="text-gray text-12px">ⓘ 杜比全景声音源会保持原始格式</div>
      </div>
    </n-popover>
  </div>
</template>
