import { describe, expect, it } from 'vitest'
import {
  detailRangeYmd,
  EMPTY_VALUE,
  formatDate,
  formatDateOnly,
  formatAxisDay,
  formatAxisHour,
  formatDateTime,
  localYmd,
  tokensPerSecond,
  USAGE_DETAIL_DAYS,
} from '../format'
import { formatUsd } from '../money'

// AURUM_V1(R11):美分轨道已退役,formatUsd 为唯一金额格式化器
describe('formatUsd(美元格式化,唯一金额轨)', () => {
  it('基本断言:零/常规值/空值', () => {
    expect(formatUsd(0)).toBe('$0.00')
    expect(formatUsd(19.99)).toBe('$19.99')
    expect(formatUsd(null)).toBe('$0.00')
  })
})

describe('formatDateOnly(日历日原样展示,不做时区换算)', () => {
  it('RFC3339 → YYYY-MM-DD(取日历日前缀,负偏移不提前一天)', () => {
    expect(formatDateOnly('2026-09-06T00:00:00Z')).toBe('2026-09-06')
    expect(formatDateOnly('2099-01-01T00:00:00Z')).toBe('2099-01-01')
  })

  it('空值与非标准输入', () => {
    expect(formatDateOnly(null)).toBe('—')
    expect(formatDateOnly('weird')).toBe('weird')
  })
})

// VANTAGE_V1 D1(业主要求①):用量明细窗口 = 最近一周,日期算术单源
describe('detailRangeYmd(明细窗口 = 最近一周,VANTAGE D1)', () => {
  it('跨度恰为 USAGE_DETAIL_DAYS 天(含今天)', () => {
    const { from, to } = detailRangeYmd()
    const days = (Date.parse(`${to}T00:00:00`) - Date.parse(`${from}T00:00:00`)) / 86_400_000 + 1
    expect(days).toBe(USAGE_DETAIL_DAYS)
    expect(USAGE_DETAIL_DAYS).toBe(7)
  })

  it('上界恒为今天(本地日),下界 = 今天 − 6', () => {
    const { from, to } = detailRangeYmd()
    expect(to).toBe(localYmd(new Date()))
    expect(from).toBe(localYmd(new Date(Date.parse(`${to}T00:00:00`) - 6 * 86_400_000)))
  })
})


/**
 * STACK_V1 DA-02:日期时间显示轨改走 `Intl.DateTimeFormat.formatToParts`。
 *
 * **本条不改契约**:`yyyy-MM-dd HH:mm:ss` 与「与浏览器语言环境无关」都是 HARMONY_V1 D5
 * 钉下的形状 ⇒ 判据只能是**逐字节等价**,不是「输出变好看了」。参照实现刻意把**旧手搓**
 * 原样抄在这里(它才是被替换的那一版),两轨在 5 000 枚随机 instant 上必须完全相同;
 * 任何一侧漂移(补零丢失、字段序换掉、locale 渗进来)当场红。
 *
 * 断言与进程时区无关:两侧都吃 host 时区,故 CI(UTC)与本机(UTC+8)同样成立 ——
 * 这正是「换算交给机器件」想要的性质。
 */
describe('日期时间显示轨等价于旧手搓(DA-02)', () => {
  const two = (n: number) => String(n).padStart(2, '0')
  /** 被替换的实现(原 `format.ts::formatLocal` + `lib/activity.ts::ymd`)逐字照抄作参照 */
  const handDateTime = (d: Date) =>
    `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} `
    + `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`
  const handYmd = (d: Date) => handDateTime(d).slice(0, 10)

  /** 定种 PRNG:失败可复现(随机属性测不留「再跑一次就绿」的余地) */
  function rng(seed: number): () => number {
    let s = seed
    return () => {
      s = (s * 1664525 + 1013904223) >>> 0
      return s / 0x1_0000_0000
    }
  }

  it('5 000 枚随机 instant:逐字节相等(含 formatDateTime 的 RFC3339 入口)', () => {
    const rand = rng(0x5eed_02da)
    for (let i = 0; i < 5000; i++) {
      // 1970..2100 全域,毫秒级随机(不是只挑整点 —— 时区/夏令时偏移本身带分钟)
      const d = new Date(Math.floor(rand() * 4.1e12) - 1e11)
      expect(formatDateTime(d.toISOString()), `instant ${d.toISOString()}`).toBe(handDateTime(d))
      expect(localYmd(d), `日键 ${d.toISOString()}`).toBe(handYmd(d))
    }
  })

  it('边界集:午夜 / 23:59:59 / 闰日 / 纪元 / 跨年 / 不足四位之年', () => {
    const edges: Date[] = [
      new Date(2026, 8, 4, 0, 0, 0),
      new Date(2026, 8, 4, 23, 59, 59),
      new Date(2024, 1, 29, 12, 0, 0),
      new Date(2000, 0, 1, 0, 0, 0),
      new Date(1969, 11, 31, 23, 59, 59),
      new Date(2026, 11, 31, 23, 59, 59),
      new Date(2026, 2, 8, 2, 30, 0),
      new Date(2026, 9, 25, 2, 30, 0),
    ]
    for (const d of [...edges, new Date(Date.UTC(999, 0, 2, 3, 4, 5)), new Date(Date.UTC(1, 0, 2, 3, 4, 5))]) {
      expect(formatDateTime(d.toISOString()), `边界 ${d.toISOString()}`).toBe(handDateTime(d))
    }
  })

  it('轴标签轨仍按契约:日粒度 `M/D` 不补零、时分粒度补零', () => {
    // 这一条钉的是 DA-02 的**范围外决定**(见 format.ts::formatAxisDay 注记):
    // 图表枚数预算按标签字符数估,月日补零会改宽度。
    const d = new Date(2026, 0, 4, 5, 6, 7)
    expect(formatAxisDay(d)).toBe('1/4')
    expect(formatAxisHour(d)).toBe('1/4 05:06')
  })

  it('坏串与非输入 fail-closed 语义不变', () => {
    expect(formatDateTime('not-a-date')).toBe('not-a-date')
    expect(formatDateTime(null)).toBe(EMPTY_VALUE)
    expect(formatDate(undefined)).toBe(EMPTY_VALUE)
  })

  it('tokensPerSecond:和除门槛与份额一致(100 token / 100ms)', () => {
    expect(tokensPerSecond(1000, 3000, 1000)).toBeCloseTo(500, 6)
    expect(tokensPerSecond(99, 3000, 1000)).toBeNull()
    expect(tokensPerSecond(1000, 1050, 1000)).toBeNull()
    expect(tokensPerSecond(1000, 3000, null)).toBeNull()
    expect(tokensPerSecond(null, 3000, 1000)).toBeNull()
  })
})
