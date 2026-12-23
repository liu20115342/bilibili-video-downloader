<script setup lang="ts">
import { computed, ref, useTemplateRef, watch } from 'vue'
import { AudioMenuSearchResult, AudioSongInfo, commands } from '../../../bindings.ts'
import { PartialSelectionOptions, SelectionArea } from '@viselect/vue'
import { VList } from 'virtua/vue'
import { NButton, NCollapseTransition, NDropdown, useMessage } from 'naive-ui'
import { PhGoogleChromeLogo, PhMusicNotes } from '@phosphor-icons/vue'
import { useStore } from '../../../store.ts'
import { useEpisodeDropdown, useStringKeySelection, ensureHttps } from '../../../utils.tsx'
import {
  formatAudioDuration,
  getAudioSongUnavailableStatus,
  getAudioZoneDownloadTitle,
  getAudioZoneQualityLabel,
  getHighestAudioZoneQuality,
  isAudioSongDownloadable,
} from '../../../audioZone.ts'
import SimpleCheckbox from '../../../components/SimpleCheckbox.vue'
import IconButton from '../../../components/IconButton.vue'
import ColorfulTag from '../../../components/ColorfulTag.vue'

const props = defineProps<{
  result: AudioMenuSearchResult
}>()

const store = useStore()
const message = useMessage()
const headerShowing = ref(true)
const checkedIds = ref<Set<string>>(new Set())

const selectionOptions: PartialSelectionOptions = {
  selectables: '.selectable',
  features: { deselectOnBlur: true },
  boundaries: '.audio-menu-panel-selection-container',
}
const selectionAreaRef = useTemplateRef('selectionAreaRef')
const { selectedIds, updateSelectedIds, unselectAll } = useStringKeySelection()

const songs = computed<AudioSongInfo[]>(() => (props.result.status === 'Available' ? props.result.songs : []))
const downloadableSongs = computed(() => songs.value.filter((song) => isAudioSongDownloadable(song)))
const downloadableCount = computed(() => downloadableSongs.value.length)
const selectedCount = computed(() => checkedIds.value.size)
const downloadTitle = computed(() => getAudioZoneDownloadTitle(store.config, { includeOutputSummary: true }))

watch(
  () => props.result,
  () => {
    selectedIds.value.clear()
    checkedIds.value.clear()
    selectionAreaRef.value?.selection?.clearSelection()
  },
)

const { dropdownX, dropdownY, dropdownShowing, dropdownOptions, showDropdown } = useEpisodeDropdown(
  () => {
    selectedIds.value.forEach((id) => {
      const song = songs.value.find((item) => String(item.sid) === id)
      if (song !== undefined && isAudioSongDownloadable(song)) {
        checkedIds.value.add(id)
      }
    })
    dropdownShowing.value = false
  },
  () => {
    selectedIds.value.forEach((id) => checkedIds.value.delete(id))
    dropdownShowing.value = false
  },
  () => {
    downloadableSongs.value.forEach((song) => checkedIds.value.add(String(song.sid)))
    dropdownShowing.value = false
  },
)

function songKey(song: AudioSongInfo): string {
  return String(song.sid)
}

function checkboxChecked(song: AudioSongInfo): boolean {
  return checkedIds.value.has(songKey(song))
}

function handleCheckboxClick(song: AudioSongInfo) {
  if (!isAudioSongDownloadable(song)) {
    return
  }
  const key = songKey(song)
  if (checkedIds.value.has(key)) {
    checkedIds.value.delete(key)
  } else {
    checkedIds.value.add(key)
  }
}

function handleContextMenu(song: AudioSongInfo) {
  if (!isAudioSongDownloadable(song)) {
    return
  }
  const key = songKey(song)
  if (selectedIds.value.has(key)) {
    return
  }
  selectedIds.value.clear()
  selectedIds.value.add(key)
  const selection = selectionAreaRef.value?.selection
  if (selection) {
    selection.clearSelection()
    selection.select(`[data-key="${key}"]`)
  }
}

function qualityLabel(song: AudioSongInfo): string {
  const status = getAudioSongUnavailableStatus(song)
  if (status !== null) {
    return status
  }
  const highest = getHighestAudioZoneQuality(song.qualities)
  return highest === null ? '未知' : getAudioZoneQualityLabel(highest)
}

function goToFavorites() {
  store.currentNavName = 'fav'
}

async function downloadSong(song: AudioSongInfo, trackOrder: number) {
  if (props.result.status !== 'Available' || !isAudioSongDownloadable(song)) {
    return
  }
  await commands.createAudioDownloadTasks({
    Menu: {
      menu_info: props.result.menu_info,
      songs: [{ song, track_order: trackOrder }],
      audio_zone_quality: null,
    },
  })
}

async function downloadCheckedSongs() {
  if (props.result.status !== 'Available') {
    return
  }

  const selectedSongs = songs.value
    .map((song, index) => ({ song, trackOrder: index + 1 }))
    .filter(({ song }) => checkedIds.value.has(songKey(song)))

  const downloadable = selectedSongs.filter(({ song }) => isAudioSongDownloadable(song))
  const skipped = selectedSongs.length - downloadable.length

  if (downloadable.length === 0) {
    if (skipped > 0) {
      message.warning(`已加入 0 首，${skipped} 首因已下架或无法播放未加入。`)
    }
    return
  }

  await commands.createAudioDownloadTasks({
    Menu: {
      menu_info: props.result.menu_info,
      songs: downloadable.map(({ song, trackOrder }) => ({ song, track_order: trackOrder })),
      audio_zone_quality: null,
    },
  })

  if (skipped > 0) {
    message.warning(`已加入 ${downloadable.length} 首，${skipped} 首因已下架或无法播放未加入。`)
  }
}
</script>

<template>
  <div v-if="result.status === 'Available'" class="flex flex-col h-full select-none">
    <SelectionArea ref="selectionAreaRef" :options="selectionOptions" @move="updateSelectedIds" @start="unselectAll" />
    <div class="px-2 pt-2">
      <div class="flex items-start gap-3 border border-solid border-gray-2 rounded-lg p-3">
        <img
          class="w-20 h-20 rounded-lg object-cover flex-shrink-0"
          :src="`${ensureHttps(result.menu_info.cover)}@240w_240h_1c.webp`"
          alt=""
          draggable="false" />
        <div class="flex flex-col min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <div class="font-bold text-lg line-clamp-1" :title="result.menu_info.title">
              {{ result.menu_info.title }}
            </div>
            <n-button class="ml-auto" size="tiny" @click="headerShowing = !headerShowing">
              {{ headerShowing ? '收起' : '展开' }}
            </n-button>
          </div>
          <n-collapse-transition :show="headerShowing">
            <div class="text-gray text-13px mt-1">
              创建者：{{ result.menu_info.uname }} · {{ result.menu_info.song_num || songs.length }} 首
            </div>
            <div class="line-clamp-2 mt-1" :title="result.menu_info.intro">{{ result.menu_info.intro }}</div>
            <div class="mt-2">
              <IconButton title="在浏览器中打开" :href="result.menu_info.web_url">
                <PhGoogleChromeLogo :size="24" />
              </IconButton>
            </div>
          </n-collapse-transition>
        </div>
      </div>
      <div class="animate-pulse text-violet mt-2">左键拖动进行框选，右键打开菜单</div>
      <div
        class="grid grid-cols-[32px_40px_minmax(0,2fr)_minmax(0,1fr)_64px_88px_40px] gap-2 px-2 py-1 text-gray text-12px">
        <span></span>
        <span>#</span>
        <span>歌曲</span>
        <span>歌手</span>
        <span>时长</span>
        <span>音质</span>
        <span></span>
      </div>
    </div>

    <div class="audio-menu-panel-selection-container flex-1 min-h-0 px-2" @contextmenu="showDropdown">
      <VList class="h-full" :data="songs" #default="{ item, index }: { item: AudioSongInfo; index: number }">
        <div
          :data-key="songKey(item)"
          class="grid grid-cols-[32px_40px_minmax(0,2fr)_minmax(0,1fr)_64px_88px_40px] gap-2 items-center px-2 py-1 rounded"
          :class="[
            isAudioSongDownloadable(item) ? 'selectable' : 'opacity-50',
            selectedIds.has(songKey(item)) ? 'selected bg-[rgb(204,232,255)]' : 'hover:bg-gray-1',
          ]"
          @contextmenu="handleContextMenu(item)">
          <SimpleCheckbox
            size="small"
            :checked="checkboxChecked(item)"
            :on-click="() => handleCheckboxClick(item)"
            :class="{ 'pointer-events-none': !isAudioSongDownloadable(item) }" />
          <span class="text-gray">{{ String(index + 1).padStart(2, '0') }}</span>
          <span class="truncate" :title="item.title">{{ item.title }}</span>
          <span class="truncate text-gray" :title="item.author">{{ item.author }}</span>
          <span class="text-gray">{{ formatAudioDuration(item.duration) }}</span>
          <ColorfulTag :color="isAudioSongDownloadable(item) ? 'blue' : 'gray'">{{ qualityLabel(item) }}</ColorfulTag>
          <IconButton
            v-if="isAudioSongDownloadable(item)"
            :title="downloadTitle"
            @click="downloadSong(item, index + 1)">
            <PhMusicNotes :size="20" />
          </IconButton>
          <span v-else></span>
        </div>
      </VList>
    </div>

    <div class="flex items-center gap-2 m-2">
      <span>已勾选 {{ selectedCount }} / {{ downloadableCount }} 可下载</span>
      <n-button class="ml-auto" size="small" type="primary" @click="downloadCheckedSongs">
        <template #icon>
          <PhMusicNotes :size="16" />
        </template>
        下载勾选歌曲
      </n-button>
    </div>

    <n-dropdown
      placement="bottom-start"
      trigger="manual"
      :x="dropdownX"
      :y="dropdownY"
      :options="dropdownOptions"
      :show="dropdownShowing"
      :on-clickoutside="() => (dropdownShowing = false)" />
  </div>

  <div v-else class="h-full flex flex-col items-center justify-center gap-3 px-6 text-center">
    <template v-if="result.status === 'PersonalPlaylist'">
      <div class="text-xl font-bold">暂不支持个人歌单</div>
      <div class="text-gray max-w-xl">
        「{{ result.title }}」是 {{ result.author }} 的个人歌单，B
        站已不提供个人歌单的曲目接口。可以把歌曲加入收藏夹，再到“收藏夹”页批量下载。
      </div>
      <div class="flex gap-2">
        <n-button type="primary" @click="goToFavorites">前往收藏夹</n-button>
        <n-button tag="a" :href="result.web_url" target="_blank">在浏览器中打开</n-button>
      </div>
    </template>
    <template v-else-if="result.status === 'Offlined'">
      <div class="text-xl font-bold">歌单已下架</div>
      <div class="text-gray max-w-xl">「{{ result.title }}」已被下架，无法读取曲目。</div>
      <n-button tag="a" :href="result.web_url" target="_blank">在浏览器中打开</n-button>
    </template>
    <template v-else>
      <div class="text-xl font-bold">找不到这个歌单</div>
      <div class="text-gray max-w-xl">am{{ result.am_id }} 不存在或已被删除，请检查链接或编号。</div>
    </template>
  </div>
</template>
