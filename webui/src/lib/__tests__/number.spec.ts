import { describe, expect, it } from 'vitest'
import { formatAxisQty, formatQty } from '../number'

// VANTAGE_V1 D2(业主要求②):轴刻度一律带单位缩写,禁「数字有多长写多长」。
// 本组取代旧 formatTick 千分位轨(该符号已退役,审计 O7 钉 formatAxisQty)。
describe('formatAxisQty(轴刻度单位轨,VANTAGE D2)', () => {
  it('四档单位与一位小数上限(去尾零)', () => {
    expect(formatAxisQty(200)).toBe('200')
    expect(formatAxisQty(1500)).toBe('1.5K')
    expect(formatAxisQty(1234)).toBe('1.2K')
    expect(formatAxisQty(1.5e6)).toBe('1.5M')
    expect(formatAxisQty(3e7)).toBe('30M')
    expect(formatAxisQty(1.062e9)).toBe('1.1B')
    expect(formatAxisQty(1e12)).toBe('1T')
  })

  it('旧长串形态全部收敛(业主点名场景回归锚)', () => {
    expect(formatAxisQty(1_500_000)).toBe('1.5M')
    expect(formatAxisQty(30_000_000)).toBe('30M')
    expect(formatAxisQty(150_000_000)).toBe('150M')
    for (const v of [1_500_000, 30_000_000, 150_000_000, 1_062_000_000]) {
      expect(formatAxisQty(v)).not.toMatch(/[,]/)
      expect(formatAxisQty(v)).toMatch(/[KMBT]$/)
      expect(formatAxisQty(v).length).toBeLessThanOrEqual(6)
    }
  })

  it('千以下取整直出,升档边界不产生四位串', () => {
    expect(formatAxisQty(0)).toBe('0')
    expect(formatAxisQty(8)).toBe('8')
    expect(formatAxisQty(999)).toBe('999')
    // 999.6 四舍五入本会写成 "1,000" —— 必须升到 K 轨
    expect(formatAxisQty(999.6)).toBe('1K')
    expect(formatAxisQty(999_999)).toBe('1M')
  })

  it('负值与零值有界(成功率域外亦不脏)', () => {
    expect(formatAxisQty(-2_500_000)).toBe('-2.5M')
    expect(formatAxisQty(Number.NaN)).toBe('')
    expect(formatAxisQty(Number.POSITIVE_INFINITY)).toBe('')
  })
})

describe('formatQty(量值缩写轨,UI_V4 G2)', () => {
  it('≥1e9 缩写 B 且去尾零', () => {
    expect(formatQty(1.062e9)).toBe('1.062B')
    expect(formatQty(2e9)).toBe('2B')
    expect(formatQty(1.5e9)).toBe('1.5B')
  })

  it('≥1e6 缩写 M 且去尾零', () => {
    expect(formatQty(30e6)).toBe('30M')
    expect(formatQty(150e6)).toBe('150M')
    expect(formatQty(30.125e6)).toBe('30.125M')
  })

  it('<1e6 千分位精确', () => {
    expect(formatQty(5871)).toBe('5,871')
    expect(formatQty(999999)).toBe('999,999')
    expect(formatQty(0)).toBe('0')
    expect(formatQty(12)).toBe('12')
  })

  it('空值哨兵与负数', () => {
    expect(formatQty(null)).toBe('0')
    expect(formatQty(undefined)).toBe('0')
    expect(formatQty(Number.NaN)).toBe('0')
    expect(formatQty(-2500000)).toBe('-2.5M')
  })
})

/**
 * STACK_V1 NU-02(P3):两轨缩写必须吃**同一张阶梯**。
 *
 * 原判的「同值在两处精度不同」不成立 —— 轴 ≤1 位小数是 VANTAGE D2 业主要求②的字面
 * 明令、KPI ≥1e6 才缩写是 UI_V4 D1 的字面明令,两条各有主人。真缺陷是阶梯被抄了两份,
 * 少抄的那一档当场可见:`formatQty` 没有 `T` 档 ⇒ 万亿级 token 量在 KPI 卡上印成
 * `1,000B`/`4,200B`,而那正是业主在轴上禁掉的「四位串」形态。
 *
 * 判据因此取三条:① **同量级同单位**(两轨各自缩写时单位必须一致,阶梯不可能再分叉);
 * ② **永不出现四位以上数字带单位**(升档判据的行为面,两轨都试);③ 顶档之上仍有界。
 */
describe('两轨同阶梯(NU-02)', () => {
  const unitOf = (s: string) => s.slice(-1)

  it('≥1e6 同一量级两轨给同一枚单位字母(阶梯只有一份)', () => {
    for (const v of [1.5e6, 30e6, 1.062e9, 5e9, 1e12, 4.2e12]) {
      expect(unitOf(formatQty(v)), `${v} 的 KPI 单位`).toBe(unitOf(formatAxisQty(v)))
    }
  })

  it('仅存的差别 = 起缩点(KPI 读全值 / 轴一律单位化),不是漂移', () => {
    // UI_V4 D1:未到 1e6 的 KPI 值一律读全值;VANTAGE D2:轴 ≥1e3 就缩。
    expect(formatQty(5871)).toBe('5,871')
    expect(formatAxisQty(5871)).toBe('5.9K')
    expect(formatQty(999_999)).toBe('999,999')
    expect(formatAxisQty(999_999)).toBe('1M')
  })

  it('formatQty 有 T 档:万亿不再印成 1,000B / 4,200B', () => {
    expect(formatQty(1e12)).toBe('1T')
    expect(formatQty(4.2e12)).toBe('4.2T')
    expect(formatQty(1.062e12)).toBe('1.062T')
  })

  it('两轨全域无四位以上数字串(升档判据的行为面)', () => {
    const samples: number[] = []
    for (let e = 2; e <= 15; e++) {
      for (const m of [1, 1.062, 9.99, 999, 999.6, 999_500]) samples.push(m * 10 ** e)
    }
    // 顶档之上无处可升(999.5T 是阶梯上界),四位串是**诚实**结果而非缺陷 ⇒ 界外样本剔除,
    // 界外的界由下一条用例钉住(1e15 → `1,000T`,不炸档也不退回无界长串)。
    for (const v of samples.filter(v => v < 999.5e12)) {
      expect(formatAxisQty(v), `轴 ${v}`).not.toMatch(/\d{4,}[KMBT]/)
      expect(formatQty(v), `KPI ${v}`).not.toMatch(/\d{4,}[KMBT]/)
    }
  })

  it('顶档之上仍有界(不炸档、不退回长串)', () => {
    // 实测:999.5T 是阶梯上界,之上无处可升 ⇒ 千位仍按 NU-01 的 locale 千分位写(带分隔符,
    // 不是裸 "1000T")。这是**有界**的意思,不是「缩回三位」。
    expect(formatQty(1e15)).toBe('1,000T')
    expect(formatAxisQty(1e15)).toBe('1,000T')
    expect(formatAxisQty(-3.4e13)).toBe('-34T')
  })

  /**
   * **声明位判据**(为什么在 vitest 不在双审计):臂是二值的(命中/未命中)，而本条判的是
   * 「同一张阶梯只准出现一次」= 计数。计数判据放 rg 臂上必然写成 `suffix: 'K'` 那种
   * 「第一次出现就算绿」的形状 = 空门禁，故落在这里(本仓既有同型教训：多行/计数 ⇒ vitest)。
   */
  it('阶梯只有一份声明位（单位表与升档判据各计数为 1）', () => {
    const src = Object.values(import.meta.glob<string>('../number.ts', {
      query: '?raw',
      import: 'default',
      eager: true,
    }))[0] ?? ''
    expect(src, '夹具没拿到源码 ⇒ 本条会空转').toBeTruthy()
    expect((src.match(/suffix: \x27K\x27/g) ?? []).length, '单位表被抄第二份').toBe(1)
    expect((src.match(/div \* 999\.5/g) ?? []).length, '升档判据被抄第二份').toBe(1)
  })
})
