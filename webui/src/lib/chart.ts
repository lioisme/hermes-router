/**
 * 图表轴域/刻度单源(ZIRCONIUM_V1 D4 / 审计 A-06,业主令④:
 * 「所有统计图都应当按数据自适应,而不是写死」)。
 *
 * 病灶(业主所见「Token 上限 485.2M 而峰值 1.172B」成因族):Token 视图
 * symlog 绘制域(log1p)+ `VisAxis :num-ticks="5"` 交给 d3 nice-step ——
 * nice 刻度**不保证顶刻度等于数据峰值**(顶刻度只是 ≤ 域上界的某个整数步),
 * 经 expm1 反变换后轴读起来像被钉死在 485.2M,数据到 1.172B 时图「失去意义」。
 *
 * 本模块的裁定:**域与刻度全部由数据派生,且顶刻度必达数据峰值的 nice 上界**。
 * * 线性轨:步长 = niceStep(max/4) 起步、必要时升档,顶值 = 4×step ≥ max
 *   ⇒ 刻度 [0..4]×step 全部整值;
 * * 对数轨(P6 拍板 symlog 维持):绘制域 [0, log1p(top)];刻度在**变换空间**
 *   均分(值空间均分会在 log 域挤成一团,大值段以下全空),**顶刻度 = 域上界**
 *   ⇒ 经 expm1 反变换后顶标签恰为 nice 上界(≥ 数据峰值);中间刻度的
 *   反变换值(如 485.2M)是对数刻度的诚实形态,不再是「假上限」;
 * * 唯一合法例外 = 成功率有界钉域 [0,100](比率语义,非数据自适应范畴)。
 */

/** 轴刻度集:绘制空间域 + 刻度位 + 顶刻度反变换值(判据用) */
export interface AxisScale {
  /** 绘制空间 Y 域(图表容器的 yDomain) */
  domain: [number, number]
  /** 绘制空间刻度位(VisAxis tickValues;顶位 = 域上界) */
  ticks: number[]
  /** 顶刻度在值空间的读数(线性轨 = 4×step;对数轨 = nice 上界;钉域轨 = 上界) */
  topValue: number
}

/** 值空间 nice 步长候选(1/2/2.5/5 × 10^n;2.5 档供 10^n 台阶间的密档) */
const NICE_STEPS = [1, 2, 2.5, 5] as const

/** ≥ v 的最小 nice 步长(零/负 → 1;空数据安全) */
export function niceStep(v: number): number {
  if (!(v > 0)) return 1
  const exp = Math.floor(Math.log10(v))
  const base = 10 ** exp
  for (const m of NICE_STEPS) {
    if (m * base >= v) return m * base
  }
  return 10 * base
}

/** ≥ maxValue 且可被 4 整除的 nice 上界(= 4×step,step 由 niceStep 升档保证) */
function niceQuadruple(maxValue: number): number {
  let step = niceStep(maxValue / 4)
  while (step * 4 < maxValue) step = niceStep(step * 4 + Number.EPSILON * step)
  return step * 4
}

/**
 * 线性轨(请求数等计数域):域 [0, 4×step],刻度 = [0..4]×step 全整值,
 * 顶刻度 ≥ 数据峰值。
 */
export function linearScale(maxValue: number): AxisScale {
  if (!(maxValue > 0)) {
    return { domain: [0, 1], ticks: [0, 0.25, 0.5, 0.75, 1], topValue: 1 }
  }
  const top = niceQuadruple(maxValue)
  const step = top / 4
  const ticks = [0, 1, 2, 3, 4].map(i => i * step)
  return { domain: [0, top], ticks, topValue: top }
}

/**
 * 对数轨(Token 等跨数量级域;P6 symlog 判例):绘制域 [log1p(niceFloor(min)),
 * log1p(nice 上界)],刻度在变换空间五等分(**顶位 = 域上界**)⇒
 * `expm1(顶刻度) = nice 上界` ≥ 数据峰值 —— 轴不再「读起来像被钉死」。
 * TOPAZ_V1 D8:下界随量自适应(`minValue` 与 0 同量级时仍取 0,保 symlog 原形)。
 */
export function logScale(maxValue: number, minValue = 0): AxisScale {
  if (!(maxValue > 0)) {
    return { domain: [0, 1], ticks: [0, 0.25, 0.5, 0.75, 1], topValue: 1 }
  }
  const top = niceQuadruple(maxValue)
  const drawnTop = Math.log1p(top)
  const min = Math.max(0, minValue)
  const drawnBottom = min > maxValue * 0.1 ? Math.log1p(niceFloor(min)) : 0
  const span = drawnTop - drawnBottom || drawnTop
  const ticks = [0, 0.25, 0.5, 0.75, 1].map(f => drawnBottom + f * span)
  return { domain: [drawnBottom, drawnTop], ticks, topValue: top }
}

/** 有界钉域(唯一合法例外:成功率 0..100,比率语义) */
export function percentScale(): AxisScale {
  return { domain: [0, 100], ticks: [0, 25, 50, 75, 100], topValue: 100 }
}

/** ≤ v 的最大 nice 值(nice 步长族的下取;v ≤ 0 → 0) */
function niceFloor(v: number): number {
  if (!(v > 0)) return 0
  const base = 10 ** Math.floor(Math.log10(v))
  let best = base
  for (const m of NICE_STEPS) {
    const cand = m * base
    if (cand <= v) best = cand
    else break
  }
  return best
}

/** ≥ v 的最小 nice 上界(以 niceStep(v/4) 为步长上取;v ≤ 0 → 0) */
function niceCeil(v: number): number {
  if (!(v > 0)) return 0
  const step = niceStep(v / 4)
  return Math.ceil(v / step) * step
}

/**
 * 自适应区间轨(TOPAZ_V1 D8 / V308;令⑨「非百分比纵轴按量自适应」):
 * 纵轴区间 = **nice(min)..nice(max)**,下界**不再恒锁 0** —— 高位窄幅数据
 * (如 tokens 全落在 1.0M–1.05M)在 0 基下被压成平线(差异丢失)。
 *
 * * **0 基保留策略(Q4 缺省 = 仅高位窄幅去 0 基)**:`min ≤ max×0.1`(min 与 0
 *   同量级)时回落既有 0 基线性轨 `linearScale`;否则走 `[niceFloor, niceCeil]`;
 * * 空数据 = 零域(不崩、不猜);百分比轨仍由 `percentScale` 钉 0–100(在册唯一例外);
 * * 禁写死上下限(ZIRCONIUM D4 自适应律延伸)。
 */
export function adaptiveScale(minValue: number, maxValue: number): AxisScale {
  if (!(maxValue > 0)) {
    return { domain: [0, 1], ticks: [0, 0.25, 0.5, 0.75, 1], topValue: 1 }
  }
  const min = Math.max(0, minValue)
  // 0 基保留:min 与 0 同量级 ⇒ 数据本就贴着轴底,去 0 基反而失真
  if (min <= maxValue * 0.1) return linearScale(maxValue)
  const lo = niceFloor(min)
  const hi = Math.max(niceCeil(maxValue), lo + 1)
  const span = hi - lo
  const ticks = [0, 1, 2, 3, 4].map(i => lo + (span * i) / 4)
  return { domain: [lo, hi], ticks, topValue: hi }
}

/**
 * 序列配色单源(MOLYBDENUM_V1 D16):`--chart-1..5` 按**序列**索引循环取色。
 * 柱件的多序列 accessor 色板与图外色点行必须同吃此式 —— 两侧各写一遍
 * `--chart-N` 就是「图例色 ≠ 柱色」的成因。
 */
export function chartSeriesColor(i: number): string {
  return `var(--chart-${(i % 5) + 1})`
}
