/**
 * 收银台意图解析单源(SAMARIUM_V1 D3,业主要求③订阅/支付分域)。
 *
 * FERRUM_V1 D5/D8:订阅直购腿随订阅域物理退役 —— `/checkout` 只剩充值腿:
 * 钱包跳 `?amount=<usd>`(金额 = 意图,服务端按 settings 界 clamp)。
 * 旧 `?plan=&cycle=` 参数不再被理解为订单意图(直开 = 中性「无意图」空态,
 * 不猜语义、不向后端发一条注定 400 的建单请求)。
 */
export interface CheckoutIntent {
  kind: 'topup'
  /** 意图金额(钱包跳入时预填;URANIUM D3 令⑤:余额卡按钮纯入口 ⇒ 可缺省,收银台内填) */
  amountUsd?: number
}

/** 解析路由 query 为收银台意图。
 *  URANIUM_V1 D3(第九十一次业主令⑤):`/checkout` 纯入口 = **默认充值意图**
 *  (余额卡「充值」按钮直达;金额在收银台内填);`?amount=` 仍作意图预填。
 *  显式非法金额(非数/≤0)= null(中性空态,不猜语义);旧 `?plan&cycle` 恒 null。 */
export function parseCheckoutIntent(query: Record<string, unknown> | undefined): CheckoutIntent | null {
  // 旧订阅直购参数 = 退役语义,恒中性(不猜、不发注定 400 的请求)
  if (query && ('plan' in query || 'cycle' in query)) return null
  const amount = query?.amount
  if (typeof amount !== 'string' || amount === '') return { kind: 'topup' }
  const usd = Number(amount)
  return Number.isFinite(usd) && usd > 0
    ? { kind: 'topup', amountUsd: usd }
    : null
}
