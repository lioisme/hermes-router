/**
 * ACTINIUM_V1 D5:提供商**配置表单状态**单源(纯函数,零 UI)。
 *
 * 存在理由(第八十八次业主令③「新增与编辑必须是同一个配置编辑界面且一模一样」):
 * 表单状态此前在两个页面各建一份(`ref({ name, base_url, protocols, is_active,
 * config })`),于是「初值从哪来、保存提交什么」有两套答案。现:
 *  * **一份状态类型** `ProviderFormState`(新建与编辑同型);
 *  * **一份初值规则**:新建态只吃 `driver.defaults`(声明派生,ACTINIUM D2),
 *    编辑态只吃服务端实例(水合),两者都不含策略字面量;
 *  * **一份提交映射**:`toCreateBody` / `toUpdateBody`,差异仅存在于提交适配器
 *    (V66 允许的唯一差异位)。
 */
import type {
  DriverDefaults,
  ProviderDriver,
  ProviderEndpointInput,
  ProviderInstance,
} from '@/api'
import type { EndpointDraft } from '@/lib/domain/endpointDraft'
import { draftsFromDefaults, draftsFromEndpoints, toEndpointInputs } from '@/lib/domain/endpointDraft'

/** 平台容量键独立于驱动声明;答案只住 state.config。 */
export const PROVIDER_CAPACITY_KEYS = [
  'max_concurrency',
  'max_concurrency_per_credential',
  'credential_cooldown_secs',
] as const

type ProviderCapacityKey = typeof PROVIDER_CAPACITY_KEYS[number]

export function validProviderCapacity(config: Record<string, unknown>): boolean {
  return PROVIDER_CAPACITY_KEYS.every((key) => {
    const value = config[key]
    return value === undefined || (typeof value === 'number' && Number.isSafeInteger(value) && value >= 0)
  })
}

export function setProviderCapacity(config: Record<string, unknown>, key: ProviderCapacityKey, value: number | undefined): Record<string, unknown> {
  const next = { ...config }
  if (value === undefined) delete next[key]
  else next[key] = value
  return next
}

/** 配置表单状态(两种模式同型 —— 这是「一模一样」的类型级保证)。 */
export interface ProviderFormState {
  /** 实例展示名(表单自有字段;`defaults.display_name` 只作初值来源) */
  name: string
  /** 第一百一十九次业主令⑥:实例**业务 ID**(路由/映射命名空间 `id/上游模型`);
   *  创建时必填、创建后不可变(编辑态只读呈现)。 */
  id: string
  is_active: boolean
  /** AMERICIUM D8:实例级接收新凭证开关(创建缺省 true) */
  is_public: boolean
  /** 勾选的协议集(默认值来自声明 `defaults.protocols`) */
  protocols: string[]
  /** 驱动声明字段与平台容量键答案(驱动默认值来自 `form_schema`) */
  config: Record<string, unknown>
  /** 接入点池(序 = 优先级序) */
  endpoints: EndpointDraft[]
  /** WO-156:上游 TLS 证书校验(缺省 true) */
  tls_verify: boolean
  /** WO-156:UA 策略(缺省由驱动 `default_ua_strategy` 单源下发) */
  user_agent_strategy: 'built_in' | 'passthrough' | 'gateway_default' | 'custom'
  /** WO-156:custom 策略值 */
  user_agent: string
}

/** `form_schema` 默认值表(前端渲染初值;服务端 `default_vendor_config` 同规则)。 */
function schemaDefaults(driver: ProviderDriver | null): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  for (const field of driver?.form_schema ?? []) {
    const value = field.default
    if (value == null || value === '') continue
    out[field.key] = field.kind === 'multi_select'
      ? value.split(',').map(s => s.trim()).filter(Boolean)
      : value
  }
  return out
}

/** `account_kind` 当前值(影响内置接入点适用集;声明驱动的既有字段)。 */
export function accountKindOf(state: ProviderFormState): string {
  const raw = state.config.account_kind
  return typeof raw === 'string' ? raw : ''
}

/** 新建态初值:**全部来自驱动声明**(业主令⑤「内置不是硬编码」)。 */
export function initialFormState(driver: ProviderDriver | null): ProviderFormState {
  const defaults: DriverDefaults | undefined = driver?.defaults
  const config = schemaDefaults(driver)
  // 声明的 `account_kind` 缺省值参与内置接入点过滤(如 opencode 的 zen/go 双腿)——
  // 不传则两条腿都会进初值,提交后被服务端按同一规则再筛,前后端各说一套。
  const accountKind = typeof config.account_kind === 'string' ? config.account_kind : ''
  return {
    name: defaults?.display_name ?? '',
    // 业务 ID 无声明缺省(由业主/管理员显式命名;留空 = 前端提交前拦截)
    id: '',
    is_active: defaults?.enabled ?? true,
    is_public: true,
    protocols: [...(defaults?.protocols ?? driver?.protocols ?? [])],
    config,
    endpoints: draftsFromDefaults(defaults, accountKind),
    tls_verify: true,
    // 2026-12-12 业主令③:缺省只吃服务端 `default_ua_strategy`(单源),
    // 不得再用支持集首项猜(旧形态 openapi 落在 passthrough)。
    user_agent_strategy: (driver?.default_ua_strategy
      ?? driver?.supported_ua_strategies?.[0]
      ?? 'gateway_default') as ProviderFormState['user_agent_strategy'],
    user_agent: '',
  }
}

/** 编辑态初值:服务端实例水合(顺序 = 服务端优先级序)。 */
export function formStateFromInstance(instance: ProviderInstance | null): ProviderFormState {
  if (!instance) {
    return {
      name: '', id: '', is_active: true, is_public: true, protocols: [], config: {}, endpoints: [],
      tls_verify: true, user_agent_strategy: 'gateway_default', user_agent: '',
    }
  }
  const rows = draftsFromEndpoints(instance.endpoints ?? [])
  return {
    // `name` 是表单字段名;实例展示名读作 `instance.display_name`(单点映射)
    name: instance.display_name,
    // 业务 ID = 实例 slug(UNQUADNILIUM_V1 令⑤:可编辑标志位;锚点 = 派生 uid)
    id: instance.slug,
    is_active: instance.is_active,
    is_public: instance.is_public ?? true,
    protocols: [...instance.protocols],
    config: { ...instance.config },
    // CALIFORNIUM_V1 D7(CF-18①):legacy 单值 base_url 兜底退役 —— 服务端迁移
    // 126 已把存量快照回填为接入点行(RETIRE_LEDGER 在册前置闭合);空池 = 空集
    // 如实呈现(编辑面保存由服务端 guard_endpoints 显式拒绝,禁静默造行)。
    endpoints: rows,
    tls_verify: instance.tls_verify ?? true,
    user_agent_strategy: instance.user_agent_strategy ?? 'gateway_default',
    user_agent: instance.user_agent ?? '',
  }
}

/** 创建提交体(`endpoints` 整表;服务端缺省时按声明种入内置行)。 */
export function toCreateBody(driverName: string, state: ProviderFormState) {
  return {
    display_name: state.name.trim(),
    id: state.id.trim(),
    driver_name: driverName,
    protocols: [...state.protocols],
    config: state.config,
    is_active: state.is_active,
    is_public: state.is_public,
    endpoints: toEndpointInputs(state.endpoints),
    tls_verify: state.tls_verify,
    user_agent_strategy: state.user_agent_strategy,
    user_agent: state.user_agent.trim(),
  }
}

/** 更新提交体(接入点整表替换;不再提交 `base_url` 单值;UNQUADNILIUM_V1 令⑤
 *  增 slug 编辑位 —— 服务端 PATCH 契约键 = `slug`,空串 = 保留现状。
 *  WO-152 令⑤:旧形发 `id`,与 Create 的 `id` 同名但 Update 只收 `slug`,
 *  serde 静默丢弃 ⇒ 保存成无声 no-op;此处按更新契约发 `slug`。 */
export function toUpdateBody(state: ProviderFormState): {
  display_name: string
  slug: string
  protocols: string[]
  config: Record<string, unknown>
  is_active: boolean
  is_public: boolean
  endpoints: ProviderEndpointInput[]
  tls_verify: boolean
  user_agent_strategy: 'built_in' | 'passthrough' | 'gateway_default' | 'custom'
  user_agent: string
} {
  return {
    display_name: state.name.trim(),
    slug: state.id.trim(),
    protocols: [...state.protocols],
    config: state.config,
    is_active: state.is_active,
    is_public: state.is_public,
    endpoints: toEndpointInputs(state.endpoints),
    tls_verify: state.tls_verify,
    user_agent_strategy: state.user_agent_strategy,
    user_agent: state.user_agent.trim(),
  }
}

/** 协议勾选(声明序 = 展示序)。 */
export function toggleProtocol(state: ProviderFormState, protocol: string, on: boolean): string[] {
  return on
    ? [...new Set([...state.protocols, protocol])]
    : state.protocols.filter(p => p !== protocol)
}
