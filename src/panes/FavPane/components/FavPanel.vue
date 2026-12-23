<script setup lang="tsx">
import { computed, inject, nextTick, onMounted, ref, useTemplateRef, watch } from 'vue'
import { commands, FavFolders, Folder, FavInfo, MediaInFav } from '../../../bindings.ts'
import { PartialSelectionOptions, SelectionArea } from '@viselect/vue'
import { useStringKeySelection } from '../../../utils.tsx'
import { DropdownOption, NButton, NDropdown, NIcon, NPagination, NSelect, SelectOption } from 'naive-ui'
import { PhCheck, PhChecks, PhMusicNotes, PhVideo, PhX } from '@phosphor-icons/vue'
import { searchPaneRefKey } from '../../../injection_keys.ts'
import FavCard from './FavCard.vue'
import DownloadModeSwitch from '../../../components/DownloadModeSwitch.vue'
import { useStore } from '../../../store.ts'
import { isAudioOnlyMode } from '../../../downloadMode.ts'
import { favMediaKey } from '../../../audioZone.ts'

const favInfo = defineModel<FavInfo>('favInfo', { required: true })
const props = withDefaults(
  defineProps<{
    showModeSwitch?: boolean
  }>(),
  {
    showModeSwitch: true,
  },
)

const store = useStore()

const searchPaneRef = inject(searchPaneRefKey)

const favFolders = ref<FavFolders>()
const selectedMediaListId = ref<number>(favInfo.value.info.id)
const currentPage = ref<number>(1)

const selectedFolder = computed<Folder | undefined>(() => {
  return favFolders.value?.list.find((folder) => folder.id === selectedMediaListId.value)
})

const selectOptions = computed<SelectOption[]>(() => {
  if (favFolders.value === undefined) {
    return []
  }
  return favFolders.value.list.map((folder) => ({
    label: folder.title,
    value: folder.id,
  }))
})

const pageCount = computed<number>(() => {
  if (selectedFolder.value === undefined) {
    return 1
  }
  return Math.ceil(selectedFolder.value.media_count / 36)
})

onMounted(async () => {
  const result = await commands.getFavFolders(favInfo.value.info.mid)
  if (result.status === 'error') {
    console.error(result.error)
    return
  }
  favFolders.value = result.data
})

watch(
  () => selectedMediaListId.value,
  () => {
    if (favFolders.value === undefined) {
      return
    }
    getFav(1)
  },
)

async function getFav(page: number) {
  currentPage.value = page
  const result = await commands.getFavInfo({ media_list_id: selectedMediaListId.value, pn: page })
  if (result.status === 'error') {
    console.error(result.error)
    return
  }
  favInfo.value = result.data
}

function isSelectableMedia(media: MediaInFav): boolean {
  return media.attr === 0 && (media.type === 2 || media.type === 12)
}

const selectableMedias = computed(() => favInfo.value.medias?.filter((media) => isSelectableMedia(media)) ?? [])

const favCardRefs = useTemplateRef<InstanceType<typeof FavCard>[]>('favCardRefs')
const favCardRefsMap = computed<Map<string, InstanceType<typeof FavCard>>>(() => {
  const map = new Map<string, InstanceType<typeof FavCard>>()
  favCardRefs.value?.forEach((card) => map.set(favMediaKey(card.media), card))
  return map
})

const selectionOptions: PartialSelectionOptions = {
  selectables: '.selectable',
  features: { deselectOnBlur: true },
  boundaries: '.fav-panel-selection-container',
}
const selectionAreaRef = useTemplateRef('selectionAreaRef')
const { selectedIds, updateSelectedIds, unselectAll } = useStringKeySelection()
const checkedIds = ref<Set<string>>(new Set())

watch(favInfo, async () => {
  selectedIds.value.clear()
  checkedIds.value.clear()
  selectionAreaRef.value?.selection?.clearSelection()
  selectionAreaRef.value?.$el.scrollTo({ top: 0, behavior: 'instant' })
})

const checkedMedias = computed(() => selectableMedias.value.filter((media) => checkedIds.value.has(favMediaKey(media))))
const checkedVideoCount = computed(() => checkedMedias.value.filter((media) => media.type === 2).length)
const checkedMusicCount = computed(() => checkedMedias.value.filter((media) => media.type === 12).length)

const batchDownloadLabel = computed(() => {
  const videoCount = checkedVideoCount.value
  const musicCount = checkedMusicCount.value
  const totalCount = videoCount + musicCount

  if (isAudioOnlyMode(store.config)) {
    return `下载勾选音频（${totalCount}）`
  }
  if (videoCount > 0 && musicCount > 0) {
    return `下载勾选（${videoCount} 视频 + ${musicCount} 音频）`
  }
  if (musicCount > 0) {
    return `下载勾选音频（${musicCount}）`
  }
  if (videoCount > 0) {
    return `下载勾选视频（${videoCount}）`
  }
  return '下载勾选视频'
})

const dropdownX = ref<number>(0)
const dropdownY = ref<number>(0)
const dropdownShowing = ref<boolean>(false)
const dropdownOptions: DropdownOption[] = [
  {
    label: '勾选',
    key: 'check',
    icon: () => (
      <NIcon size="20">
        <PhCheck />
      </NIcon>
    ),
    props: {
      onClick: () => {
        selectedIds.value.forEach((key) => checkedIds.value.add(key))
        dropdownShowing.value = false
      },
    },
  },
  {
    label: '取消勾选',
    key: 'uncheck',
    icon: () => (
      <NIcon size="20">
        <PhX />
      </NIcon>
    ),
    props: {
      onClick: () => {
        selectedIds.value.forEach((key) => checkedIds.value.delete(key))
        dropdownShowing.value = false
      },
    },
  },
  {
    label: '全选',
    key: 'select-all',
    icon: () => (
      <NIcon size="20">
        <PhChecks />
      </NIcon>
    ),
    props: {
      onClick: () => {
        selectableMedias.value.forEach((media) => checkedIds.value.add(favMediaKey(media)))
        dropdownShowing.value = false
      },
    },
  },
  {
    label: '只勾选音乐',
    key: 'select-music',
    icon: () => (
      <NIcon size="20">
        <PhMusicNotes />
      </NIcon>
    ),
    props: {
      onClick: () => {
        checkedIds.value = new Set(
          selectableMedias.value.filter((media) => media.type === 12).map((media) => favMediaKey(media)),
        )
        dropdownShowing.value = false
      },
    },
  },
  {
    label: '只勾选视频',
    key: 'select-video',
    icon: () => (
      <NIcon size="20">
        <PhVideo />
      </NIcon>
    ),
    props: {
      onClick: () => {
        checkedIds.value = new Set(
          selectableMedias.value.filter((media) => media.type === 2).map((media) => favMediaKey(media)),
        )
        dropdownShowing.value = false
      },
    },
  },
]

async function showDropdown(e: MouseEvent) {
  dropdownShowing.value = false
  await nextTick()
  dropdownShowing.value = true
  dropdownX.value = e.clientX
  dropdownY.value = e.clientY
}

const { downloadEpisode, checkboxChecked, handleCheckboxClick, handleContextMenu } = useFavCard(
  async (media: MediaInFav) => {
    await downloadFavMedia(media)
  },
  (media: MediaInFav) => {
    return checkedIds.value.has(favMediaKey(media))
  },
  (media: MediaInFav) => {
    const key = favMediaKey(media)
    if (checkedIds.value.has(key)) {
      checkedIds.value.delete(key)
    } else {
      checkedIds.value.add(key)
    }
  },
  (media: MediaInFav) => {
    const key = favMediaKey(media)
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
  },
)

async function downloadFavMedia(media: MediaInFav) {
  if (media.type === 12) {
    await commands.createAudioDownloadTasks({
      Fav: {
        fav_title: favInfo.value.info.title,
        medias: [media],
        audio_zone_quality: null,
      },
    })
    return
  }

  const result = await commands.getNormalInfo({ Aid: media.id })
  if (result.status === 'error') {
    console.error(result.error)
    return
  }
  await commands.createDownloadTasks({
    Normal: {
      info: result.data,
      aid_cid_pairs: [[media.id, null]],
      fav_title: favInfo.value.info.title,
    },
  })
}

async function downloadCheckedEpisodes() {
  for (const media of checkedMedias.value) {
    await downloadFavMedia(media)
    const card = favCardRefsMap.value.get(favMediaKey(media))
    if (card !== undefined) {
      card.playDownloadAnimation()
    }
    await new Promise((resolve) => setTimeout(resolve, 200))
  }
}

function useFavCard(
  downloadEpisode: (media: MediaInFav) => Promise<void>,
  checkboxChecked: (media: MediaInFav) => boolean,
  handleCheckboxClick: (media: MediaInFav) => void,
  handleContextMenu: (media: MediaInFav) => void,
) {
  return {
    downloadEpisode,
    checkboxChecked,
    handleCheckboxClick,
    handleContextMenu,
  }
}
</script>

<template>
  <div class="flex flex-col h-full select-none overflow-auto">
    <SelectionArea ref="selectionAreaRef" :options="selectionOptions" @move="updateSelectedIds" @start="unselectAll" />
    <div class="fav-panel-selection-container flex flex-col flex-1 px-2 overflow-auto" @contextmenu="showDropdown">
      <div class="animate-pulse text-violet">左键拖动进行框选，右键打开菜单</div>
      <div class="flex flex-wrap gap-2">
        <template v-for="media in favInfo.medias" :key="favMediaKey(media)">
          <FavCard
            v-if="media.attr === 0 && media.type === 2"
            ref="favCardRefs"
            :data-key="favMediaKey(media)"
            :class="[
              'selectable border border-solid border-transparent',
              selectedIds.has(favMediaKey(media)) ? 'selected shadow-md' : 'hover:bg-gray-1',
            ]"
            :media="media"
            :download-episode="downloadEpisode"
            :checkbox-checked="checkboxChecked"
            :handle-checkbox-click="handleCheckboxClick"
            :handle-context-menu="handleContextMenu"
            :search="searchPaneRef?.search" />

          <FavCard
            v-else-if="media.attr === 0 && media.type === 12"
            ref="favCardRefs"
            :data-key="favMediaKey(media)"
            :class="[
              'selectable border border-solid border-transparent',
              selectedIds.has(favMediaKey(media)) ? 'selected shadow-md' : 'hover:bg-gray-1',
            ]"
            :media="media"
            :download-episode="downloadEpisode"
            :checkbox-checked="checkboxChecked"
            :handle-checkbox-click="handleCheckboxClick"
            :handle-context-menu="handleContextMenu"
            :search="searchPaneRef?.search" />

          <FavCard
            v-else-if="media.attr === 0 && media.type === 24"
            ref="favCardRefs"
            class="border border-solid border-transparent hover:border-gray-3"
            :media="media"
            :search="searchPaneRef?.search" />

          <FavCard
            v-else
            ref="favCardRefs"
            class="border border-solid border-transparent hover:border-gray-3"
            :media="media" />
        </template>
      </div>
    </div>

    <div class="flex gap-2 m-2 box-border">
      <n-pagination :page-count="pageCount" :page="currentPage" @update:page="getFav($event)" />
      <n-select class="w-40%" size="small" v-model:value="selectedMediaListId" :options="selectOptions" />
      <DownloadModeSwitch v-if="props.showModeSwitch" class="ml-auto" />
      <n-button
        :class="props.showModeSwitch ? '' : 'ml-auto'"
        size="small"
        type="primary"
        @click="downloadCheckedEpisodes">
        {{ batchDownloadLabel }}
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
</template>

<style scoped>
.fav-panel-selection-container .selected {
  @apply bg-[rgb(204,232,255)];
}
</style>
