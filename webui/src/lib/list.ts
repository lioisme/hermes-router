/**
 * 列表行级更新工具(ZENITH_V1 D1)。
 *
 * 实体列表服务端契约 = `ORDER BY <名称列> COLLATE NOCASE, id`(宪法 R8);
 * 创建/改名后的行级就地更新需按同一口径客户端定序,避免 prepend 破坏
 * 名称序。patch/remove 不涉及排序,直接用 useAsyncData 的原位替换。
 */

type WithId = { id: number | string }

/** 名称序比较(COLLATE NOCASE ≈ 大小写折叠;id 决胜,与服务端序一致)。 */
function nameCompare<T extends WithId>(
  a: T,
  b: T,
  nameKey: (row: T) => string,
): number {
  const an = nameKey(a).toLowerCase()
  const bn = nameKey(b).toLowerCase()
  if (an !== bn) return an < bn ? -1 : 1
  return (a.id as number) - (b.id as number)
}

/**
 * 按名称序插入快照,返回新数组(非变异)。创建行就地入列的统一入口;
 * `nameKey` 取该实体的名称字段(slug/name/label/username)。
 */
export function insertSorted<T extends WithId>(
  list: readonly T[],
  snapshot: T,
  nameKey: (row: T) => string,
): T[] {
  const next = [...list, snapshot]
  return next.sort((a, b) => nameCompare(a, b, nameKey))
}

/**
 * PINNACLE_V1 D5·V3:删行后「当前页删空且非首页 → 需回退一页」判定单源。
 * 调用方:`if (needsBackpage(rows.length, page.value)) { page.value -= 1; reload() }`
 * (回退属导航语义,不属 ZENITH D1 禁整表重取范畴;UsersPage 单删既有形态收编)。
 */
export function needsBackpage(rowsLen: number, page: number): boolean {
  return rowsLen === 0 && page > 1
}

/**
 * PINNACLE_V1 D5·V4:名称可变实体行级改名后就地重插 —— patch 原位替换会停留
 * 旧名称序位置(服务端序 = R8),改名成功统一走「摘除 + 名称序重插」。
 * `nameOf` 与列表加载排序键一致;对象根场景由调用方先解包(如 row.user)。
 */
export function replaceInSortedList<T extends WithId>(
  rows: T[],
  updated: T,
  nameOf: (row: T) => string,
): T[] {
  return insertSorted(
    rows.filter(r => r.id !== updated.id),
    updated,
    nameOf,
  )
}

/**
 * CAESIUM_V1 D10(业主要求⑩ · 不变量 V53):列表每页条数的**选项与域**单源。
 *
 * 上界与服务端出厂 `page_size_max`(缺省 100,`db/settings.rs::clamp_page_size`)
 * 同值 ⇒ 选项集恒在 clamp 域内,前端不需要第二条数字;而「偏好」本身是纯前端资产
 * (与主题/语言同库同键 `UI 偏好键(单源见 lib/storage.ts)`),零后端往返。
 */
export const PAGE_SIZE_OPTIONS = [10, 20, 50, 100]
export const PAGE_SIZE_DEFAULT = 20
export const MAX_PAGE_SIZE = 100

/**
 * 搜索防抖唯一时长(STACK_V1 HS-08):四个列表页此前各写一份 `300`,
 * 且各自手搓 `clearTimeout + setTimeout` —— 手搓那份**不在卸载时停表**,
 * 离开页面后仍会打一次 `reload()`。现一律 `useTimeoutFn(fn, SEARCH_DEBOUNCE_MS)`,
 * 停表由作用域承担,时长只剩这一枚。
 */
export const SEARCH_DEBOUNCE_MS = 300

/** 回读持久化偏好时的归一:非选项值一律回落缺省 ⇒ 手改 localStorage 不产生野值。 */
export function normalizePageSize(value: unknown): number {
  const n = Number(value)
  return PAGE_SIZE_OPTIONS.includes(n) ? n : PAGE_SIZE_DEFAULT
}
