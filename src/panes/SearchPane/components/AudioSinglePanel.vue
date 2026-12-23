<script setup lang="ts">
import { computed, inject, useTemplateRef } from 'vue'
import { AudioSingleSearchResult, AudioSongInfo, commands } from '../../../bindings.ts'
import { PhGoogleChromeLogo, PhMusicNotes } from '@phosphor-icons/vue'
import { NButton, NTooltip } from 'naive-ui'
import { useStore } from '../../../store.ts'
import { ensureHttps, isElementInViewport, playTaskToQueueAnimation } from '../../../utils.tsx'
import { navDownloadButtonRefKey, searchPaneRefKey } from '../../../injection_keys.ts'
import {
  formatAudioDuration,
  getAudioSongSingerName,
  getAudioSongUnavailableStatus,
  getAudioZoneDownloadTitle,
  getAudioZoneLosslessHint,
  getAudioZoneQualityLabel,
  isVipUser,
} from '../../../audioZone.ts'
import ColorfulTag from '../../../components/ColorfulTag.vue'
import IconButton from '../../../components/IconButton.vue'

const props = defineProps<{
  result: AudioSingleSearchResult
}>()

const store = useStore()
const searchPaneRef = inject(searchPaneRefKey)
const navDownloadButtonRef = inject(navDownloadButtonRefKey)
const rootDivRef = useTemplateRef('rootDivRef')
const downloadButtonRef = useTemplateRef('downloadButtonRef')

const song = computed<AudioSongInfo | null>(() => {
  if (props.result.status === 'Available') {
    return props.result.song
  }
  if (props.result.status === 'Offlined') {
    return props.result.song
  }
  return null
})

const sid = computed(() => {
  if (props.result.status === 'Available') {
    return props.result.song.sid
  }
  return props.result.sid
})

const unavailableStatus = computed(() => {
  if (props.result.status === 'NotFound') {
    return '已下架'
  }
  if (props.result.status === 'Offlined') {
    return '已下架'
  }
  if (song.value !== null) {
    return getAudioSongUnavailableStatus(song.value)
  }
  return null
})

const downloadable = computed(() => props.result.status === 'Available' && unavailableStatus.value === null)
const isVip = computed(() => isVipUser(store.userInfo?.vipStatus))
const hasLyric = computed(() => song.value?.has_lyric === true)
const downloadTitle = computed(() =>
  getAudioZoneDownloadTitle(store.config, {
    hasLyric: hasLyric.value,
    includeOutputSummary: true,
    lossless: getAudioZoneLosslessHint(song.value?.qualities, isVip.value),
  }),
)
const singerName = computed(() => getAudioSongSingerName(song.value))
const browserHref = computed(() => `https://www.bilibili.com/audio/au${sid.value}`)
const linkedBvid = computed(() => {
  const bvid = song.value?.bvid?.trim() ?? ''
  return bvid === '' ? null : bvid
})

function searchUploader() {
  const uid = song.value?.uid
  if (uid === undefined || uid <= 0) {
    return
  }
  searchPaneRef?.value?.search(`uid${uid}`, 'UserVideo')
}

function searchLinkedVideo() {
  if (linkedBvid.value === null) {
    return
  }
  searchPaneRef?.value?.search(linkedBvid.value, 'Normal')
}

async function downloadSong() {
  if (!downloadable.value || song.value === null) {
    return
  }

  await commands.createAudioDownloadTasks({
    Single: {
      song: song.value,
      audio_zone_quality: null,
    },
  })

  const from = downloadButtonRef.value?.$el
  const to = navDownloadButtonRef?.value
  if (from instanceof Element && to !== undefined && to !== null && rootDivRef.value !== null) {
    if (isElementInViewport(rootDivRef.value)) {
      playTaskToQueueAnimation(from, to, true)
    }
  }
}
</script>

<template>
  <div class="flex flex-col h-full gap-2 select-none p-2" ref="rootDivRef">
    <div class="flex gap-3 border border-solid border-gray-2 rounded-lg p-3">
      <img
        class="w-180px h-180px rounded-lg object-cover flex-shrink-0"
        :src="song !== null ? `${ensureHttps(song.cover)}@360w_360h_1c.webp` : undefined"
        alt=""
        draggable="false" />
      <div class="flex flex-col min-w-0 flex-1">
        <div class="text-lg font-bold line-clamp-2" :title="song?.title ?? `au${sid}`">
          {{ song?.title ?? `au${sid}` }}
        </div>
        <div class="mt-2 text-gray text-13px flex flex-wrap items-center gap-x-2 gap-y-1">
          <span>歌手：{{ singerName }}</span>
          <span>·</span>
          <span>
            UP：
            <a
              v-if="song !== null && song.uid > 0"
              class="color-inherit no-underline hover:text-sky-5 cursor-pointer"
              href="#"
              @click.prevent="searchUploader">
              {{ song.uname || '未知' }}
            </a>
            <span v-else>{{ song?.uname || '未知' }}</span>
          </span>
          <span>·</span>
          <span>时长 {{ formatAudioDuration(song?.duration ?? 0) }}</span>
        </div>

        <div v-if="song !== null && song.qualities.length > 0" class="mt-2 flex flex-wrap gap-1">
          <template v-for="item in song.qualities" :key="`${item.quality}-${item.type}`">
            <n-tooltip v-if="item.quality === 'Lossless' && !isVip" placement="top" trigger="hover">
              无损音质需要大会员
              <template #trigger>
                <ColorfulTag color="gray">无损 🔒大会员</ColorfulTag>
              </template>
            </n-tooltip>
            <ColorfulTag v-else color="blue">{{ getAudioZoneQualityLabel(item.quality) }}</ColorfulTag>
          </template>
        </div>

        <div class="mt-2 flex flex-wrap gap-1 items-center">
          <ColorfulTag v-if="hasLyric" color="amber">有歌词</ColorfulTag>
          <a
            v-if="linkedBvid !== null"
            class="text-sky-5 no-underline hover:underline cursor-pointer"
            href="#"
            @click.prevent="searchLinkedVideo">
            关联视频 {{ linkedBvid }} ↗
          </a>
          <ColorfulTag v-if="unavailableStatus !== null" color="red">{{ unavailableStatus }}</ColorfulTag>
        </div>

        <div v-if="unavailableStatus !== null" class="mt-2 text-red-5">
          {{
            unavailableStatus === '已下架'
              ? `这首歌已下架或不存在（au${sid}）。`
              : '这首歌只提供试听或暂时不能播放，无法下载完整音频。'
          }}
        </div>

        <div class="mt-auto pt-3 flex gap-2 items-center">
          <IconButton title="在浏览器中打开" :href="browserHref">
            <PhGoogleChromeLogo :size="24" />
          </IconButton>
          <n-tooltip placement="top" trigger="hover">
            {{ downloadTitle }}
            <template #trigger>
              <n-button
                ref="downloadButtonRef"
                type="primary"
                size="small"
                :disabled="!downloadable"
                @click="downloadSong">
                <template #icon>
                  <PhMusicNotes :size="18" />
                </template>
                下载音频
              </n-button>
            </template>
          </n-tooltip>
        </div>
      </div>
    </div>
  </div>
</template>
