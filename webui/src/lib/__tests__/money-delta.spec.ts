import { beforeEach, describe, expect, it } from 'vitest'
import { ALL_LANGS, setLang } from '@/locales'
import { formatDeltaUsd, formatUsd } from '../money'
import { formatSignedUsd } from '@/lib/domain/walletKind'

beforeEach(() => setLang('en'))

describe('formatDeltaUsd 数值增减方向', () => {
  it.each([
    [1.25, '+$1.25'],
    [-1.25, '-$1.25'],
    [0.00034, '+$0.00034'],
    [-0.00034, '-$0.00034'],
    [0.000001, '+$0.000001'],
    [-0.000001, '-$0.000001'],
    [0, '$0.00'],
    [-0, '$0.00'],
  ])('%s → %s', (amount, expected) => {
    expect(formatDeltaUsd(amount)).toBe(expected)
  })

  it('五语绝对金额沿用 formatUsd，0/-0 不带方向', () => {
    for (const locale of ALL_LANGS) {
      setLang(locale)
      for (const amount of [1.25, 0.00034, 0.000001]) {
        expect(formatDeltaUsd(amount), locale).toBe(`+${formatUsd(amount)}`)
        expect(formatDeltaUsd(-amount), locale).toBe(`-${formatUsd(amount)}`)
      }
      expect(formatDeltaUsd(0), locale).toBe(formatUsd(0))
      expect(formatDeltaUsd(-0), locale).toBe(formatUsd(0))
    }
  })

  it('不改变 formatUsd 或用户钱包的性质方向', () => {
    expect(formatUsd(-0.00034)).toBe('-$0.00034')
    expect(formatUsd(-0)).toBe('$0.00')
    expect(formatSignedUsd('usage', 0)).toBe('-$0.00')
    expect(formatSignedUsd('topup', 0)).toBe('+$0.00')
    expect(formatDeltaUsd(0)).toBe('$0.00')
  })
})
