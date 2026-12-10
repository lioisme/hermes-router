import { describe, expect, it } from 'vitest'
import {
  ACTIVITY_WEEKS,
  activityLevel,
  aggregateByDay,
  LEVEL_CLASS,
  weekStartsThrough,
} from '../activity'
import type { ActivityDist } from '../activity'
import { quantile } from '../stats'

/**
 * HORIZON_V1 D8(REQ-06,依 V-8 拍板 = 账号自身分布分位 × 5 档):
 * 分级单源 = 52 周窗口内非零日 calls 的 p40/p70/p90(<p40 / <p70 / <p90 / ≥p90),
 * 0 档 = 零活动日/无数据占位;dist 缺省回落保守对数刻度(顶档由比较产生)。
 * 旧 POLISH_V1 D4 人群常数 6 级表(60 与 5000 同落顶档、`return 5` 无界臂)
 * 全部作废 —— 硬门:`activityLevel(60, dist) !== activityLevel(5000, dist)`。
 * ACT-05:常量、注释、用例名三处「周数」同源 = 52。
 */

describe('quantile(Type 7 线性插值,D8 分级唯一数学单源)', () => {
  it('整数位插值:中位数落在相邻次序统计量之间', () => {
    expect(quantile([1, 2, 3, 4], 0.5)).toBe(2.5)
    expect(quantile([1, 2, 3, 4], 0.25)).toBe(1.75)
  })

  it('端点:p=0 → 最小值,p=1 → 最大值', () => {
    expect(quantile([1, 2, 3, 4], 0)).toBe(1)
    expect(quantile([1, 2, 3, 4], 1)).toBe(4)
  })

  it('越界 p 钳制到 [0,1](不抛错)', () => {
    expect(quantile([1, 2, 3, 4], -0.5)).toBe(1)
    expect(quantile([1, 2, 3, 4], 2)).toBe(4)
  })

  it('单元素与空数组:单元素恒自身,空数组回落 0', () => {
    expect(quantile([10], 0.9)).toBe(10)
    expect(quantile([], 0.5)).toBe(0)
  })
})

describe('activityLevel(V-8 分布分位 5 档)', () => {
  const d: ActivityDist = { p40: 5, p70: 10, p90: 100 }

  it('零活动恒 0 档(含负值防御)', () => {
    expect(activityLevel(0, d)).toBe(0)
    expect(activityLevel(-3, d)).toBe(0)
  })

  it('分位边界逐档断言(<p40 / <p70 / <p90 / ≥p90,左闭右开)', () => {
    expect(activityLevel(1, d)).toBe(1)
    expect(activityLevel(4, d)).toBe(1)
    expect(activityLevel(5, d)).toBe(2) // = p40 → 落上一档之外
    expect(activityLevel(9, d)).toBe(2)
    expect(activityLevel(10, d)).toBe(3)
    expect(activityLevel(99, d)).toBe(3)
    expect(activityLevel(100, d)).toBe(4)
    expect(activityLevel(5000, d)).toBe(4)
  })

  it('硬门(ACT-01/02):60 与 5000 不再同档 —— 旧人群常数阈值的全量级塌缩废除', () => {
    const d2: ActivityDist = { p40: 10, p70: 30, p90: 100 }
    expect(activityLevel(60, d2)).not.toBe(activityLevel(5000, d2))
    // 饱和重账号分布下同样成立(轻账号 60 → 低档,峰值 5000 → 顶档)
    const saturated: ActivityDist = { p40: 1000, p70: 1050, p90: 1160 }
    expect(activityLevel(60, saturated)).toBe(1)
    expect(activityLevel(5000, saturated)).toBe(4)
    // 5 档制不存在第 6 档:任何输入都落不进越界值
    expect(activityLevel(60, d2)).toBeLessThanOrEqual(4)
    expect(activityLevel(5000, d2)).toBeLessThanOrEqual(4)
  })

  it('dist 缺省回落保守对数刻度(3/30/300;顶档由比较产生,无界常量臂不存在)', () => {
    expect(activityLevel(1)).toBe(1)
    expect(activityLevel(2)).toBe(1)
    expect(activityLevel(3)).toBe(2)
    expect(activityLevel(29)).toBe(2)
    expect(activityLevel(30)).toBe(3)
    expect(activityLevel(299)).toBe(3)
    expect(activityLevel(300)).toBe(4)
    expect(activityLevel(100_000)).toBe(4)
  })
})

describe('aggregateByDay 逐日贡献图(GitHub 式,52 周窗口)', () => {
  // 2026-09-15 是周二(本地日历日);其所在周的周一为 2026-09-14
  // UTC_UI_V1 W4:热力图按本地日历日切分(与后端 tz 感知日键同口径),
  // 测试用本地正午构造"今天",避免 CI 时区影响
  const today = new Date(2026, 8, 15, 12)

  it('窗口 = 近 52 周(含本周),52 列 × 每列 7 格', () => {
    const m = aggregateByDay([], today)
    expect(m.weeks).toHaveLength(ACTIVITY_WEEKS)
    for (const w of m.weeks) expect(w).toHaveLength(7)
    // 空数据:无非零日 → 无分布上下文(dist = null),全部为无数据占位
    expect(m.dist).toBeNull()
    expect(m.weeks.flat().every(c => c.calls === null)).toBe(true)
  })

  it('日行精确到天:同一天累加;分级吃窗口非零日分位', () => {
    const m = aggregateByDay(
      [
        { date: '2026-09-15', calls: 15 },
        { date: '2026-09-13', calls: 7 },
        { date: '2026-09-14', calls: 0 },
      ],
      today,
    )
    // 非零日 [7,15] → p40 = 10.2,p70 = 12.6,p90 = 14.2
    expect(m.dist!.p40).toBeCloseTo(10.2)
    expect(m.dist!.p70).toBeCloseTo(12.6)
    expect(m.dist!.p90).toBeCloseTo(14.2)
    // 最后一列 = 本周(周一 2026-09-14)
    const last = m.weeks[m.weeks.length - 1]!
    // 周二(r=1)= 2026-09-15 → 15 次;15 ≥ p90=14.2 → 顶档 4
    expect(last[1]).toMatchObject({ date: '2026-09-15', calls: 15, level: 4 })
    // 周一(r=0)= 2026-09-14:有记录的零活动日(calls=0 → 0 档,ACT-06)
    expect(last[0]).toMatchObject({ date: '2026-09-14', calls: 0, level: 0 })
    // 上周日(2026-09-13)在倒数第二列第 7 行(r=6);7 < p40=10.2 → 1 档
    const prev = m.weeks[m.weeks.length - 2]!
    expect(prev[6]).toMatchObject({ date: '2026-09-13', calls: 7, level: 1 })
  })

  it('ACT-06:有记录的零活动日(calls=0)与无数据日(calls=null)可辨', () => {
    const m = aggregateByDay([{ date: '2026-09-14', calls: 0 }], today)
    const last = m.weeks[m.weeks.length - 1]!
    // 零活动日:实格(calls=0),0 档弱底色
    expect(last[0]).toMatchObject({ date: '2026-09-14', calls: 0, level: 0 })
    // 无数据日:同窗口占位但 calls=null(热力图路由为透明占位)
    expect(last[1]).toMatchObject({ date: '2026-09-15', calls: null, level: 0 })
    // 零活动日不进入分位样本(nonzero 过滤 >0),不产生 dist
    expect(m.dist).toBeNull()
  })

  it('日 token 合计:同日累加,缺 total_tokens 的行为 0(RECTIFY_V3 G-V3a 回归)',
    () => {
      const m = aggregateByDay(
        [
          { date: '2026-09-15', calls: 2, total_tokens: 1200 },
          { date: '2026-09-15', calls: 1, total_tokens: 800 },
          { date: '2026-09-14', calls: 3 }, // 旧调用方缺字段 → 0,不得 NaN
        ],
        today,
      )
      const last = m.weeks[m.weeks.length - 1]!
      expect(last[1]).toMatchObject({ date: '2026-09-15', calls: 3, tokens: 2000 })
      expect(last[0]).toMatchObject({ date: '2026-09-14', calls: 3, tokens: 0 })
    })

  it('未来日期(本周尚未到来的天)为空位 date=null 且 calls=null', () => {
    const m = aggregateByDay([], today)
    const last = m.weeks[m.weeks.length - 1]!
    // 2026-09-15 是周二:周三(09-16)及以后为空位
    expect(last[1]!.date).toBe('2026-09-15')
    expect(last[2]!.date).toBeNull()
    expect(last[2]!.calls).toBeNull()
    expect(last[6]!.date).toBeNull()
  })

  it('窗口外日期被忽略(null 占位不计入总量)', () => {
    const m = aggregateByDay([{ date: '2024-01-01', calls: 100 }], today)
    const total = m.weeks.flat().reduce((acc, c) => acc + (c.calls ?? 0), 0)
    expect(total).toBe(0)
  })

  it('行序 = 周一→周日(本地日历日,不随时区漂移)', () => {
    const m = aggregateByDay([{ date: '2026-09-14', calls: 1 }], today) // Monday
    const last = m.weeks[m.weeks.length - 1]!
    expect(last[0]!.date).toBe('2026-09-14')
    expect(last[0]!.calls).toBe(1)
  })

  it('月份刻度:每月首个出现的周列被标注', () => {
    const m = aggregateByDay([], today)
    expect(m.monthLabels.length).toBeGreaterThanOrEqual(12)
    // 列索引单调递增且月份不重复
    const cols = m.monthLabels.map(x => x.col)
    expect([...cols].sort((a, b) => a - b)).toEqual(cols)
    const months = m.monthLabels.map(x => x.month)
    expect(new Set(months).size).toBe(months.length)
  })

  it('三种形态(饱和/长尾/稀疏)端到端:稀疏账号跨 ≥3 档,不再阈值即顶色', () => {
    // 稀疏:连续 9 天(2026-09-06 周日 .. 2026-09-14 周一)calls 1..50
    const days = ['2026-09-06', '2026-09-07', '2026-09-08', '2026-09-09', '2026-09-10', '2026-09-11', '2026-09-12', '2026-09-13', '2026-09-14']
    const calls = [1, 1, 2, 3, 4, 6, 10, 20, 50]
    const m = aggregateByDay(days.map((date, i) => ({ date, calls: calls[i]! })), today)
    // 非零日 [1,1,2,3,4,6,10,20,50]:p40=3.2,p70=8.4,p90=26(Type 7 插值)
    expect(m.dist!.p40).toBeCloseTo(3.2)
    expect(m.dist!.p70).toBeCloseTo(8.4)
    expect(m.dist!.p90).toBeCloseTo(26)
    // 逐日分级:峰值日 50 → 顶档,低谷日 1 → 1 档
    const byDate = new Map(m.weeks.flat().map(c => [c.date, c]))
    expect(byDate.get('2026-09-14')).toMatchObject({ calls: 50, level: 4 })
    expect(byDate.get('2026-09-13')).toMatchObject({ calls: 20, level: 3 })
    expect(byDate.get('2026-09-12')).toMatchObject({ calls: 10, level: 3 })
    expect(byDate.get('2026-09-11')).toMatchObject({ calls: 6, level: 2 })
    expect(byDate.get('2026-09-10')).toMatchObject({ calls: 4, level: 2 })
    expect(byDate.get('2026-09-09')).toMatchObject({ calls: 3, level: 1 })
    expect(byDate.get('2026-09-06')).toMatchObject({ calls: 1, level: 1 })
    const levels = new Set(
      m.weeks.flat().map(c => c.level).filter(l => l > 0),
    )
    expect(levels.size).toBeGreaterThanOrEqual(3)
    // 长尾形态:多数日子贴底、极少数尖峰,顶档仍只留给 ≥p90 的尖峰日
    const longTail: ActivityDist = { p40: 5, p70: 10, p90: 100 }
    expect(activityLevel(6, longTail)).toBe(2)
    expect(activityLevel(5000, longTail)).toBe(4)
    // 饱和形态:整体高位,低值日可见梯度(60 → 1 档,不再与 5000 同色)
    const saturated: ActivityDist = { p40: 1000, p70: 1050, p90: 1160 }
    expect(activityLevel(60, saturated)).toBe(1)
    expect(activityLevel(1200, saturated)).toBe(4) // ≥ p90 = 1160 → 顶档
  })
})

describe('weekStartsThrough', () => {
  it('回溯 52 周,每项均为周一(本地)', () => {
    const weeks = weekStartsThrough(new Date(2026, 8, 15, 12))
    expect(weeks).toHaveLength(ACTIVITY_WEEKS)
    for (const d of weeks) expect(d.getDay()).toBe(1) // 周一
    // 最后一项 = 2026-09-14(本周一)
    const last = weeks[weeks.length - 1]!
    expect([last.getFullYear(), last.getMonth(), last.getDate()]).toEqual([2026, 8, 14])
  })
})

describe('LEVEL_CLASS(ACT-04:5 档可辨阶梯 · CHROMA D7 品牌 hue)', () => {
  it('恰 5 档;透明度阶梯字面量在位,顶档不满格(旧 /90 vs /100 不可辨废除)', () => {
    expect(Object.keys(LEVEL_CLASS)).toHaveLength(5)
    expect(LEVEL_CLASS).toEqual({
      0: 'bg-muted',
      1: 'bg-brand/20',
      2: 'bg-brand/40',
      3: 'bg-brand/65',
      4: 'bg-brand/90',
    })
  })

  it('相邻档透明度差 ≥ 20 个点,任何相邻两档肉眼可辨', () => {
    const alphas = ([1, 2, 3, 4] as const).map(
      l => Number(LEVEL_CLASS[l].split('/')[1]),
    )
    for (let i = 1; i < alphas.length; i++) {
      expect(alphas[i]! - alphas[i - 1]!).toBeGreaterThanOrEqual(20)
    }
    expect(alphas[alphas.length - 1]).toBeLessThan(100)
  })
})

/**
 * POLONIUM_V1 D1(令①/审计 NE-02):**纵深防御** —— 畸形点位不得炸整块热力图。
 * 旧形态 `row.date.slice(0, 10)` 对 `undefined` 抛 TypeError ⇒ 活跃度板块整片空白
 * 且全局 errorHandler 把它渲染成「网络异常,请稍后重试」(业主实报现象)。
 * 判据 = 缺键/非字符串/空串三类畸形行一律**跳过**且不抛,正常行照常计入。
 */
describe('aggregateByDay 畸形时间键纵深防御 (POLONIUM_V1 D1)', () => {
  const day = '2026-10-15'

  it('缺 date 键的行被跳过(不抛),正常行照常计入', () => {
    const rows = [
      { date: day, calls: 3 },
      { date: undefined as unknown as string, calls: 99 },
      { date: null as unknown as string, calls: 42 },
      { date: '', calls: 7 },
      { date: 123 as unknown as string, calls: 5 },
    ]
    const m = aggregateByDay(rows as never)
    const total = m.weeks.flat().reduce((a, c) => a + (c.calls ?? 0), 0)
    expect(total, '仅正常行计入(3)').toBe(3)
  })

  it('negative-control: 旧形态(直接 .slice)在同类输入上必抛 —— 证明本防御有实测敏感度', () => {
    const legacy = (r: { date?: string }) => r.date!.slice(0, 10)
    expect(() => legacy({ date: undefined })).toThrow(TypeError)
  })
})

/**
 * LANTHANUM_V1 D1(WO-110 TG10,Q-1 业主拍板):热图几何 = 容器提交宽的纯函数
 * (基线 ba82b8dc `minmax(10px,1fr)` 拉伸语义恢复,地板 10 无顶)。
 * 旧 CURIUM CU-09 内容总高公式随拉伸几何退役(预加载骨架改覆盖式,
 * 「两态零跳变」由构造保持,见 usage-activity-skeleton.spec)。
 */
