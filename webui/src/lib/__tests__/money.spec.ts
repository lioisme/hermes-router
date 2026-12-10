import { describe, expect, it } from 'vitest'
import { ALL_LANGS, setLang } from '@/locales'
import { formatUsd, parseUsdInput, rateMicrosOf, rateTextOf } from '../money'

describe('formatUsd', () => {
  it('常规两位小数', () => {
    expect(formatUsd(1.25)).toBe('$1.25')
    expect(formatUsd(0)).toBe('$0.00')
  })

  it('微小金额保留有效位', () => {
    const out = formatUsd(0.00034)
    expect(out).toMatch(/^\$0\.0003[0-9]?$/)
  })

  it('null/NaN → 占位符', () => {
    expect(formatUsd(null)).toBe('$0.00')
    expect(formatUsd(undefined)).toBe('$0.00')
    expect(formatUsd(Number.NaN)).toBe('$0.00')
  })
})

describe('parseUsdInput', () => {
  it('合法输入', () => {
    expect(parseUsdInput('1.5')).toBe(1.5)
    expect(parseUsdInput('$2')).toBe(2)
    expect(parseUsdInput(' 0.00034 ')).toBeCloseTo(0.00034)
  })

  it('空输入返回 undefined（不静默当 0）', () => {
    expect(parseUsdInput('')).toBeUndefined()
    expect(parseUsdInput('   ')).toBeUndefined()
  })

  it('非法输入返回 undefined', () => {
    expect(parseUsdInput('abc')).toBeUndefined()
  })
})

/**
 * STACK_V1 NU-03（P3）：读侧与写侧必须吃同一份制式。
 *
 * NU-01 把显示轨 locale 化之后，同一屏出现了两种形状：余额写着 `1.234,50 US$`，
 * 而调整框只认 `1234.50` ⇒ 「照界面抄」被判非法。正解**不是**再维护一张分隔符表
 * （那是第三口径），而是让解析器去问**产出显示串的那同一枚格式化器要字面 ——
 * 判据因此是一条 round-trip：界面怎么写，解析器就怎么读，五语各跑一遍。
 */
describe('读写对称：界面产出的串喂回解析器 (NU-03)', () => {
  const VALUES = [1234.5, 0.75, 1_234_567.89, -250_000.12]

  for (const l of ALL_LANGS) {
    it(`${l} 档 formatUsd 的输出能被 parseUsdInput 原值读回`, () => {
      setLang(l)
      for (const v of VALUES) {
        const shown = formatUsd(v)
        expect(parseUsdInput(shown), `${v} 写成 "${shown}" 后读不回`).toBeCloseTo(v, 2)
      }
    })
  }

  it('歧义串不猜（金额里猜错 = 一百倍）', () => {
    setLang('pt')
    // pt 制式里 `.` 是分组符，但手打的 `1.234` 无从判定是 1234 还是 1.234 ⇒
    // 保守交 Number（读成 1.234），宁判窄不判宽；界面自己产出的串恒带两位小数，
    // 走的是上面那条 round-trip 支，不落在歧义区。
    expect(parseUsdInput('1.234')).toBeCloseTo(1.234)
    // 而 pt 的整数量级分组串（无小数位、分组符非 `.` 的语种）仍按制式吃分组
    setLang('en')
    expect(parseUsdInput('$1,234')).toBe(1234)
  })

  it('语种切回来，制式跟着切回来（无跨语种残留）', () => {
    setLang('pt')
    expect(parseUsdInput(formatUsd(1234.5))).toBeCloseTo(1234.5)
    setLang('zh')
    expect(parseUsdInput('1,234.50')).toBeCloseTo(1234.5)
  })

  it('OSMIUM D7：显示档换窄符号后，历史消歧串 US$ 仍读得回（两档字面都取自格式化器）', () => {
    setLang('zh')
    expect(formatUsd(1234.5)).toBe('$1,234.50')
    expect(parseUsdInput('US$1,234.50')).toBeCloseTo(1234.5)
    expect(parseUsdInput('$1,234.50')).toBeCloseTo(1234.5)
  })
})

// TELLUR_V1 业主拍板 A:人民币通道的固定折算率 —— 库里存 micro 口径整数,界面填十进制。
describe('rateTextOf / rateMicrosOf（折算率两轨成对）', () => {
  it('换算精确：micros = 率 × 1e6，7.15 ↔ 7150000', () => {
    setLang('en')
    expect(rateMicrosOf('7.15')).toBe(7_150_000)
    expect(rateMicrosOf('0')).toBe(0)
    expect(rateTextOf(7_150_000)).toBe('7.15')
    expect(rateTextOf(0)).toBe('0')
  })

  it('五语 round-trip（NU-03 成对判据：界面产出的串读得回同一个数）', () => {
    for (const loc of ALL_LANGS) {
      setLang(loc)
      for (const micros of [0, 1, 7_150_000, 123_456_789, 1_000_000_000]) {
        expect(rateMicrosOf(rateTextOf(micros)), `${loc} ${micros}`).toBe(micros)
      }
    }
    setLang('zh')
  })

  it('读不出与负额 → undefined（禁静默当 0）', () => {
    setLang('zh')
    expect(rateMicrosOf('')).toBeUndefined()
    expect(rateMicrosOf('-1')).toBeUndefined()
    expect(rateMicrosOf('abc')).toBeUndefined()
  })
})
