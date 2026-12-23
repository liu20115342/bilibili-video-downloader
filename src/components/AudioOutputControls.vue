<script setup lang="ts">
import { computed } from 'vue'
import { AudioBitrate, AudioOutputFormat } from '../bindings.ts'
import { NRadioButton, NRadioGroup } from 'naive-ui'

const outputFormat = defineModel<AudioOutputFormat>('outputFormat', { required: true })
const mp3Bitrate = defineModel<AudioBitrate>('mp3Bitrate', { required: true })

const props = withDefaults(
  defineProps<{
    compact?: boolean
    dolbyLocked?: boolean
    disabled?: boolean
    originalKind?: 'm4a' | 'flac' | 'generic'
  }>(),
  {
    compact: false,
    dolbyLocked: false,
    disabled: false,
    originalKind: 'm4a',
  },
)

const originalLabel = computed(() => {
  if (props.originalKind === 'flac') {
    return props.compact ? '原始 FLAC' : '原始格式（FLAC）'
  }
  if (props.originalKind === 'generic') {
    return props.compact ? '原始格式' : '原始格式（不转码，最快）'
  }
  return props.compact ? '原始 m4a' : '原始 m4a（不转码，最快）'
})
const formatDisabled = computed(() => props.disabled || props.dolbyLocked)
</script>

<template>
  <div class="flex flex-col gap-1">
    <div class="flex items-center gap-2 flex-wrap">
      <n-radio-group v-model:value="outputFormat" size="small" :disabled="disabled">
        <n-radio-button value="Original" :disabled="disabled">{{ originalLabel }}</n-radio-button>
        <n-radio-button value="Mp3" :disabled="formatDisabled">MP3</n-radio-button>
        <n-radio-button value="Flac" :disabled="formatDisabled">FLAC</n-radio-button>
      </n-radio-group>
      <n-radio-group
        v-if="outputFormat === 'Mp3' && !dolbyLocked"
        v-model:value="mp3Bitrate"
        size="small"
        :disabled="disabled">
        <n-radio-button value="K128">128k</n-radio-button>
        <n-radio-button value="K192">192k</n-radio-button>
        <n-radio-button value="K320">320k</n-radio-button>
      </n-radio-group>
    </div>
    <div v-if="outputFormat === 'Flac' && !dolbyLocked" class="text-amber-6 text-12px">
      非 Hi-Res 音源转 FLAC 不会提升音质，只会增大体积
    </div>
  </div>
</template>
