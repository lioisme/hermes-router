import { useColorMode } from '@vueuse/core'
import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import { notePreferenceWriteFailure } from '@/lib/diagnostics'
import { normalizePageSize } from '@/lib/list'
import { STORAGE_KEYS, localGet, localSet } from '@/lib/storage'

export type ThemeMode = 'light' | 'dark' | 'system'

/**
 * STACK_V1 PS-02:本域 = **纯本机偏好**(客户端事实),零网络、零服务端字段。
 *
 * 旧形态把公开配置快照与品牌位(服务端只读事实)一起塞进 `useUiStore` ⇒ 两种性质
 * 共用一条装载链,读代码时分不清哪一位归谁写(偏好 = 本机写、快照 = 服务端写)。
 * 现按性质三拆:
 * - 偏好 = 本文件(`ui.theme` / `ui.listPageSize` / 侧栏两态 / 首帧角色快照);
 * - 公开配置快照 = `stores/public-config.ts`(`config.verification` 等派生面);
 * - 品牌名与品牌色覆写 = `stores/brand.ts`(`brand.brandName`)。
 * 消费者按**所读事实的性质**选域,而不是「反正在 ui 里」。
 */

/**
 * CAESIUM_V1 纯前端偏好面(不变量 V53/V55):全部落 lib/storage.ts 登记的 UI 偏好单键,
 * 与 `theme` 同读同写(`writePrefs` 是 patch-merge,互不覆盖)。
 * - `pageSize`:列表每页条数(要求⑩「和主题一样是纯前端的功能」);
 * - `sidebarOpen` / `sidebarIcons`:侧栏折叠态与折叠形态(要求⑭);
 * - `isAdmin`:上一次会话的角色快照,仅供**首帧**导航条目定形(要求⑧/V50),
 *   权限判定一律走服务端(路由守卫读 `session.isAdmin`,不看本快照)。
 */
interface UiPrefs {
  theme?: ThemeMode
  pageSize?: number
  sidebarOpen?: boolean
  sidebarIcons?: boolean
  isAdmin?: boolean
}

function readPrefs(): UiPrefs {
  try {
    const raw = localGet(STORAGE_KEYS.ui)
    return raw ? (JSON.parse(raw) as UiPrefs) : {}
  }
  catch {
    return {}
  }
}

function writePrefs(patch: UiPrefs) {
  let landed: boolean
  try {
    const merged = { ...readPrefs(), ...patch }
    landed = localSet(STORAGE_KEYS.ui, JSON.stringify(merged))
  }
  catch {
    landed = false
  }
  // V120(NIOBIUM D3):静默回落缺省是策略,无痕是缺陷。侧栏缺省 = 完全折叠,
  // 写不进与「从没设过」同形 ⇒ 必须由这条腿留下可回发现场。
  if (!landed)
    notePreferenceWriteFailure(STORAGE_KEYS.ui)
}

/**
 * 主题挂类唯一实现 = `@vueuse/core` `useColorMode`(STACK_V1 DM-02)。
 *
 * 旧形态自研了三件官方已有的事:系统偏好判定、手写挂类、偏好变更监听
 * (且**从不解绑**)。`useColorMode` 一次性给全:
 * `emitAuto:true` ⇒ 值域回到本站三档(`light|dark|auto`),而挂给 `<html>` 的类
 * **恒为解析后的二档**(源码 `watch(state, …)`)⇒ `.light` 也真的挂上,
 * DM-01 的 `html.light{color-scheme:light}` 才有主语;`storageKey` 走独立键
 * ⇒ `useStorage` 的 `listenToStorageChanges`(缺省开)顺带补上跨标签页同步(DM-05)。
 *
 * 值域映射:界面说 `system`,存储说 `auto`(官方词汇),边界只在 `theme` 一处翻。
 */
const colorMode = useColorMode<'light' | 'dark'>({
  attribute: 'class',
  emitAuto: true,
  storageKey: STORAGE_KEYS.theme,
  // 一次性迁移:旧偏好嵌在 UI 偏好 JSON 的 `theme` 字段里(V53 同读同写);
  // `system` 与「从未设过」同义 ⇒ 一律翻成官方的 `auto`。
  initialValue: () => {
    const legacy = readPrefs().theme
    return legacy === 'light' || legacy === 'dark' ? legacy : 'auto'
  },
})

export const useUiStore = defineStore('ui', () => {
  const prefs = readPrefs()
  /** 界面档位(`light|dark|system`)⇔ 引擎档位(`light|dark|auto`)的唯一翻译位。 */
  const theme = computed<ThemeMode>({
    get: (): ThemeMode => (colorMode.value === 'dark'
      ? 'dark'
      : colorMode.value === 'light' ? 'light' : 'system'),
    set: (v: ThemeMode) => { colorMode.value = v === 'system' ? 'auto' : v },
  })

  /* 与 `theme` 完全同型:装载即读、变更即写(patch-merge,各键互不覆盖),
     键名只出现在 `lib/storage.ts`(V53/V55)。 */
  /** 要求⑭:折叠态与折叠形态。FRANCIUM_V1 D6(令⑥):桌面缺省 = 可见图标轨道
   *  (可发现性;显式偏好 false 仍尊重 = 完全折叠 + inert)。 */
  const sidebarOpen = ref(prefs.sidebarOpen === true)
  const sidebarIcons = ref(prefs.sidebarIcons !== false)
  /** 要求⑩:每页条数(PagerBar 的选择写这里,全站表随动)。 */
  const listPageSize = ref(normalizePageSize(prefs.pageSize))
  /**
   * 要求⑧(V50):上一次会话的角色快照 —— **只**用于首帧导航条目定形。
   * 权限判定的唯一事实源仍是服务端(`session.isAdmin` 与后端 AdminContext);
   * 本位为 true 而实际非管理员的最坏后果 = 刷新后有一帧看得到管理条目,
   * 点进去由守卫与服务端各自拒绝。
   */
  const adminRoleHint = ref(prefs.isAdmin === true)
  watch(sidebarOpen, v => writePrefs({ sidebarOpen: v }))
  watch(sidebarIcons, v => writePrefs({ sidebarIcons: v }))
  watch(listPageSize, v => writePrefs({ pageSize: v }))

  /** 会话快照写点:`fetchMe` 成功即记真值,登出/探测失败即清位。 */
  function noteAdminRole(isAdmin: boolean) {
    adminRoleHint.value = isAdmin
    writePrefs({ isAdmin })
  }

  // 主题挂类与系统偏好跟随全由 `useColorMode` 承担(DM-02):
  // 它在 store 之外只此一处注册,监听随其作用域清理,不再手写 `matchMedia`。
  function setTheme(mode: ThemeMode) {
    theme.value = mode
  }

  return {
    theme,
    setTheme,
    sidebarOpen,
    sidebarIcons,
    listPageSize,
    adminRoleHint,
    noteAdminRole,
    // NEXUS_V1 D10:commandOpen/toggleCommand 随 ⌘K 面板退役
  }
})
