/**
 * 调用记录事实域**闭集单源**(UNBIHEXIUM_V1 D5 / 业主令⑥「同名同义,一处一名」):
 * TS 联合 ⇄ Rust 侧 CHECK / 枚举**同集同序**,枚举值的唯一住址对照:
 *  * `SettlementStatus` ⇄ 迁移 134/145/151 `CHECK (settlement_status IN (…))`
 *    (7 值;记录生命周期状态);
 *  * `PayerKind` ⇄ 同三迁移 `CHECK (payer_kind IN (…))`(3 值;经济归属);
 *  * `ErrorSource` ⇄ `hermes_router_usage::ERROR_SOURCES`(6 值;失败主责域;
 *    迁移链无 CHECK —— 三向门禁不适用,闭集由本表 + `errorSourceBadge` 穷尽
 *    Record 机检把守);
 *  * `ProtocolName` ⇄ `hermes_router_drivers_trait::Protocol`(serde kebab-case
 *    wire 名,4 值;channels.protocols 为 JSON 列,无 CHECK)。
 *
 * 新增枚举值 = Rust 侧改完来这里补一行,消费面 `Record<…>` 缺项即编译失败
 * (credentialAcquisition 同范式)。
 */

/** 记录生命周期状态(迁移 134/145/151 CHECK;7 值) */
export const SETTLEMENT_STATUSES = [
  'legacy',
  'user_paid',
  'partial_unbilled',
  'platform_paid',
  'platform_supplied',
  'zero_value',
  'unsettled',
] as const
export type SettlementStatus = (typeof SETTLEMENT_STATUSES)[number]

/** 经济归属(payer/payee 共用;迁移 134/145/151 CHECK;3 值) */
export const PAYER_KINDS = ['user', 'platform', 'none'] as const
export type PayerKind = (typeof PAYER_KINDS)[number]

/** 失败主责域六值闭集(`hermes_router_usage::ERROR_SOURCES`;迁移链无 CHECK) */
export const ERROR_SOURCES = ['client', 'offer', 'routing', 'driver', 'upstream', 'platform'] as const
export type ErrorSource = (typeof ERROR_SOURCES)[number]

/** 传输协议 wire 名(`hermes_router_drivers_trait::Protocol` serde kebab-case;4 值) */
export const PROTOCOL_NAMES = [
  'openai-completions',
  'openai-responses',
  'anthropic-messages',
  'gemini',
] as const
export type ProtocolName = (typeof PROTOCOL_NAMES)[number]
