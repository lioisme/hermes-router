/**
 * NEXUS_V1 D1:写响应快照工具单源。
 *
 * TY-03 后「在若干候选键里猜信封」的那枚助手已整链删除(门禁 TY-03a 盯防回潮)——
 * 单实体写响应的形状由 `api/types.ts` 的 `*Envelope` 与后端 `{ <entity>: dto }`
 * 契约两侧钉死,键名不再运行时探测。此处只留布尔归一与合并原语
 * (reka-ui Switch 严格全等布尔)。
 */

export function toBool(v: number | boolean | undefined | null): boolean {
  if (typeof v === 'boolean') return v
  if (v == null) return false
  return v !== 0
}

const DEFAULT_BOOL_KEYS = ['is_active', 'is_enabled'] as const

/** map 形态快照(列表行)统一 toBool */
export function normalizeRowBools<T extends Record<string, unknown>>(
  rows: T[],
  boolKeys: readonly string[] = DEFAULT_BOOL_KEYS,
): T[] {
  return rows.map((row) => {
    const out: Record<string, unknown> = { ...row }
    for (const b of boolKeys) {
      if (b in out) out[b] = toBool(out[b] as number | boolean | undefined | null)
    }
    return out as T
  })
}

/**
 * 行级开关成功后的合并原语:Switch 绑定字段以**请求意图**为准
 * (2xx 已确认服务端接受),其余键仍以服务端快照优先。
 * 非乐观更新 —— 仅在写成功后调用。
 */
export function mergeToggleSnapshot<I>(
  row: I,
  field: 'is_active' | 'is_enabled',
  next: boolean,
  server?: Partial<I> | null,
): I {
  return {
    ...(row as object),
    ...(server as object | null),
    [field]: next,
  } as I
}
