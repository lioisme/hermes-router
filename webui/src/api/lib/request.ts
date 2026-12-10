import { normalizeRowBools } from './snapshot'
import type { CallLogDto, Paged, UsageDirection } from '../types'

/**
 * STACK_V1 SD-01:SDK 请求腿的共用小工具(自 `api/index.ts` 拆出)。
 * 它们曾是门面私有的模块级函数;拆资源域后必须有一处公共落点,
 * 否则每个资源模块各抄一份 `qs` = 第二份序列化真相(空值剔除规则会漂移)。
 */

/**
 * 查询串序列化:空值(undefined/null/'')与 NaN 一律剔除。
 *
 * IRIDIUM D1(V45):入参改 `object` 而非逐键白名单类型 —— 旧形态下「新增一个筛选参数」
 * 必须同时改类型与 `qs({...})` 清单两处,漏第二处即**静默丢参**(账单「今天」空列表根因;
 * TS 对展开进字面量不报 excess-property)。整份透传后,类型即契约、无第二份清单可漏。
 */
export function qs(params: object): string {
  const search = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null || value === '') continue
    if (typeof value === 'number' && Number.isNaN(value)) continue
    search.set(key, String(value))
  }
  const s = search.toString()
  return s ? `?${s}` : ''
}

/** 列表行布尔归一(NEXUS_V1 D1;reka-ui Switch 严格全等布尔) */
export function boolRows<T>(rows: T[]): T[] {
  return normalizeRowBools(rows as unknown as Array<Record<string, unknown>>) as T[]
}

/**
 * 单实体写快照的布尔归一 —— 与 `boolRows` 同一实现、同一轨(TY-03 起写响应
 * 只经信封取本体,不再顺带做布尔归一,故此处补一枚同族单行版)。
 */
export function boolRow<T>(row: T): T {
  const [only] = boolRows([row])
  // 单行进单行出 ⇒ 越界只在类型层存在(noUncheckedIndexedAccess);兜到原行是恒等分支
  return only ?? row
}

// APOGEE_V1 D2.3:双信封(`data` vs `logs`)物理退役 —— 后端两轨统一
// `{object:"list", data, total, page, page_size}`,消费面单形(AP14 守护后端不回归旧信封键)。
export interface LogEnvelope {
  data: CallLogDto[]
  total: number
  page: number
  page_size: number
  /** FERRUM_V1 D8:本次查询的方向回显(consumed/produced/all)。 */
  direction?: UsageDirection
}

export function toPaged(env: LogEnvelope): Paged<CallLogDto> {
  return { items: env.data, total: env.total, page: env.page, pageSize: env.page_size }
}
