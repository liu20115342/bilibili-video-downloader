import { defineStore } from 'pinia'
import { nextTick, ref, computed, readonly } from 'vue'
import { commands, Config, DownloadMode, UserInfo } from './bindings.ts'
import { CurrentNavName } from './AppContent.vue'
import type { ProgressData } from './panes/DownloadPane/DownloadPane.vue'
import { applyDownloadMode, normalizeConfig } from './downloadMode.ts'

export const useStore = defineStore('store', () => {
  const config = ref<Config>()
  const userInfo = ref<UserInfo>()
  const currentNavName = ref<CurrentNavName>('search')
  const downloadSpeed = ref<string>('')
  const configSaveSilent = ref<boolean>(false)

  const { progresses, updateProgresses } = useProgresses()
  const uncompletedProgressesCount = computed<number>(() => {
    return Array.from(progresses.value.values()).filter(({ state }) => state !== 'Completed').length
  })

  async function saveConfig(): Promise<boolean> {
    if (config.value === undefined) {
      return false
    }

    const result = await commands.saveConfig(config.value)
    if (result.status === 'error') {
      console.error(result.error)
      return false
    }
    return true
  }

  function beginSilentConfigSave() {
    configSaveSilent.value = true
  }

  async function endSilentConfigSave() {
    await nextTick()
    configSaveSilent.value = false
  }

  async function saveConfigSilently(): Promise<boolean> {
    beginSilentConfigSave()
    try {
      return await saveConfig()
    } finally {
      await endSilentConfigSave()
    }
  }

  function setConfig(nextConfig: Config) {
    config.value = normalizeConfig(nextConfig)
  }

  async function setDownloadMode(mode: DownloadMode, silent = true): Promise<boolean> {
    if (config.value === undefined) {
      return false
    }
    if (silent) {
      beginSilentConfigSave()
    }
    try {
      applyDownloadMode(config.value, mode)
      return await saveConfig()
    } finally {
      if (silent) {
        await endSilentConfigSave()
      }
    }
  }

  return {
    config,
    currentNavName,
    userInfo,
    progresses,
    updateProgresses,
    uncompletedProgressesCount,
    downloadSpeed,
    configSaveSilent,
    saveConfig,
    saveConfigSilently,
    beginSilentConfigSave,
    endSilentConfigSave,
    setConfig,
    setDownloadMode,
  }
})

function useProgresses() {
  // 内部的高频更新状态
  const _progresses = new Map<string, ProgressData>()
  // 对外暴露的响应式状态
  const progresses = ref<Map<string, ProgressData>>(new Map())

  // 用于确保在同一渲染帧内只安排一次UI更新
  let isUpdateScheduled = false

  // 将 `_progresses` 的内容更新到 `progresses` 中，并触发重新渲染
  const updateProgressesOnFrame = () => {
    const newProgressesMap = new Map<string, ProgressData>()

    for (const [key, value] of _progresses.entries()) {
      const progressData = progresses.value.get(key)

      if (progressData !== undefined) {
        Object.assign(progressData, value)
        newProgressesMap.set(key, progressData)
      } else {
        newProgressesMap.set(key, { ...value })
      }
    }
    progresses.value = newProgressesMap

    isUpdateScheduled = false
  }

  const updateProgresses = (updateFn: (progresses: Map<string, ProgressData>) => void) => {
    // 使用传入的更新函数来修改 `_progresses`
    updateFn(_progresses)

    if (!isUpdateScheduled) {
      // 如果没有安排过UI更新，则安排一次
      isUpdateScheduled = true
      // 使用 `requestAnimationFrame` 调度 UI 更新
      requestAnimationFrame(updateProgressesOnFrame)
    }
  }

  return { progresses: readonly(progresses), updateProgresses }
}
