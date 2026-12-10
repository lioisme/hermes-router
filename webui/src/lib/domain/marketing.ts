/**
 * 营销条件展示/选项单源(WO-165 令②④⑥)。
 *
 * 为什么单独成件:管理编辑器、任务列表摘要与用户条件行都要把「驱动 manifest +
 * 选项源」翻译成可读事实;三处各写一份 = 漂移。本件零具体任务类型字面量。
 */
import { hasMsg, t, type MessageKey } from '@/locales'
import type {
  MarketingDriverManifestDto,
  MarketingFieldDto,
  RewardConditionWriteDto,
  RewardFailedGateDto,
} from '@/api'

/** 写接口错误信封的展示面(v25:后端 message 具体 + param 定位)。 */
export interface RewardErrorDetail {
  message: string
  param: string | null
}

/** 读后端 `error.message` / `error.param`(axios 原始错误或归一后的 ApiError)。 */
export function rewardErrorDetail(err: unknown): RewardErrorDetail | null {
  const envelope = err as {
    response?: { data?: { error?: { message?: unknown; param?: unknown } } }
    code?: unknown
    message?: unknown
  }
  const raw = envelope?.response?.data?.error
  const message = typeof raw?.message === 'string'
    ? raw.message
    : typeof envelope?.code === 'string' && typeof envelope.message === 'string'
      ? envelope.message
      : ''
  if (!message) return null
  const param = typeof raw?.param === 'string' && raw.param.trim() ? raw.param : null
  return { message, param }
}

/** 领取 422 的 `failed_gates`(顶层;兼容 axios 原始错误)。 */
export function rewardFailedGates(err: unknown): RewardFailedGateDto[] {
  const raw = err as {
    failed_gates?: unknown
    response?: { data?: { failed_gates?: unknown } }
  }
  const list = Array.isArray(raw?.failed_gates)
    ? raw.failed_gates
    : Array.isArray(raw?.response?.data?.failed_gates)
      ? raw.response.data.failed_gates
      : []
  return list.filter((g): g is RewardFailedGateDto =>
    !!g && typeof g === 'object' && typeof (g as { title?: unknown }).title === 'string')
}

export interface MarketingOption {
  value: string
  label: string
}

export interface MarketingSources {
  providers: MarketingOption[]
  clients: MarketingOption[]
  instances: MarketingOption[]
  models: MarketingOption[]
}

export function tKey(key: string): string {
  return hasMsg(key) ? t(key as MessageKey) : key
}

export function optionsOfField(field: MarketingFieldDto, sources: MarketingSources): MarketingOption[] {
  if (field.values) return field.values.map(v => ({ value: v, label: v }))
  switch (field.options) {
    case 'providers': return sources.providers
    case 'clients': return sources.clients
    case 'instances': return sources.instances
    case 'models': return sources.models
    default: return []
  }
}

export function fieldValueLabel(field: MarketingFieldDto, value: unknown, sources: MarketingSources): string {
  const raw = String(value)
  return optionsOfField(field, sources).find(o => o.value === raw)?.label ?? raw
}

export function conditionSummary(condition: RewardConditionWriteDto, drivers: MarketingDriverManifestDto[], sources: MarketingSources): string {
  const driver = drivers.find(d => d.kind === condition.driver)
  if (!driver) return condition.driver
  const parts: string[] = []
  for (const field of driver.fields) {
    const value = condition.params[field.key]
    if (value === null || value === undefined || value === '') continue
    parts.push(Array.isArray(value)
      ? value.map(v => fieldValueLabel(field, v, sources)).join(', ')
      : fieldValueLabel(field, value, sources))
  }
  return `${tKey(driver.label_key)}: ${parts.join(', ')}`
}
