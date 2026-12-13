/**
 * Web Storage 键单源(HORIZON_V1 D5;REQ-03「常量不复述」):
 * `hermes-router:` 为技术命名空间(与品牌解耦,AGENTS 口径),键名只在本文件出现一次。
 * access/refresh 键同时被 e2e 引导器导出 storage state 消费(playwright.config),
 * 改名 = 三处(webui/引导器/e2e .state)联动。
 */
export const STORAGE_KEYS = {
  /** JWT access token(localStorage) */
  access: 'hermes-router:access',
  /** JWT refresh token(localStorage = 记住我;sessionStorage = 会话级) */
  refresh: 'hermes-router:refresh',
  /** JWT refresh token 的会话级副本键(非记住我档,http.ts 双轨回退) */
  refreshSession: 'hermes-router:refresh-session',
  /** UI 偏好(每页条数 / 侧栏两态 / 首帧角色快照)。
   *  IRIDIUM D15:侧栏展开偏好已随「展开侧栏」功能退役;
   *  STACK_V1 DM-02:`theme` 拆到独立单值键(见下);
   *  STACK_V1 DM-03:`lang` 同样拆到独立单值键 ⇒ 首帧内联腿只读单值行,
   *  不再解析本 JSON(旧形态「内联读 .theme / store 读四个偏好」= 两份解析实现)。 */
  ui: 'hermes-router:ui',
  /**
   * 界面语种(STACK_V1 DM-03/HY-01):**独立单值键**(值 = `Lang` 裸串)。
   * 首帧内联腿与运行期读同一行 ⇒ `<html lang>` 在 paint 前就是用户语种,
   * 不再「先挂 zh-CN 再由 locales 覆写」。
   */
  lang: 'hermes-router:lang',
  /**
   * 主题档位(DM-02,`useColorMode` 的 `storageKey`):**独立单值键**而非 JSON 字段 ——
   * 官方跨标签页同步靠 `window.storage` 事件按 `e.key` 过滤,嵌在 JSON 里就永远
   * 匹配不上(DM-05);首帧内联腿也因此只读一行(DM-03 的第一条出路)。
   * 值域 = `light` / `dark` / `auto`(vueuse 词汇;界面侧的 `system` 在 store 边界翻译)。
   */
  theme: 'hermes-router:theme',
  /** Token 数量单位制式(`en` = K/M/B/T,`zh` = 千/万/亿/万亿;纯前端偏好) */
  tokenUnits: 'hermes-router:token-units',
  /** OAuth 流程进行中的 provider(登录页 → 回调页接力) */
  oauthPendingProvider: 'hermes-router:oauth:provider',
  /**
   * 品牌名缓存(OBSIDIAN_V2 要求⑥):首帧标题与侧栏用「上一次服务端真值」渲染,
   * 取代旧形态的代码字面量兜底(那是业主所见「刷新闪出初始名称」的源头)。
   * 值为 `{name, at}` JSON;`at` 用于陈旧判定(管理员改名后 60s TTL 总线会覆盖)。
   */
  brand: 'hermes-router:brand',
  /**
   * Popup activities dismissed locally: `activity.code → business-day expiry`.
   * Only affects the dock; `/rewards` still shows every popup activity.
   */
  dismissedActivities: 'hermes-router:rewards:dismissed-activities',
} as const

/** 旧命名空间只在新值落盘后删除；现有新值优先，存储不可用时保留旧值。 */
export function migrateStorageNamespace(keys: readonly string[], storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>): void {
  for (const key of keys) {
    const legacy = 'token' + 'rust:' + key.slice(key.indexOf(':') + 1)
    try {
      const previous = storage.getItem(legacy)
      if (previous === null)
        continue
      if (storage.getItem(key) === null) {
        storage.setItem(key, previous)
        if (storage.getItem(key) !== previous)
          continue
      }
      storage.removeItem(legacy)
    }
    catch { /* 写入失败时旧值仍可供下一次迁移。 */ }
  }
}

for (const name of ['localStorage', 'sessionStorage'] as const) {
  try {
    const store = (globalThis as typeof globalThis & { localStorage?: Storage, sessionStorage?: Storage })[name]
    if (store)
      migrateStorageNamespace(Object.values(STORAGE_KEYS), store)
  }
  catch { /* 构建环境无 Web Storage；无痕模式也可能拒绝访问。 */ }
}

// ── STACK_V1 HS-08:Web Storage 的**唯一触碰位**──────────────────────────────
// 收口的不是键名(键名早已单源),而是**策略**:隐私模式 / Safari 无痕下 `setItem`
// 会抛 QuotaExceededError,旧形态五处直用里有三处没包 try/catch ⇒ 管理员改一次主题
// 就能把设置页整个点不动(异常从 store 冒到点击处理器)。异常吞掉是刻意的:偏好写不进
// 去 = 刷新后回落缺省,不是功能故障;把它做成一处,新调用点不必每处再想一遍。

/** 读单值;不可读(无键 / 存储不可用)一律 null。 */
export function localGet(key: string): string | null {
  try {
    return localStorage.getItem(key)
  }
  catch {
    return null
  }
}

/**
 * 写单值;**返回是否真落盘**。写不进时返回 `false` 且**不抛** —— HS-08 的策略不变
 * (偏好写不进 = 刷新后回落缺省,不该升级成异常把设置页点不动)。
 *
 * 返回值是 NIOBIUM_V1 D3/V120 加的:「静默」不等于「无痕」。本站侧栏缺省档恰好
 * = 完全折叠 ⇒ 写失败与「用户从没设过」在界面上同形,正是业主所报「刷新就丢」,
 * 而运维侧原本零证据。留痕位 = `diagnostics::notePreferenceWriteFailure`,由**调用侧**
 * 拿这个 `false` 去敲 —— 本模块必须零依赖(`vite.config.ts:6` 构建期 import 本文件的
 * `STORAGE_KEYS`,而 diagnostics 吃 `document`/`navigator` 且不在 tsconfig.node 清单里,
 * 依赖倒不过去),这是刻意的形状,不是遗漏。
 */
export function localSet(key: string, value: string): boolean {
  try {
    localStorage.setItem(key, value)
    return true
  }
  catch {
    return false
  }
}

/** 清单值。 */
export function localRemove(key: string): void {
  try {
    localStorage.removeItem(key)
  }
  catch { /* 同上 */ }
}

/**
 * 「记住我」双轨写:目标侧写、另一侧清。
 * 两侧同键名残留会让退出登录后旧会话凭据被另一条腿读回(HARDEN_V1 的修复形态,
 * 此前只住在 `api/http.ts` 的私有函数里,现搬进唯一触碰位)。
 */
export function putIntoRemembered(key: string, value: string, remember: boolean): void {
  try {
    const write = remember ? localStorage : sessionStorage
    const other = remember ? sessionStorage : localStorage
    write.setItem(key, value)
    other.removeItem(key)
  }
  catch { /* 同上 */ }
}

/** 双轨回退读:非记住我档的凭据只落在 sessionStorage,单侧读会永远读不到。 */
export function getFromEither(key: string): string | null {
  try {
    return localStorage.getItem(key) ?? sessionStorage.getItem(key)
  }
  catch {
    return null
  }
}

/** 双轨清(登出路径:一侧没清干净就是会话残留)。 */
export function removeFromBoth(key: string): void {
  try {
    localStorage.removeItem(key)
    sessionStorage.removeItem(key)
  }
  catch { /* 同上 */ }
}
