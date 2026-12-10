import { describe, expect, it } from 'vitest'
import { ALL_LANGS, bcp47Of, setLang } from '@/locales'
import { formatNumber, formatUsd } from '@/lib/money'
import { formatQty } from '@/lib/number'
import { formatAxisQty } from '@/lib/number'
import { durationFromSeconds, formatAxisPercent, formatPercent } from '@/lib/format'

/**
 * STACK_V1 NU-01（P1）：数值制式必须跟随语种，不得硬编码 en-US。
 *
 * 缺陷形态很安静：英文站一切正常，而 pt 用户在同一屏上看到「译文 + `1,234.50`」——
 * pt 的 `,` 是小数点、`.` 是千分位，所以那串在他眼里读作 **1 千 234 点 5 分**（错三个数量级的读法）。
 * 币种与制式正交：`currency: 'USD'` 不动，变的只是分隔符与符号位置。
 *
 * 时间戳**不**在本令范围：`formatDateTime` 恒 `yyyy-MM-dd HH:mm:ss` 是 HARMONY_V1 D5 的
 * 业主明令（与浏览器语言环境无关的运维可读性），二者不对称是刻意的，勿再顺手"统一"。
 */
describe('数值制式随语种 (NU-01)', () => {
  it('五语下四轨逐值等于该 locale 的 Intl 输出(硬编码 en 会当场红)', () => {
    for (const l of ALL_LANGS) {
      setLang(l)
      const loc = bcp47Of(l)
      expect(formatNumber(1234.5), l).toBe(new Intl.NumberFormat(loc).format(1234.5))
      expect(formatUsd(1234.5), l)
        .toBe(new Intl.NumberFormat(loc, {
          style: 'currency',
          currency: 'USD',
          currencyDisplay: 'narrowSymbol',
          minimumFractionDigits: 2,
          maximumFractionDigits: 2,
        }).format(1234.5))
      expect(formatPercent(0.963), l)
        .toBe(new Intl.NumberFormat(loc, {
          style: 'percent', minimumFractionDigits: 1, maximumFractionDigits: 1,
        }).format(0.963))
      // 缩写档的**数字部分**也在本令范围内:toFixed 硬出小数点 ⇒ pt 的 "1.5M" 读作千分位
      expect(formatQty(1_500_000), l).toBe(`${new Intl.NumberFormat(loc, { maximumFractionDigits: 3 }).format(1.5)}M`)
      expect(formatAxisQty(1500), l).toBe(`${new Intl.NumberFormat(loc, { maximumFractionDigits: 1 }).format(1.5)}K`)
    }
  })

  it('pt 与 en 必须给出不同串(防「永远走 en」的实现)', () => {
    setLang('en')
    const enN = formatNumber(1234567.891)
    const enP = formatPercent(0.963)
    setLang('pt')
    expect(formatNumber(1234567.891)).not.toBe(enN)
    expect(formatPercent(0.963)).not.toBe(enP)
    // 判在**小数点**上:en 尾串是 `.891`,pt 必须是 `,891`。
    // 分组符刻意不断言 —— 实测 pt-PT 对四位数不分组("1234,5"),CLDR 自择空格/点,
    // 断死分组符会得到一条随 Node ICU 版本漂移的脆判据(本仓要的是「制式随语种」)。
    expect(enN.endsWith('.891'), enN).toBe(true)
    expect(formatNumber(1234567.891).endsWith(',891')).toBe(true)
    expect(formatPercent(0.963)).toBe('96,3%')
  })

  it('零值契约(UNTRITRIUM 批4:率 null = 没量 ⇒ 破折号;数量档仍 0)', () => {
    setLang('pt')
    expect(formatNumber(null)).toBe('0')
    expect(formatQty(undefined)).toBe('0')
    expect(formatPercent(null)).toBe('—')
    // 有量 0% 档 = 数值(pt 小数逗号 ⇒ 0,0%;locale 感知断言,NU-01)
    expect(formatPercent(0)).toContain('0')
    // 金额零值随语种成串,不再硬写 '$0.00'
    expect(formatUsd(null)).toBe(formatUsd(0))
    expect(formatUsd(0)).toContain('0')
    setLang('en')
    expect(formatUsd(null)).toBe('$0.00')
    expect(formatAxisPercent(96.4)).toBe('96%')
  })

  it('en 档逐字与改造前同形(回归护栏:本令不得动英文用户的屏幕)', () => {
    setLang('en')
    expect(formatNumber(1234.5)).toBe('1,234.5')
    expect(formatQty(1_062_000_000)).toBe('1.062B')
    expect(formatQty(30_000_000)).toBe('30M')
    expect(formatAxisQty(999.6)).toBe('1K')
    expect(formatAxisQty(1.062e9)).toBe('1.1B')
    expect(formatPercent(0.963)).toBe('96.3%')
    expect(formatUsd(0.00034)).toBe('$0.00034')
    expect(formatUsd(25)).toBe('$25.00')
  })

  /**
   * 地区位**只有一处承重**,判死它:实测(Node ICU 与 Chromium 逐项相同) ——
   * `pt` 给 `$ 25,00` / `1.234.567,891`，`pt-PT` 给 `25,00 $` / `1 234 567,891`
   * (符号档 = OSMIUM_V1 D7 的 `narrowSymbol`;位置与分组仍是两语种的实测差)。
   * 台账原判与业主所见都是后者，所以有人把映射「简化」成根 `pt` 时本条必须红。
   * 空格是 CLDR 的窄空格，比较前归一成真空格（断字符类型不是本条的重点）。
   */
  it('pt 的映射必须是 pt-PT(地区位唯一承重处)', () => {
    expect(bcp47Of('pt')).toBe('pt-PT')
    setLang('pt')
    const flat = (s: string) => s.replace(/[\u00A0\u202F]/g, ' ')
    expect(flat(formatNumber(1234567.891))).toBe('1 234 567,891')
    expect(flat(formatUsd(25))).toBe('25,00 $')
    // 位置(后置)由上一条判、分组由上上一条判;这条判「符号没退化回消歧形 US$」
    // —— OSMIUM_V1 D7 后 pt-PT 的 `$` 后置位仍存,所以两条形态判据互不遮蔽。
    expect(formatUsd(25)).not.toContain('US$')
  })

  /**
   * OSMIUM_V1 D7(业主要求⑥「只显 $」)· 语种数由 `ALL_LANGS` 派生(V63,禁写死五语)。
   *
   * 判的是**独立复算**的 CLDR 两档之差:`standard` 档在部分语种给消歧符号 `US$`,
   * `narrowSymbol` 档恒给 `$`。若有人把显示档改回缺省,本条在那些语种当场红 ——
   * 而「五语都恰好给 `$`」的 ICU 版本上此条恒绿,故另配一条 `not.toContain('US$')`
   * 的显式负断言(§9-D 纪律:数值类判据必须自带可失败性)。
   */
  it('五语金额一律窄符号 $,无语种出消歧形 US$', () => {
    expect(ALL_LANGS.length).toBeGreaterThanOrEqual(5)
    for (const l of ALL_LANGS) {
      setLang(l)
      const shown = formatUsd(1234.5)
      expect(shown, `${l} 屏幕上的金额形`).toContain('$')
      expect(shown, `${l} 不得出现消歧符号`).not.toContain('US$')
      // 独立复算:窄符号档 = 现算 Intl(narrowSymbol),不是「实现自己算给自己比」
      expect(shown, l).toBe(new Intl.NumberFormat(bcp47Of(l), {
        style: 'currency',
        currency: 'USD',
        currencyDisplay: 'narrowSymbol',
        minimumFractionDigits: 2,
        maximumFractionDigits: 2,
      }).format(1234.5))
    }
  })

  /**
   * STACK_V1 DA-03:时长单位轨交 Intl 的 **unit** 轨,`d/h/m` 直出形态禁回潮。
   * 旧串在 ja/ko/pt 下 `m` 像"米"、`d` 是纯英文缩写 ⇒ 破折号之外第二处没翻译的界面文本。
   * `unitDisplay` 取 `long`:`narrow` 在 en/ja 仍给 `1d/1h`,`short` 给 en `1 hr`、pt `1 h`
   * —— 都不是"翻译过的单位"。CJK 三语 long 与 short 同形(CLDR 本就不缩写)。
   */
  it('时长单位随语种给母语形式,不留裸 d/h/m 缩写', () => {
    const flat = (s: string) => s.replace(/[\u00A0\u202F]/g, ' ')
    const expectPerLang: Record<string, string> = {
      zh: '1天 1小时',
      en: '1 day 1 hour',
      ja: '1 日 1 時間',
      ko: '1일 1시간',
      pt: '1 dia 1 hora',
    }
    for (const l of ALL_LANGS) {
      setLang(l)
      const out = flat(durationFromSeconds(90_061))
      expect(out, `${l} 档时长`).toBe(expectPerLang[l])
      // 反臂:不得退回单字母缩写(那正是本条要消的形态)
      expect(out, `${l} 档仍是英文缩写`).not.toMatch(/\d\s?[dhm]\b/)
    }
  })
})
