import { localYmd } from '../format'
import { quantile } from './stats'

/**
 * 活跃度分级(HORIZON_V1 D8,REQ-06,依 V-8 业主拍板 = **账号自身分布分位 × 5 档**;
 * 取代 POLISH_V1 D4 的人群常数阈值 —— 旧实现 60 次与 5000 次同落顶档,正是业主
 * 所指「到达某个阈值就全亮色」,且 `return 5` 无界顶档臂已随本期废除)。
 *
 * 分级模型:
 * - 0 = 零活动日(calls=0)与无数据占位;
 * - 1..4 = 以该账号 52 周窗口内**非零日** calls 分布的 p40/p70/p90 切档
 *   (<p40 / <p70 / <p90 / ≥p90;分位单源 `lib/stats.ts::quantile`,
 *   由 `aggregateByDay` 单点计算并传入)—— 分布上下文使轻账号与重账号
 *   各自有可辨梯度,饱和不再可达同一色(ACT-01/02);
 * - `dist` 缺省时回落保守对数刻度(LOG_TIERS 三档 log1p 阈值),顶档由
 *   比较产生,**不存在无条件常量顶档臂**(HZ-07)。
 */

export type ActivityLevel = 0 | 1 | 2 | 3 | 4

/** 账号自身分布上下文(52 周非零日 calls 的分位;aggregateByDay 单点产出) */
export interface ActivityDist {
  p40: number
  p70: number
  p90: number
}

/** dist 缺省回落:保守对数刻度阈值(log1p 单调,与 TrendChart 同一数学语汇) */
const LOG_TIERS = [3, 30, 300] as const

export function activityLevel(calls: number, dist?: ActivityDist): ActivityLevel {
  if (calls <= 0) return 0
  if (dist) {
    if (calls < dist.p40) return 1
    if (calls < dist.p70) return 2
    if (calls < dist.p90) return 3
    return 4
  }
  const l = Math.log1p(calls)
  if (l < Math.log1p(LOG_TIERS[0])) return 1
  if (l < Math.log1p(LOG_TIERS[1])) return 2
  if (l < Math.log1p(LOG_TIERS[2])) return 3
  return 4
}

/**
 * 级别 → 强调色透明度阶梯(亮暗主题自适应)。
 * HORIZON_V1 D8(ACT-04):5 档可辨阶梯 —— 旧 6 档 `/25/45/70/90/100` 中
 * 90 与 100 肉眼不可辨(名义 5 档实际 4 档);本阶梯相邻档 α 差 ≥20 个透明度
 * 点(20/20/25/25),顶档收敛于 /90 不取满档,任何相邻两档在亮暗双主题下均可辨。
 * 0 档 = 有记录的零活动日(弱底色);无数据日的透明占位不经此表(ACT-06)。
 *
 * CHROMA_V1 D7(业主要求⑦「品牌色的使用要克制,例如活跃度色块」): hue 由中性
 * `--primary` 改指品牌 `--brand`(Rust 橙)。α 阶梯、分位分级与 0/空档语义**逐字不动**
 * —— 本表是色相唯一声明位(`ActivityHeatmap.vue` 零色值),换色 = 换令牌。
 */
export const LEVEL_CLASS: Record<ActivityLevel, string> = {
  0: 'bg-muted',
  1: 'bg-brand/20',
  2: 'bg-brand/40',
  3: 'bg-brand/65',
  4: 'bg-brand/90',
}

/** 逐日贡献图窗口:近 52 周(含本周;列首最早 = 本周一 - 51 周,
 * 覆盖区间 ≤364 天 ≤ 后端报表 366 天上限 —— RECTIFY_V2 D2,多请求一周必 400;
 * HORIZON D8 ACT-05:常量、注释、用例名三处「周数」同源 = 52) */
export const ACTIVITY_WEEKS = 52
export const WEEKDAYS = [1, 2, 3, 4, 5, 6, 0] as const // 周一 → 周日(行序)

/**
 * AMERICIUM_V1 D1(第九十二次业主令①):热图几何**唯一**声明位。
 *
 * LANTHANUM_V1 D1(WO-110 TG10,业主 2026-11-05 拍板 Q-1):**恢复基线(ba82b8dc)
 * 拉伸语义** —— 业主令「恢复活跃度板块至 ba82b8dc」+「活跃度尺寸错误是基线漂移
 * 反例」。改判链留痕:AMERICIUM D1 拉伸(10..24 有顶)→ SEABORGIUM D1 固定
 * 13px pitch(673px,根治缩放卡顿)→ 本令回**拉伸无顶**(基线 `minmax(10px,1fr)`
 * 为裁定正例,AMERICIUM 24px 顶不恢复)。SEABORGIUM 的性能关切由**提交时机**
 * 承接而非几何固定:格宽只随 `useStableWidth` **提交宽**变化(前导+尾随两级节流,
 * resize 风暴/侧栏折叠 ⇒ 引擎重渲 ≤2 次,零逐帧重建),几何函数本身纯无副作用。
 *
 *  - 宽屏:格宽随容器增长(基线 1fr 无上限;取整余量 ≤51px 由宿主 flex 居中吸收);
 *  - 窄屏:格宽吃 10px 地板,内容超宽由 `HScroll` 单向滑动(不压扁、不塌陷)。
 *
 * 命中层与 `@unovis` 引擎必须吃**同一个返回值**(同 pitch = 数学对齐,
 * 不靠量 DOM);组件内禁再写第二份 10/3/36。
 */
export const HEATMAP_CELL_MIN_PX = 10
export const HEATMAP_CELL_GAP_PX = 3
export const HEATMAP_LABEL_COL_PX = 36

/** 容器可用宽 → 格宽(整数 px;不足地板/非有限值一律回落地板;基线语义无顶)。 */

/** 月份刻度行高(组件月份行 height 同值单源;CURIUM D4 起 lib 声明) */
export const HEATMAP_MONTH_LABEL_PX = 10
/**
 * 月份行 → 方格纵向呼吸档(CALIFORNIUM_V1 D5 / CF-14,Q-2 A = 8px GitHub 式):
 * 此前图表列漏铺该间隙 —— 月份文字 0px 贴死第一行格子,且星期刻度列
 * (paddingTop 让位)与图表列错位 3px 同源。组件两处消费本常量。
 */
export const HEATMAP_MONTH_GAP_PX = 8

/** 用量日明细行(仅取热力图所需字段;/v1/usage/daily 行兼容) */
export interface DailyRowLike {
  date: string
  calls: number
  /** RECTIFY_V1 T6.2:日 token 合计(悬停三元之一;缺省 0 兼容旧调用) */
  total_tokens?: number
}

export interface ActivityCell {
  /** ISO 日键 `YYYY-MM-DD`(空位为 null:未来日期) */
  date: string | null
  /** 该格所属月键 `YYYY-MM`(月份刻度定位;空位为 null) */
  month: string | null
  /**
   * ACT-06(HORIZON D8):`null` = 窗口内无数据日(透明占位);
   * `0` = 有记录的零活动日(level-0 弱底色)。两类此前同为实格不可辨。
   */
  calls: number | null
  /** 日 token 合计(RECTIFY_V1 T6.2;无数据日为 0) */
  tokens: number
  level: ActivityLevel
}

export interface ActivityMatrix {
  /** 列 = 周,每列为该周 7 日(周一→周日)的格子 */
  weeks: ActivityCell[][]
  /** 需要显示月份刻度的列索引 → 月键(取该列首个出现的新月) */
  monthLabels: Array<{ col: number, month: string }>
  /** 分级上下文透出:该账号窗口内非零日 calls 分位(无非零日 = null) */
  dist: ActivityDist | null
}

/** 当周往前推(含本周)共 `count` 周的周一日期序列(UTC_UI_V1 W4:本地日历日口径,
 * 与后端 tz_offset_minutes 聚合的本地日键同界;不再经 UTC 归一) */
export function weekStartsThrough(today: Date, count = ACTIVITY_WEEKS): Date[] {
  const local = new Date(today.getFullYear(), today.getMonth(), today.getDate())
  const dow = (local.getDay() + 6) % 7 // 周一=0
  const monday = new Date(local)
  monday.setDate(local.getDate() - dow)
  const weeks: Date[] = []
  for (let i = 0; i < count; i++) {
    const w = new Date(monday)
    w.setDate(monday.getDate() - 7 * i)
    weeks.push(w)
  }
  return weeks.reverse()
}

/**
 * 日明细 → 逐日贡献图矩阵(GitHub 式):列 = 周(近 52 周),行 = 周一→周日。
 * 日键为后端按 `tz_offset_minutes` 聚合的用户本地日(UTC_UI_V1 W4)。
 * 窗口外日期忽略;未来日期与窗口内无数据日均为占位(date/calls 分流,ACT-06);
 * 分级吃该账号 52 周非零日 calls 分位(V-8),而非人群常数阈值。
 */
export function aggregateByDay(
  daily: DailyRowLike[],
  today = new Date(),
): ActivityMatrix {
  const callsByDate = new Map<string, number>()
  const tokensByDate = new Map<string, number>()
  for (const row of daily) {
    // POLONIUM_V1 D1(令①/审计 NE-02):**纵深防御** —— 契约面已由 `dto_drift` 的
    // 手写出口采集面钉死(时间键 = wire 的 `date`),此处再挡一次:缺键/非字符串
    // 一律跳过该行,不得让一枚畸形点位把整块热力图炸成空白(旧形态
    // `row.date.slice` 对 undefined 抛 TypeError ⇒ 「网络异常」+ 板块空白)。
    if (typeof row.date !== 'string' || row.date === '') continue
    const key = row.date.slice(0, 10)
    callsByDate.set(key, (callsByDate.get(key) ?? 0) + row.calls)
    tokensByDate.set(key, (tokensByDate.get(key) ?? 0) + (row.total_tokens ?? 0))
  }
  // 分布上下文单点计算(V-8/HZ-07):52 周窗口内非零日 calls 的 p40/p70/p90
  const nonzero = [...callsByDate.values()].filter(v => v > 0).sort((a, b) => a - b)
  const dist: ActivityDist | null = nonzero.length > 0
    ? {
        p40: quantile(nonzero, 0.4),
        p70: quantile(nonzero, 0.7),
        p90: quantile(nonzero, 0.9),
      }
    : null
  const todayKey = localYmd(today)
  const weeks = weekStartsThrough(today).map((start) => {
    const cells: ActivityCell[] = WEEKDAYS.map((_weekday, r) => {
      const d = new Date(start)
      d.setDate(start.getDate() + r)
      const key = localYmd(d)
      // 未来日期:空位(date=null,不渲染方块)
      if (key > todayKey) {
        return { date: null, month: null, calls: null, tokens: 0, level: 0 }
      }
      // ACT-06:窗口内无记录 → 无数据日(calls=null,透明占位);
      // 有记录但 calls=0 → 零活动日(level-0 弱底色),两者从此可辨
      if (!callsByDate.has(key)) {
        return { date: key, month: key.slice(0, 7), calls: null, tokens: 0, level: 0 }
      }
      const calls = callsByDate.get(key)!
      const tokens = tokensByDate.get(key) ?? 0
      return { date: key, month: key.slice(0, 7), calls, tokens, level: activityLevel(calls, dist ?? undefined) }
    })
    return cells
  })
  // 月份刻度:每列首个格子所属月与前列不同 → 该列标注新月(跳过全空首列)
  const monthLabels: Array<{ col: number, month: string }> = []
  let prev = ''
  weeks.forEach((cells, col) => {
    const first = cells.find(c => c.date !== null)
    if (!first) return
    if (first.month !== prev) {
      // 首列若只含上月尾几天则不标注,避免刻度悬空
      if (col > 0 || Number(first.date!.slice(8, 10)) <= 7) {
        monthLabels.push({ col, month: first.month! })
      }
      prev = first.month!
    }
  })
  return { weeks, monthLabels, dist }
}
