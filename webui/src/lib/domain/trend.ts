import type { UsagePoint, UsagePointMetrics } from '@/api'
import { t, type MessageKey } from '@/locales'
import { usagePointTime } from '@/lib/domain/usagePoint'
import { chartSeriesColor } from '@/lib/chart'

/**
 * HORIZON_V1 D9(REQ-07,取代 PINNACLE_V1 D7「tokens 3 线」与 NEXUS_V2 D6
 * 「四线共轴」):用量趋势 = 恰三视图:① 请求数(1 线);② 成功率(2 线,
 * [0,100] 钉域);③ Token 用量。
 *
 * **契约反转留痕(OBSIDIAN_V2 要求④,业主后令取代 HORIZON D9 的「三线」裁决)**:
 * D9 把 `total` 降级为 tooltip-only 派生行的理由是「symlog 下 total 与 prompt
 * 像素重合」—— 该成因要求 `prompt` 与 `total` **同时**在线集里,而现行线集含的是
 * 可加分区 `uncached_input`(= prompt − cached),重合条件并不存在。业主后令要求
 * 折线图直接呈现 全部/输入/输出/缓存 四指标,故 `total` 升回线集(第 1 线),
 * 旧的「派生汇总行」旁挂结构整体退役 —— 折线、图例、Tooltip 自此同源四条。
 *
 * 恒等式仍成立且可被单测锁死:`total = uncached_input + cached + completion`
 * (与后端 `shared/src/billing.rs` 的 uncached 口径同源,零契约膨胀)。
 *
 * 轴域拍板 P6 维持:Token 多线线性共轴必复现「输出线贴底」,symlog 绘制域
 * (log1p + expm1 反刻度)是唯一既保留绝对值语义又兼容零值补零桶的共轴解;
 * tooltip 恒吃 payload 原始值(成功率视图 0..1 直接 formatPercent,SPECTRUM
 * 双重换算教训不回潮)。TRD-05:空桶(calls=0,后端 success_rate=0.0 补零)
 * 视为无流量 —— 成功率/缓存命中率置 null,VisLine 对 null 默认断线
 * (fallbackValue 缺省 undefined),零流量不再画成 0% 视觉噪声。
 */
export type TrendView = 'requests' | 'successRate' | 'tokens'

/**
 * Token 四指标的最小数据形态(OBSIDIAN_V2 要求②:折线 Tooltip、图例、**表内
 * Token 单元格悬停**三处必须同词同序)。`UsagePointMetrics` 是本模块的输入契约
 * (POLONIUM_V1 D1:时间桶键由粒度决定,故趋势面只依赖**计量面**接口 —— 日/时点位都满足)。
 * `TOKEN_SERIES` 可直接作 `TREND_VIEWS.tokens` 的线集来源。
 */
export interface TokenPoint {
  prompt_tokens: number
  completion_tokens: number
  cached_tokens: number
  total_tokens: number
}

/** 单条 Token 序列:标签键 + 线色 + 取值器(悬停与折线共用同一取值器) */
export interface TokenSeries {
  /** payload/config 键 */
  key: string
  label: MessageKey
  color: string
  value: (p: TokenPoint) => number
}

/**
 * Token 四指标**唯一**定义(要求②④的单源本体)。序 = 呈现序:
 * 全部 → 输入(未命中缓存)→ 输出 → 缓存。
 */
export const TOKEN_SERIES: readonly TokenSeries[] = [
  {
    key: 'total_tokens',
    label: 'usageKpi.seriesTotal',
    color: 'var(--chart-1)',
    value: p => Number(p.total_tokens ?? 0),
  },
  {
    key: 'uncached_input',
    label: 'usageKpi.seriesUncachedInput',
    color: 'var(--chart-2)',
    value: p => uncachedInput(p),
  },
  {
    key: 'completion_tokens',
    label: 'usageKpi.seriesOutput',
    color: 'var(--chart-3)',
    value: p => Number(p.completion_tokens ?? 0),
  },
  {
    key: 'cached_tokens',
    label: 'usageKpi.seriesCached',
    color: 'var(--chart-4)',
    value: p => Number(p.cached_tokens ?? 0),
  },
]

/** 视图内单条序列:绘制值 accessor + tooltip/图例契约键(payload 字段名) */
export interface TrendSeries {
  /** config/payload 键(ChartTooltipContent 按 config 键过滤 payload 的契约键) */
  key: string
  label: MessageKey
  /** WO-141 令⑨:模型维序列的**纯文本呈现名**(模型名/「其它」;优先于 label 的 i18n 键) */
  modelLabel?: string
  /** 线色(主题令牌;视图内固定分配 --chart-1..4,NEXUS_V2 D5 拉开色距) */
  color: string
  /**
   * 绘制值:successRate 视图 ×100(轴域 0..100);null = 无流量桶(断线,
   * TRD-05);unovis NumericAccessor 本就允许返回 null。
   */
  value: (p: UsagePointMetrics) => number | null
}

/** 桶是否有流量(calls=0 的补零空桶 = 无流量,TRD-05 口径单源) */
function hasTraffic(p: UsagePointMetrics): boolean {
  return Number(p.calls ?? 0) > 0
}

/**
 * 未命中缓存的输入(prompt − cached,钳非负):与后端计费公式同源
 * (`shared/src/billing.rs`:`uncached = max(prompt − cached, 0)`;
 * 归一口径 prompt ⊇ cached,前端相减零契约膨胀,HORIZON D9 §5)。
 */
export function uncachedInput(p: TokenPoint): number {
  return Math.max(0, Number(p.prompt_tokens ?? 0) - Number(p.cached_tokens ?? 0))
}

/**
 * 缓存命中率(桶级):无流量桶 → null(断线,TRD-05);有流量而 prompt=0
 * → 0(除零 fail 安全,与后端聚合口径一致);prompt 含 cached,分母同源。
 */
export function cacheHitRate(p: UsagePointMetrics): number | null {
  if (!hasTraffic(p)) return null
  return p.prompt_tokens > 0 ? p.cached_tokens / p.prompt_tokens : 0
}

export const TREND_VIEWS: Record<TrendView, TrendSeries[]> = {
  requests: [
    {
      key: 'calls',
      label: 'usageKpi.kpiRequests',
      color: 'var(--chart-1)',
      value: p => Number(p.calls ?? 0),
    },
  ],
  successRate: [
    {
      key: 'success_rate',
      label: 'usageKpi.seriesRequestRate',
      color: 'var(--chart-1)',
      value: p => (hasTraffic(p) ? Number(p.success_rate ?? 0) * 100 : null),
    },
    {
      key: 'cache_hit_rate',
      label: 'usageKpi.seriesCacheRate',
      color: 'var(--chart-3)',
      value: (p) => {
        const r = cacheHitRate(p)
        return r === null ? null : r * 100
      },
    },
  ],
  // OBSIDIAN_V2 要求④:tokens 线集 = TOKEN_SERIES 四条(全部/输入/输出/缓存),
  // 与折线 Tooltip、图例、表内 Token 悬停同源(要求②)。
  tokens: [...TOKEN_SERIES],
}

/** 视图 → 切换控件标签(复用 usageKpi 单源键族,i18n 存在性门禁把关) */
export const TREND_VIEW_LABEL: Record<TrendView, MessageKey> = {
  requests: 'usageKpi.kpiRequests',
  successRate: 'usageKpi.metricSuccessRate',
  tokens: 'usageKpi.metricTokens',
}

/** 视图 tooltip 值格式化:成功率视图 = 百分比(payload 原始 0..1) */
export function trendViewPercentAxis(view: TrendView): boolean {
  return view === 'successRate'
}

/**
 * 视图派生数据行:cache_hit_rate(成功率视图)与 uncached_input(tokens 视图)
 * 非后端列,在此单源补齐 —— tooltip/crosshair 按 payload 字段渲染,派生列必须
 * 先行物化;字段声明序 = tooltip 行呈现序(三分区在前、派生 total 收尾)。
 */
export type TrendRow = UsagePointMetrics & {
  /** 桶键(POLONIUM_V1 D1:经 `usagePointTime` 归一 —— day=`date` / hour=`datetime`) */
  bucket: string
  uncached_input: number
  cache_hit_rate: number | null
}

export function toTrendRows(points: UsagePoint[]): TrendRow[] {
  return points.map(p => ({
    bucket: usagePointTime(p),
    calls: p.calls,
    uncached_input: uncachedInput(p),
    cached_tokens: p.cached_tokens,
    completion_tokens: p.completion_tokens,
    total_tokens: p.total_tokens,
    prompt_tokens: p.prompt_tokens,
    cache_hit_rate: cacheHitRate(p),
    success_count: p.success_count,
    error_count: p.error_count,
    success_rate: p.success_rate,
    cost: p.cost,
  }))
}

/**
 * 桶键 → epoch ms(UTC_UI_V1 W4):day 键 `YYYY-MM-DD` 按**本地零点**解析
 * (new Date 对 date-only 字面量按 UTC 解析,负偏移时区轴标签前移一天);
 * hour 串自带 RFC 3339 偏移后缀,直接解析。
 */
export function parseBucket(s: string | undefined): number {
  if (!s) return NaN
  const day = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s)
  if (day) return new Date(Number(day[1]), Number(day[2]) - 1, Number(day[3])).getTime()
  return new Date(s).getTime()
}

/**
 * LUMEN D2(业主要求①「X 轴时间重叠」)—— X 轴刻度挑选**唯一**实现。
 *
 * 根因三层。实测口径 = d3-scale(与本仓 `@unovis/ts` 同一实现,其 x 轴缺省
 * `scaleLinear` 跑在 epoch-ms 上,`core/xy-component/index.js:17`)吃现行
 * `num-ticks = min(8, max(2, N))`:
 *  ① **短窗重字**:N=2/3/4/5 天 → 刻度 2/4/6/7 枚而 nice-step 不足 48h,同一日历日
 *     被打两次(4 天窗实测 6 刻度含 3 对重字)。
 *  ② **刻度落非数据时刻**:实测各窗 offBucket == 刻度总数,小时粒度打出 `9/22 03:46`
 *     这种从未存在的桶(小时桶恒在整点)⇒ 轴与数据不同源。
 *  ③ **物理压盖**:刻度数只看 `num-ticks`、不看标签实占。小时标签 11 字 ≈104px 槽需求,
 *     而 560px / 8 = 70px ⇒ 必然相压(14 天窗同理 46.7 < 48);unovis 的碰撞隐藏缺省
 *     **关闭**(`components/axis/config.js:4` → `axis/index.js:265-270` 直接 return),故无兜底。
 *
 * 本函数一次修三层:候选**只从真实桶**取(②消灭,且桶序列内同日不可能出现两次),
 * 数量上限由「最长标签实占 + 强制留白」反推(③消灭),模板侧再开库的碰撞隐藏兜底。
 * 宽度入参为调用方 `minWidth` 式 —— 它是容器真实宽的**下界**,故此处保守低估刻度数
 * (宁少不叠),不量真实 DOM、不引 ResizeObserver。
 */
const AXIS_CHAR_PX = 8
/** 相邻刻度强制留白 = unovis `tickPadding` 缺省 8 + 呼吸位 8 */
const AXIS_TICK_GAP_PX = 16

export function pickAxisTicks(
  buckets: number[],
  labelOf: (v: number) => string,
  widthPx: number,
): number[] {
  const keys = buckets.filter(Number.isFinite)
  const n = keys.length
  if (n === 0) return []
  let chars = 1
  for (const b of keys) chars = Math.max(chars, labelOf(b).length)
  const max = Math.max(2, Math.floor(widthPx / (chars * AXIS_CHAR_PX + AXIS_TICK_GAP_PX)))
  if (n <= max) return keys
  const stride = Math.ceil(n / max)
  const out: number[] = []
  for (let i = 0; i < n; i += stride) out.push(keys[i]!)
  // 恒含末桶:覆盖上一名而非追加(追加会与其不足一个 stride ⇒ 可重叠)
  out[out.length - 1] = keys[n - 1]!
  return out
}

// ─── WO-141 令⑨:趋势分析对象 = 模型(前五 + 其它,共六对象)────────────────

/** group_by=model 的分组点位(wire 形态;桶键经 `usagePointTime` 归一) */
export type ModelSeriesPoint = {
  date?: string
  datetime?: string
  model: string
  calls: number
  total_tokens: number
}

/** 模型维指标(请求数视图 = calls;Token 用量视图 = total_tokens) */
export type ModelMetric = 'calls' | 'total_tokens'

/** 「其它」模型的线键(哨兵;图例以纯文本呈现,图标落站点兜底) */
export const OTHER_MODELS_KEY = '__other_models__'

/** 后端/历史载荷的哨兵别名(与 `GROUPED_MODEL_OTHER` 同义;绝不作为模型名呈现) */
const OTHER_MODEL_ALIASES = new Set(['other', 'unknown'])

/**
 * 模型名 → 图表线键:空串/空白/`other`/`unknown`/哨兵一律归入「其它」。
 * 后端已做同类归并,这里是**第二道闸**(旧载荷/缓存/直打点位同样不产空 label)。
 */
function modelKeyOf(p: ModelSeriesPoint): string {
  const name = typeof p.model === 'string' ? p.model.trim() : ''
  if (!name || name.toLowerCase() === OTHER_MODELS_KEY || OTHER_MODEL_ALIASES.has(name.toLowerCase()))
    return OTHER_MODELS_KEY
  return name
}

export interface ModelTrend {
  /** 图表线集(key = 模型名或 [`OTHER_MODELS_KEY`];呈现名走 `modelLabel`) */
  series: TrendSeries[]
  /** 每桶一行:bucket + 各线键数值(缺桶补 0 = 时间轴连续,与单值轨同律) */
  rows: Array<Record<string, number | string> & { bucket: string }>
}

/**
 * 窗口内按指标总量降序的前 N 模型 + 是否存在「其它」。
 * 同量按名升序 = 稳定序(切档/刷新图例不跳色);空名/哨兵**恒不入前 N**,
 * 只置 `hasOther`(其量在 `buildModelTrend` 并入「其它」线)。
 */
export function topModelNames(
  points: readonly ModelSeriesPoint[],
  metric: ModelMetric,
  take = 5,
): { top: string[], hasOther: boolean } {
  const totals = new Map<string, number>()
  let hasOther = false
  for (const p of points) {
    const name = modelKeyOf(p)
    if (name === OTHER_MODELS_KEY) {
      hasOther = true
      continue
    }
    const raw = Number(p[metric] ?? 0)
    const v = Number.isFinite(raw) ? raw : 0
    totals.set(name, (totals.get(name) ?? 0) + v)
  }
  const sorted = [...totals.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
  return {
    top: sorted.slice(0, take).map(e => e[0]),
    hasOther: hasOther || sorted.length > take,
  }
}

/**
 * 分组点位 → 图表线集 + 数据行(令⑨:像「全部/输入/输出/缓存」那样把模型
 * 展示在图表上方,前五 + 其它共六对象;色板 = `chartSeriesColor` 单源)。
 * `TrendSeries.label` 类型是 i18n 键,模型名的呈现名走 `modelLabel`(纯文本,
 * 恒非空:空名/哨兵已在上游归入「其它」)。
 */
export function buildModelTrend(
  points: readonly ModelSeriesPoint[],
  metric: ModelMetric,
  take = 5,
): ModelTrend {
  const { top, hasOther } = topModelNames(points, metric, take)
  const keys = [...top, ...(hasOther ? [OTHER_MODELS_KEY] : [])]
  const bucketAt = (p: ModelSeriesPoint): string => usagePointTime(p as unknown as UsagePoint)
  const buckets = [...new Set(points.map(bucketAt))].sort(
    (a, b) => parseBucket(a) - parseBucket(b),
  )
  const sums = new Map<string, number>()
  for (const p of points) {
    const name = modelKeyOf(p)
    const key = name !== OTHER_MODELS_KEY && top.includes(name) ? name : OTHER_MODELS_KEY
    const k = `${bucketAt(p)}\u0000${key}`
    const raw = Number(p[metric] ?? 0)
    sums.set(k, (sums.get(k) ?? 0) + (Number.isFinite(raw) ? raw : 0))
  }
  const rows = buckets.map((b) => {
    const row: Record<string, number | string> & { bucket: string } = { bucket: b }
    for (const k of keys) row[k] = sums.get(`${b}\u0000${k}`) ?? 0
    return row
  })
  const series: TrendSeries[] = keys.map((k, i) => ({
    // label = i18n 兜底(图例/TrendChart 优先取 modelLabel 纯文本;类型必需)
    key: k,
    label: 'usageKpi.seriesModel',
    modelLabel: k === OTHER_MODELS_KEY ? t('usageKpi.seriesOtherModels') : k,
    color: chartSeriesColor(i),
    value: p => Number((p as unknown as Record<string, number>)[k] ?? 0),
  }))
  return { series, rows }
}
