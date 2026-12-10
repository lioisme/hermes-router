import { describe, expect, it } from 'vitest'
import { amountToneOf, toneOf } from '../tone'

/**
 * FRANCIUM_V1 D1(令③):方向语义单源判据。
 * 红涨绿跌:收入/上涨红,支出/下跌绿;快绿慢红;0 中性。
 */
describe('toneOf —— 方向色唯一出口', () => {
  it('收入/上涨用红,支出/下跌用绿', () => {
    expect(toneOf('income')).toBe('text-market-up')
    expect(toneOf('rise')).toBe('text-market-up')
    expect(toneOf('expense')).toBe('text-market-down')
    expect(toneOf('fall')).toBe('text-market-down')
  })

  it('延迟快绿慢红', () => {
    expect(toneOf('fast')).toBe('text-market-down')
    expect(toneOf('slow')).toBe('text-market-up')
  })

  it('amountToneOf:性质族(URANIUM D6 令⑦改判;旧按金额正负,零元扣费落中性且前缀显「+」)', () => {
    // 支出族恒 expense(绿),零元扣费也是支出 —— 禁回潮
    expect(amountToneOf('usage', 12.5)).toBe('text-market-down')
    expect(amountToneOf('usage', -3)).toBe('text-market-down')
    expect(amountToneOf('usage', 0)).toBe('text-market-down')
    expect(amountToneOf('withdraw', 30)).toBe('text-market-down')
    // 收入族恒 income(红)
    expect(amountToneOf('topup', 50)).toBe('text-market-up')
    expect(amountToneOf('producer_income', 0)).toBe('text-market-up')
    // adjust 随符号方向,零 = 中性
    expect(amountToneOf('adjust', 12.5)).toBe('text-market-up')
    expect(amountToneOf('adjust', -3)).toBe('text-market-down')
    expect(amountToneOf('adjust', 0)).toBe('text-muted-foreground')
  })

  it('负控:方向色不吞状态色 token', () => {
    expect(toneOf('income')).not.toContain('success')
    expect(toneOf('expense')).not.toContain('warning')
  })
})
