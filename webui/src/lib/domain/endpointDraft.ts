/**
 * ACTINIUM_V1 D5/D6:提供商配置表单的**接入点草稿**模型(纯函数,零 UI)。
 *
 * 为什么单独成模块(而不是住组件里):
 *  ① 三处消费(新建态 / 编辑态 / 单元测试)必须是同一套语义 —— 表单与判据不能
 *     各写一遍「什么叫重复地址 / 什么叫非法地址」;
 *  ② 与服务端契约同构:`ProviderEndpointInput`(提交) 与 `ProviderEndpoint`(读回)
 *     的差异只在这里做一次翻译;
 *  ③ 声明派生:新建态初值只吃 `driver.defaults`(ACTINIUM D2),本模块零策略字面量。
 */
import type {
  DriverDefaults,
  ProviderEndpoint,
  ProviderEndpointInput,
} from '@/api'

/** 一行接入点的表单态(`key` 只用于 v-for 稳定渲染,不落库)。 */
export interface EndpointDraft {
  key: string
  base_url: string
  protocols: string[]
  is_active: boolean
  /** 驱动声明种入行(PROTACTINIUM D2:纯溯源标注,零行为分叉) */
  built_in: boolean
  /** 首选行(声明派生;仅呈现,顺序真源 = 数组序) */
  preferred: boolean
  /** PROTACTINIUM D4:服务端行 id(已保存行才有;探测定位用,提交不携带) */
  id?: number
}

let seq = 0

/** 稳定的行 key(与内容无关;提交时不参与)。 */
function nextKey(): string {
  seq += 1
  return `ep-${seq}`
}

/** 空行(手动添加)。 */
export function emptyDraft(): EndpointDraft {
  return {
    key: nextKey(),
    base_url: '',
    protocols: [],
    is_active: true,
    built_in: false,
    preferred: false,
    // 与读回态(已保存行)形状逐键相等(providerForm 形状保证;未保存 = undefined)
    id: undefined,
  }
}

/**
 * 读回态 → 草稿(编辑态水合;顺序 = 服务端优先级序)。
 *
 * `preferred` 与新建态同规则派生 = **首个启用行**(快照来源),否则同一实例在
 * 「新建」与「编辑」两种形态下会少一枚首选徽标 = 结构不一致(令③「一模一样」)。
 */
export function draftsFromEndpoints(endpoints: readonly ProviderEndpoint[]): EndpointDraft[] {
  const preferred = endpoints.find(e => e.is_active)?.id
  return endpoints.map(e => ({
    key: nextKey(),
    base_url: e.base_url,
    protocols: [...e.protocols],
    is_active: e.is_active,
    built_in: e.built_in,
    preferred: e.id === preferred,
    id: e.id,
  }))
}

/**
 * 声明默认参数集 → 草稿(新建态初值;**唯一**来源)。
 * `accountKind` 有值时按声明的 `account_kind` 过滤(声明即规则,前端不发明)。
 */
export function draftsFromDefaults(
  defaults: DriverDefaults | undefined,
  accountKind?: string | null,
): EndpointDraft[] {
  const list = defaults?.endpoints ?? []
  const kind = (accountKind ?? '').trim()
  return list
    .filter(e => !e.account_kind || !kind || e.account_kind === kind)
    .map(e => ({
      key: nextKey(),
      base_url: e.url,
      protocols: [...e.protocols],
      is_active: e.enabled,
      built_in: true,
      preferred: e.preferred,
      // 与读回态(已保存行)形状逐键相等(providerForm 形状保证;声明默认 = 未保存)
      id: undefined,
    }))
}

/** 草稿 → 提交态(序 = 优先级序;空行被剔除,绝不提交半成品)。 */
export function toEndpointInputs(drafts: readonly EndpointDraft[]): ProviderEndpointInput[] {
  return drafts
    .filter(d => d.base_url.trim() !== '')
    .map(d => ({
      base_url: d.base_url.trim(),
      protocols: d.protocols.length > 0 ? [...d.protocols] : undefined,
      is_active: d.is_active,
    }))
}

/** 行级错误:`url` 非法 / `dup` 重复 / `last` 最后一条启用被停。 */
export type EndpointDraftError = 'url' | 'dup' | null

/** 绝对 http(s) 地址(与服务端 `validate_base_url` 同语义,尾斜杠无关)。 */
export function isAbsoluteHttpUrl(raw: string): boolean {
  const value = raw.trim()
  if (!/^https?:\/\//i.test(value)) return false
  try {
    const url = new URL(value)
    return url.host.length > 0
  }
  catch {
    return false
  }
}

/** 逐行校验(同一地址在本次提交里出现两次即 `dup`)。 */
export function draftErrors(drafts: readonly EndpointDraft[]): EndpointDraftError[] {
  const seen = new Map<string, number>()
  const normalized = drafts.map((d) => {
    const url = d.base_url.trim().replace(/\/+$/, '').toLowerCase()
    if (!url) return null
    seen.set(url, (seen.get(url) ?? 0) + 1)
    return url
  })
  return drafts.map((d, i) => {
    // 空行 = 用户正在录入/准备删除 ⇒ 不拦提交(提交时由 `toEndpointInputs` 剔除),
    // 否则「加一行还没填」就报错 = 拿校验当输入法用。
    if (d.base_url.trim() === '') return null
    const url = normalized[i]
    if (url && (seen.get(url) ?? 0) > 1) return 'dup'
    if (!isAbsoluteHttpUrl(d.base_url)) return 'url'
    return null
  })
}

/** 整表是否可提交(客户端先行;服务端仍 fail-closed 复验)。 */
export function draftFormError(drafts: readonly EndpointDraft[]): 'empty' | 'noActive' | null {
  const inputs = toEndpointInputs(drafts)
  if (inputs.length === 0) return 'empty'
  if (!inputs.some(i => i.is_active !== false)) return 'noActive'
  return null
}

/** 移动一行(from → to;越界返回原数组的副本)。 */
export function moveDraft(drafts: readonly EndpointDraft[], from: number, to: number): EndpointDraft[] {
  const next = [...drafts]
  if (from < 0 || from >= next.length || to < 0 || to >= next.length || from === to) return next
  const [item] = next.splice(from, 1)
  next.splice(to, 0, item!)
  return next
}
