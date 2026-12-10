import { describe, expect, it } from 'vitest'
import { amountPrefix, formatSignedUsd } from '@/lib/domain/walletKind'
import { amountToneOf } from '@/lib/tone'

/**
 * URANIUM_V1 D6(业主第九十一次令⑦):零元调用扣费 = 支出性质 ⇒ 符号/着色
 * 按**性质族**而非金额正负 —— usage/withdraw 恒「-」(含 0),禁「+0.00」回潮。
 */
describe('流水符号性质族 (URANIUM D6 令⑦)', () => {
  it('零元 usage:前缀「-」+ expense 色(渲染 = -$0.00)', () => {
    expect(amountPrefix('usage', 0)).toBe('-')
    expect(amountPrefix('usage', -0)).toBe('-')
    // 支出族着色恒等(零元 usage ≡ 任意支出),且 ≠ 收入族
    expect(amountToneOf('usage', 0)).toBe(amountToneOf('withdraw', 30))
    expect(amountToneOf('usage', 0)).not.toBe(amountToneOf('topup', 50))
    expect(formatSignedUsd('usage', -0)).toBe('-$0.00')
  })

  it('支出族恒「-」(withdraw 任意金额);收入族恒「+」', () => {
    expect(amountPrefix('withdraw', 30)).toBe('-')
    expect(amountPrefix('usage', 5)).toBe('-')
    expect(amountPrefix('topup', 50)).toBe('+')
    expect(amountPrefix('producer_income', 0)).toBe('+')
  })

  it('adjust 随符号方向(零 = 中性无前缀)', () => {
    expect(amountPrefix('adjust', 10)).toBe('+')
    expect(amountPrefix('adjust', -10)).toBe('-')
    expect(amountPrefix('adjust', 0)).toBe('')
    expect(amountToneOf('adjust', 10)).not.toBe(amountToneOf('adjust', -10))
  })
})

/**
 * AMERICIUM_V1 D2(第九十二次业主令②):负的非零金额不得双负号。
 * 旧形态 `amountPrefix + formatUsd(负数)` = `--$x`;现唯一渲染器取绝对值。
 */
describe('formatSignedUsd 单负号 (AMERICIUM D2 令②)', () => {
  it('支出族负额只出一个负号', () => {
    expect(formatSignedUsd('usage', -0.00322)).toBe('-$0.00322')
    expect(formatSignedUsd('usage', -0.00322)).not.toContain('--')
    expect(formatSignedUsd('withdraw', -30)).toBe('-$30.00')
    expect(formatSignedUsd('adjust', -10)).toBe('-$10.00')
  })

  it('收入族正额带加号;adjust 零无前缀', () => {
    expect(formatSignedUsd('topup', 50)).toBe('+$50.00')
    expect(formatSignedUsd('producer_income', 0)).toBe('+$0.00')
    expect(formatSignedUsd('adjust', 0)).toBe('$0.00')
  })

  it('性质方向优先于金额符号(支出族正额也显「-」)', () => {
    expect(formatSignedUsd('usage', 5)).toBe('-$5.00')
    expect(formatSignedUsd('withdraw', 30)).toBe('-$30.00')
  })
})
