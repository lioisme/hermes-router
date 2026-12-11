/**
 * 数值展示三轨(UI_V4 D1/D2 基线 + VANTAGE_V1 D2 轴轨改单位化):
 * - formatAxisQty 轴刻度轨:折线图 Y 轴,缩写带单位(K/M/B/T,至多 1 位小数);
 * - formatQty     量值缩写轨:KPI 卡/tooltip 等大数场景,≥1e6 缩写为 M/B/T,
 *                 其余千分位;
 * - 表格明细精确千分位用 lib/money.ts#formatNumber(禁缩写,可读全值)。
 * 旧「formatTick 千分位轴轨」已随 VANTAGE D2 退役(轴上禁出现未缩写的长串)。
 *
 * **NU-02:两轨共用同一张阶梯**(单位表、升档判据、顶档只有一份)。旧形态各写一份,
 * 结果 `formatQty` 少了 `T` 档 ⇒ 万亿级 token 量在 KPI 卡上印成 `1,000B` / `4,200B`,
 * 正是 VANTAGE D2 在轴上明令禁掉的「四位串」。两轨仅存的差别是**起缩点与小数位**,
 * 且各有业主明令背书(轴:一律单位化 + 至多 1 位;KPI:≥1e6 才缩写),不是漂移。
 */

import { numberLocale } from './locale'
import { tokenUnitMode } from './tokenUnits'
import { EMPTY_VALUE } from './format'

/** 英文制式阶梯(K/M/B/T)。 */
const UNITS_EN = [
  { div: 1e3, suffix: 'K' },
  { div: 1e6, suffix: 'M' },
  { div: 1e9, suffix: 'B' },
  { div: 1e12, suffix: 'T' },
] as const

/** 中文制式阶梯(千/万/亿/万亿,按 10^4 分节)。 */
const UNITS_ZH = [
  { div: 1e3, suffix: '千' },
  { div: 1e4, suffix: '万' },
  { div: 1e8, suffix: '亿' },
  { div: 1e12, suffix: '万亿' },
] as const

function unitsFor(mode: 'en' | 'zh'): readonly { div: number, suffix: string }[] {
  return mode === 'zh' ? UNITS_ZH : UNITS_EN
}

/** 缩写档的数字部分唯一写法:制式与尾零一并交 Intl(NU-01)。
 *  旧形态 `toFixed(n)` + 手写 `trimZeros` 有两条硬伤 —— ① `toFixed` 恒产小数点 `.`,
 *  pt 用户读 "1.5M" 里的点是**千分位**;② 去尾零本不需自己实现(Intl 缺省就去)。 */
function compact(value: number, digits: number): string {
  return new Intl.NumberFormat(numberLocale(), { maximumFractionDigits: digits }).format(value)
}

/**
 * 唯一阶梯:取「缩放后仍 < 999.5」的最小档(升档判据 ⇒ 四舍五入永不写出 `1000K`
 * 式四位串),高于顶档则停在顶档。`from` 以下的**起缩点**由各轨自己判(见两枚公开
 * 函数:轴 = 999.5 先行升档、KPI = 到 1e6 才缩,两者都是有主人的字面阈值,不该糊进
 * 同一个参数里),本函数只管「从哪一档开始往上数」。
 *
 * **单位不本地化**同为在册决定:`Intl compact` 实测把 zh/ja 换成 万/亿/兆(四位一节)、
 * ko 换成 천/만、pt 换成 `1,5 mil`(本地探针全表),既改分组基又改宽度,
 * 而轴的刻度枚数预算按标签字符数估(LUMEN D2)⇒ 与 VANTAGE D2 的「一律 K/M/B/T
 * 单位化」正面冲突。K/M/B/T 在此是**计量单位记号**,与 `kg`/`ms` 同列,
 * 不属 DA-03 那类「没翻译的词」。
 */
function ladder(value: number, from: number, digits: number, units: readonly { div: number, suffix: string }[]): string {
  const abs = Math.abs(value)
  let cap: { div: number, suffix: string } | undefined
  for (const unit of units) {
    if (unit.div < from) continue
    cap = unit
    if (abs < unit.div * 999.5) return `${compact(value / unit.div, digits)}${unit.suffix}`
  }
  // 走完一圈 = 顶档之上无处可升 ⇒ 停在顶档(1e15 → `1,000T`,界外行为由 number.spec 钉)
  if (!cap) return compact(value, digits)
  return `${compact(value / cap.div, digits)}${cap.suffix}`
}

/** 量值缩写轨:≥1e6 起缩,单位同阶梯 ⇒ 1.062e9 → `1.062B`、1e12 → `1T`。
 *  ZENITH_V1 D3:null/undefined/NaN → '0'(数值禁 null 占位,加载态用 Skeleton) */
export function formatQty(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return '0'
  const mode = tokenUnitMode.value
  // 英文起缩点 1e6(UI_V4 D1);中文从 1e4 起缩(万)。
  const from = mode === 'zh' ? 1e4 : 1e6
  if (Math.abs(value) < from) return compact(value, 3)
  return ladder(value, from, 3, unitsFor(mode))
}

/** 轴刻度单位轨(VANTAGE_V1 D2,业主要求②):折线图 Y 轴一律带单位缩写,
 *  禁「数字有多长写多长」。至多 1 位小数 + 去尾零,覆盖 K/M/B/T 四档:
 *  999.6→`1K`、1500→`1.5K`、30000000→`30M`、1.062e9→`1.1B`。
 *  千以下不缩写(整数直出,非整数留 1 位小数),避免 `0.8K` 这类读不出的形态。 */
export function formatAxisQty(value: number): string {
  if (!Number.isFinite(value)) return ''
  // 起缩点取 999.5 而非 1000:1 位小数下 999.6 必须升成 `1K`,禁写出四位串
  if (Math.abs(value) < 999.5) return compact(value, 1)
  return ladder(value, 1e3, 1, unitsFor(tokenUnitMode.value))
}

/** WO-149 令③(业主令③):字节量轨 —— 流量 KPI 卡专用。1024 进制
 *  B/KiB/MiB/GiB/TiB,1 位小数去尾零;空值 = —。与 token 缩写轨分立:
 *  字节是二进制语义,禁复用 1e3 阶梯(K/M/B/T 会与 KiB/MiB 混读)。 */
export function formatBytes(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return EMPTY_VALUE
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'] as const
  let v = value
  let u = 0
  while (Math.abs(v) >= 1024 && u < units.length - 1) {
    v /= 1024
    u += 1
  }
  const n = u === 0 ? Math.round(v) : Math.round(v * 10) / 10
  return `${n} ${units[u]}`
}
