/**
 * SAMARIUM_V1 D3:收银台意图解析单源契约(域分离的入站票据语义钉死)。
 * FERRUM_V1 D5/D8:订阅直购腿随订阅域物理退役 —— `?plan&cycle` 不再被理解
 * (直开 = 中性「无意图」空态,不猜语义)。
 */
import { describe, expect, it } from 'vitest'
import { parseCheckoutIntent } from '../checkout'

describe('parseCheckoutIntent(D3)', () => {
  it('订阅直购腿退役:?plan&cycle ⇒ 中性 null(不再构造 plan 意图)', () => {
    expect(parseCheckoutIntent({ plan: '7', cycle: 'monthly' })).toBeNull()
    expect(parseCheckoutIntent({ plan: 'abc', cycle: 'monthly' })).toBeNull()
    expect(parseCheckoutIntent({ plan: '0', cycle: 'monthly' })).toBeNull()
    expect(parseCheckoutIntent({ plan: '7' })).toBeNull()
  })

  it('充值腿:?amount ⇒ {kind:topup};非正数 = null', () => {
    expect(parseCheckoutIntent({ amount: '42' })).toEqual({ kind: 'topup', amountUsd: 42 })
    expect(parseCheckoutIntent({ amount: '0' })).toBeNull()
    expect(parseCheckoutIntent({ amount: '-1' })).toBeNull()
    expect(parseCheckoutIntent({ amount: 'abc' })).toBeNull()
  })

  it('URANIUM D3(令⑤)改判:纯 /checkout = 默认充值意图(金额收银台内填)', () => {
    expect(parseCheckoutIntent(undefined)).toEqual({ kind: 'topup' })
    expect(parseCheckoutIntent({})).toEqual({ kind: 'topup' })
    // 显式非法金额仍 = null(中性空态,不猜语义)
    expect(parseCheckoutIntent({ amount: 'abc' })).toBeNull()
  })
})
