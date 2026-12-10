/**
 * UNPENTSEPTIUM_V1(WO-155 D4/T3):行方向标注单源。
 *
 * 后端行 DTO 已带 `direction`(produced/called/consumed);`record_type` 只剩账务腿
 * 两值(consumption/production)。旧前端按 `record_type === 'own'` 判方向 ⇒ 改判后
 * 恒落 consumer。此文件为唯一派生点,禁在模板里再手抄三元式。
 */
import type { MessageKey } from '@/locales'
export type LogDirection = 'produced' | 'called' | 'consumed'

/** 筛选器值域单源（UNHEXTRIUM W7）。 */
export const LOG_DIRECTIONS: readonly LogDirection[] = ['consumed', 'produced', 'called']

type DirectionSource = { direction?: string; record_type?: string }

export function logDirectionOf(log: DirectionSource): LogDirection {
  const d = log.direction
  if (d === 'produced' || d === 'called' || d === 'consumed') return d
  return log.record_type === 'production' ? 'produced' : 'consumed'
}

/** i18n 键(billing.directionProduced / Called / Consumed)。 */
export function directionKeyOf(log: DirectionSource): MessageKey {
  return DIRECTION_KEY[logDirectionOf(log)] as MessageKey
}

const DIRECTION_KEY: Record<LogDirection, string> = {
  produced: 'billing.directionProduced',
  called: 'billing.directionCalled',
  consumed: 'billing.directionConsumed',
}

/** AmountPair 的呈现档:producer(生产)/ own(自有直呼)/ consumer(消费)。 */
export function amountModeOf(log: DirectionSource): 'producer' | 'own' | 'consumer' {
  const d = logDirectionOf(log)
  return d === 'produced' ? 'producer' : d === 'called' ? 'own' : 'consumer'
}
