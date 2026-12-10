import type { MessageKey } from '@/locales'
import type { ModelTier } from '@/api'
import { ERROR_SOURCES, type ErrorSource } from '@/lib/domain/callFacts'
import { MODEL_TIERS } from '@/lib/domain/modelTier'
import { LOG_DIRECTIONS, type LogDirection } from './direction'

/**
 * 列表筛选器选项注册表（UNHEXTRIUM W7；第一百六十次业主令④）。
 *
 * 值域取自既有闭集单源（callFacts / modelTier / direction），词条键在此**静态**
 * 映射（拼键动态键会被 i18n 孤儿键/拼键域门禁漏检）。页面只遍历本表，禁再手抄
 * `SelectItem` 字面量。
 */
export interface FilterOption<V extends string> {
  value: V
  labelKey: MessageKey
}

const ERROR_LABEL: Record<ErrorSource, MessageKey> = {
  client: 'adminUsage.errorSourceClient',
  offer: 'adminUsage.errorSourceOffer',
  routing: 'adminUsage.errorSourceRouting',
  driver: 'adminUsage.errorSourceDriver',
  upstream: 'adminUsage.errorSourceUpstream',
  platform: 'adminUsage.errorSourcePlatform',
}

const TIER_LABEL: Record<ModelTier, MessageKey> = {
  normal: 'virtualModels.tierNormal',
  test: 'virtualModels.tierTest',
  free: 'virtualModels.tierFree',
}

const DIRECTION_LABEL: Record<LogDirection, MessageKey> = {
  consumed: 'billing.directionConsumed',
  produced: 'billing.directionProduced',
  called: 'billing.directionCalled',
}

export const ERROR_SOURCE_FILTERS: ReadonlyArray<FilterOption<ErrorSource>> =
  ERROR_SOURCES.map(value => ({ value, labelKey: ERROR_LABEL[value] }))

export const MODEL_TIER_FILTERS: ReadonlyArray<FilterOption<ModelTier>> =
  MODEL_TIERS.map(value => ({ value, labelKey: TIER_LABEL[value] }))

export const DIRECTION_FILTERS: ReadonlyArray<FilterOption<LogDirection>> =
  LOG_DIRECTIONS.map(value => ({ value, labelKey: DIRECTION_LABEL[value] }))
