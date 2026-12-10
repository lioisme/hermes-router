import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { STORAGE_KEYS } from '@/lib/storage'

/**
 * STACK_V1 DM-02:主题轨的唯一实现 = `@vueuse/core` `useColorMode`。
 * 本 spec 判的是**边界翻译**与**存储落点**,不是复述库行为:
 *  ① 界面词汇 `system` ⇔ 存储词汇 `auto` 只在 store 一处翻,翻两次必失配;
 *  ② 档位落**独立单值键**(旧形态嵌在 UI 偏好 JSON 里 ⇒ 官方跨标签页同步按
 *     `e.key` 过滤,嵌着就永远匹配不上);
 *  ③ `<html>` 上挂的是**解析后**的二档类(`.light`/`.dark`),DM-01 的
 *     `html.light{color-scheme:light}` 因此才有主语。
 *
 * `useColorMode` 在模块装载期建立(与旧 `applyTheme` 同位),故每例前
 * `resetModules` + 动态 import 取新鲜 store。
 */
async function freshUi() {
  vi.resetModules()
  setActivePinia(createPinia())
  const { useUiStore } = await import('../ui')
  return useUiStore()
}

describe('ui store 主题轨(useColorMode 单源)', () => {
  beforeEach(() => localStorage.clear())

  it('system ⇔ auto 只翻一次,且落独立键与解析后的类', async () => {
    const ui = await freshUi()
    ui.setTheme('dark')
    await nextTick()
    expect(ui.theme).toBe('dark')
    expect(localStorage.getItem(STORAGE_KEYS.theme)).toBe('dark')
    expect(document.documentElement.classList.contains('dark')).toBe(true)

    ui.setTheme('system')
    await nextTick()
    expect(ui.theme).toBe('system')
    expect(localStorage.getItem(STORAGE_KEYS.theme)).toBe('auto')
    // jsdom 的 prefers-color-scheme 恒非 dark ⇒ system 解析为 light(亮档确有类)
    expect(document.documentElement.classList.contains('light')).toBe(true)
    expect(document.documentElement.classList.contains('dark')).toBe(false)
  })

  it('旧嵌在 JSON 里的偏好被一次性接管(升级不丢档)', async () => {
    localStorage.setItem(STORAGE_KEYS.ui, JSON.stringify({ theme: 'dark', lang: 'ja' }))
    const ui = await freshUi()
    expect(ui.theme).toBe('dark')
    expect(localStorage.getItem(STORAGE_KEYS.theme)).toBe('dark')
  })

  it('主题写不再污染 UI 偏好 JSON(其余偏好位原样保留)', async () => {
    localStorage.setItem(STORAGE_KEYS.ui, JSON.stringify({ lang: 'ko', pageSize: 50 }))
    const ui = await freshUi()
    ui.setTheme('light')
    await nextTick()
    const blob = JSON.parse(localStorage.getItem(STORAGE_KEYS.ui) ?? '{}') as Record<string, unknown>
    expect(blob.lang).toBe('ko')
    expect(blob.pageSize).toBe(50)
    expect('theme' in blob).toBe(false)
  })
})
