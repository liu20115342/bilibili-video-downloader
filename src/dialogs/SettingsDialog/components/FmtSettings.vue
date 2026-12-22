<script setup lang="tsx">
import { computed, ref } from 'vue'
import { useStore } from '../../../store.ts'
import { NA, NConfigProvider, NInput, NPopover, NTooltip } from 'naive-ui'
import { getAudioOutputExtension, inferDownloadMode } from '../../../downloadMode.ts'

const store = useStore()

const dirFmt = ref<string>(store.config?.dir_fmt ?? '')
const dirFmtForPart = ref<string>(store.config?.dir_fmt_for_part ?? '')
const timeFmt = ref<string>(store.config?.time_fmt ?? '')

function cleanupEmptyPlaceholders(value: string): string {
  return value
    .replace(/\s{2,}/g, ' ')
    .replace(/\s*[-_/|]\s*[-_/|]\s*/g, ' ')
    .replace(/^[\s\-_/|]+|[\s\-_/|]+$/g, '')
    .trim()
}

function formatPreviewPath(fmt: string, vars: Record<string, string>): string[] {
  return fmt
    .split('/')
    .map((part) => {
      let formatted = part
      for (const [key, value] of Object.entries(vars)) {
        formatted = formatted.split(`{${key}}`).join(value)
        formatted = formatted.replace(new RegExp(`\\{${key}:[^}]+\\}`, 'g'), value)
      }
      return cleanupEmptyPlaceholders(formatted)
    })
    .filter((part) => part !== '')
}

const audioOnlyPreview = computed(() => {
  const format = store.config?.audio_output_format ?? 'Mp3'
  const ext = getAudioOutputExtension(format)
  const vars = {
    collection_title: 'galgame纯音乐',
    episode_title: '【galgame纯音乐】 夜の向日葵',
    video_quality: '',
    codec_type: '',
    audio_quality: '192K',
    episode_order: '1',
    part_order: '1',
    part_title: '',
    aid: '2',
    bvid: 'BV1eg411A7qd',
    cid: '62131',
    ep_id: '',
    duration: '245',
    up_name: '示例UP',
    up_uid: '1',
    task_id: 'audio-preview',
    episode_type: 'Normal',
  }
  const parts = formatPreviewPath(dirFmt.value || '{collection_title}/{episode_title}', vars)
  if (parts.length === 0) {
    return `【galgame纯音乐】 夜の向日葵.${ext}`
  }
  const filename = `${parts[parts.length - 1]}.${ext}`
  return [...parts.slice(0, -1), filename].join('/')
})

const audioOnlyPartPreview = computed(() => {
  const format = store.config?.audio_output_format ?? 'Mp3'
  const ext = getAudioOutputExtension(format)
  const vars = {
    collection_title: '动画、游戏专辑',
    episode_title: '【高音质】樱之诗OST',
    video_quality: '',
    codec_type: '',
    audio_quality: '192K',
    episode_order: '1',
    part_order: '30',
    part_title: '30.夢の歩みを見上げて',
    aid: '1',
    bvid: 'BV1NMaXecEsv',
    cid: '1',
    ep_id: '',
    duration: '245',
    up_name: '示例UP',
    up_uid: '1',
    task_id: 'audio-preview-part',
    episode_type: 'Normal',
  }
  const parts = formatPreviewPath(
    dirFmtForPart.value || '{collection_title}/{episode_title}/{episode_title}-P{part_order} {part_title}',
    vars,
  )
  if (parts.length === 0) {
    return `【高音质】樱之诗OST-P30 30.夢の歩みを見上げて.${ext}`
  }
  const filename = `${parts[parts.length - 1]}.${ext}`
  return [...parts.slice(0, -1), filename].join('/')
})

const showAudioPreview = computed(() => {
  if (store.config === undefined) {
    return true
  }
  return (
    inferDownloadMode(store.config.download_mode, store.config.download_video, store.config.download_audio) !==
    'VideoOnly'
  )
})

function AvailableFmtFields() {
  return (
    <>
      <div>
        可以用斜杠
        <span class="rounded bg-gray-500 px-1 select-all text-white">/</span>
        来分隔目录层级
      </div>
      <div class="text-blue">注意：最后一个层级是下载内容的文件名</div>
      <div class="font-semibold mt-2">
        <span>可用字段：</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">task_id</span>
        <span class="ml-2">下载任务ID</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">episode_type</span>
        <span class="ml-2">视频类型(Normal / Bangumi / Cheese)</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">aid</span>
        <span class="ml-2">av号</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">bvid</span>
        <span class="ml-2">bv号</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">cid</span>
        <span class="ml-2">cid</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">ep_id</span>
        <span class="ml-2">番剧/课程的章节号</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">duration</span>
        <span class="ml-2">视频时长，单位为秒</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">pub_ts</span>
        <span class="ml-2">视频发布的时间</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">collection_title</span>
        <span class="ml-2">
          合集名称，
          <span class="text-blue">对于单独(没有合集)的视频，合集名称就是视频名称</span>
        </span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">episode_title</span>
        <span class="ml-2">视频名称</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">episode_order</span>
        <span class="ml-2">在合集里的序号(从1起)，</span>
        <NPopover placement="top" trigger="hover">
          {{
            trigger: () => <span class="text-blue">支持补齐</span>,
            default: () => (
              <div class="text-xs">
                <span>示例：</span>
                <span class="rounded bg-gray-300 px-1 select-all font-mono">{'{episode_order:0>4}'}</span>
                <span>表示用0补齐4位，</span>
                <span class="mr-2">例如 13 &rarr; 0013</span>
              </div>
            ),
          }}
        </NPopover>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">part_title</span>
        <span class="ml-2">分P名称</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">part_order</span>
        <span class="ml-2">分P序号，</span>
        <NPopover placement="top" trigger="hover">
          {{
            trigger: () => <span class="text-blue">支持补齐</span>,
            default: () => (
              <div class="text-xs">
                <span>示例：</span>
                <span class="rounded bg-gray-300 px-1 select-all font-mono">{'{part_order:0>4}'}</span>
                <span>表示用0补齐4位，</span>
                <span class="mr-2">例如 13 &rarr; 0013</span>
              </div>
            ),
          }}
        </NPopover>
      </div>

      <div>
        <span class="rounded bg-gray-500 px-1 select-all">up_name</span>
        <span class="ml-2">up昵称</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">up_uid</span>
        <span class="ml-2">up的uid</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">create_ts</span>
        <span class="ml-2">下载任务创建的时间</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">video_quality</span>
        <span class="ml-2">画质(Unknown / 1080P / 1080P60 / AiRepair / 4K / Dolby ...)</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">codec_type</span>
        <span class="ml-2">编码(Unknown / AVC / HEVC / AV1 / Audio)</span>
      </div>
      <div>
        <span class="rounded bg-gray-500 px-1 select-all">audio_quality</span>
        <span class="ml-2">音质(Unknown / 64K / 132K / 192K / Dolby / HiRes)</span>
      </div>
    </>
  )
}
</script>

<template>
  <div v-if="store.config !== undefined" class="flex flex-col">
    <n-config-provider
      :theme-overrides="{ Scrollbar: { color: 'rgba(255, 255, 255, 0.25)', colorHover: 'rgba(255, 255, 255, 0.3)' } }">
      <div class="font-bold">目录格式</div>
      <n-tooltip placement="top" trigger="hover" class="w-68vw max-h-35vh" :scrollable="true">
        <div>目录的命名格式，只作用于没分P的视频</div>
        <available-fmt-fields />
        <div class="font-semibold mt-2">例如格式</div>
        <div class="bg-gray-200 rounded-md p-1 text-black w-fit">{collection_title}/{episode_title}</div>
        <div class="font-semibold">
          <span>下载</span>
          <span class="text-blue mx-0.5">BV1eg411A7qd</span>
          <span>会产生一个文件夹</span>
        </div>
        <div class="bg-gray-200 rounded-md px-1 w-fit text-black">galgame纯音乐</div>
        <div class="font-semibold">文件夹内下载内容的文件名为</div>
        <div class="bg-gray-200 rounded-md px-1 w-fit text-black">【galgame纯音乐】 夜の向日葵</div>
        <template #trigger>
          <n-input
            v-model:value="dirFmt"
            size="small"
            @blur="store.config.dir_fmt = dirFmt"
            @keydown.enter="store.config.dir_fmt = dirFmt" />
        </template>
      </n-tooltip>

      <div class="mt-2 font-bold">目录格式(分P)</div>
      <n-tooltip placement="top" trigger="hover" class="w-68vw max-h-45vh" :scrollable="true">
        <div>有分P的视频用这个格式，而不是上面那个</div>
        <available-fmt-fields />
        <div class="font-semibold mt-2">例如格式</div>
        <div class="bg-gray-200 rounded-md p-1 text-black w-fit">
          {collection_title}/{episode_title}/{episode_title}-P{part_order} {part_title}
        </div>
        <div class="font-semibold">
          <span>下载</span>
          <span class="text-blue mx-0.5">BV1NMaXecEsv</span>
          <span>的</span>
          <span class="text-blue mx-0.5">P30</span>
          <span>会创建</span>
        </div>
        <div class="flex flex-col gap-1 text-black">
          <div class="bg-gray-200 rounded-md px-1 w-fit">动画、游戏专辑</div>
          <div class="bg-gray-200 rounded-md px-1 w-fit">【高音质】樱之诗OST</div>
        </div>
        <div class="font-semibold">两层文件夹，里面的下载内容的文件名为</div>
        <div class="bg-gray-200 rounded-md px-1 w-fit text-black">【高音质】樱之诗OST-P30 30.夢の歩みを見上げて</div>
        <template #trigger>
          <n-input
            v-model:value="dirFmtForPart"
            size="small"
            @blur="store.config.dir_fmt_for_part = dirFmtForPart"
            @keydown.enter="store.config.dir_fmt_for_part = dirFmtForPart" />
        </template>
      </n-tooltip>

      <div v-if="showAudioPreview" class="mt-2">
        <div class="font-bold">仅音频示例</div>
        <div class="text-gray text-12px">仅音频任务会把 Unknown 的画质/编码留空，并清理多余连接符</div>
        <div class="bg-gray-200 rounded-md px-1 w-fit text-black mt-1">{{ audioOnlyPreview }}</div>
        <div class="bg-gray-200 rounded-md px-1 w-fit text-black mt-1">{{ audioOnlyPartPreview }}</div>
      </div>

      <div class="mt-2 font-bold">时间格式</div>
      <n-tooltip placement="top" trigger="hover">
        <div>
          影响字段
          <span class="rounded bg-gray-500 px-1 select-all">pub_ts</span>
          和
          <span class="rounded bg-gray-500 px-1 select-all">created_ts</span>
          的格式
        </div>
        <div>
          详细用法请看
          <n-a href="https://docs.rs/chrono/latest/chrono/format/strftime/index.html" target="_blank">
            https://docs.rs/chrono/latest/chrono/format/strftime/index.html
          </n-a>
        </div>
        <template #trigger>
          <n-input
            v-model:value="timeFmt"
            size="small"
            @blur="store.config.time_fmt = timeFmt"
            @keydown.enter="store.config.time_fmt = timeFmt" />
        </template>
      </n-tooltip>
    </n-config-provider>
  </div>
</template>
