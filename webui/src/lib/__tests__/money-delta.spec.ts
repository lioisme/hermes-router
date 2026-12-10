import { beforeEach, describe, expect, it } from 'vitest'
import { ALL_LANGS, setLang } from '@/locales'
import { formatDeltaUsd, formatUsd } from '../money'
import { formatSignedUsd } from '@/lib/domain/walletKind'
import platformSource from '@/pages/console/PlatformAccountPage.vue?raw'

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

  it('平台账本流水金额 = 净额 formatDeltaUsd + tone 方向语义(令⑩改判:钱包卡零流水块)', () => {
    // UNTRIHEXIUM_V1 令⑩(2026-11-19):平台钱包卡内「最近流水」块整删(业主令⑩),
    // 旧字面量锚随块退役;账本流水表金额走 entryAmount(净额贷−借)+ toneOf 方向色
    // WO-153 令①:行净额改为 computed 单趟(`netByTx`),金额/tone 同吃这一份
    // (旧形态两个函数各 reduce 一遍 = 每行每渲染两趟)。
    expect(platformSource).toContain('formatDeltaUsd(netByTx.value.get(tx.id) ?? 0)')
    expect(platformSource).toContain("toneOf(net > 0 ? 'income' : net < 0 ? 'expense' : 'neutral')")
    expect(platformSource).toContain('const netByTx = computed(')
    expect(platformSource).not.toContain("{{ txn.amount_micros < 0 ? '-' : '+' }}")
    expect(platformSource).not.toMatch(/from ['"]@\/lib\/walletKind['"]|formatSignedUsd\s*\(/)
  })
})
