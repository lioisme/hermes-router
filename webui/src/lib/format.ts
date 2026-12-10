import { t } from '@/locales'
import { numberLocale } from './locale'

/** RHODIUM_V1 D9(业主要求⑨ · 不变量 V58):无值指标的中性占位单源。
 *  指标行**恒在**,缺值只把值轨换成占位符 ⇒ 禁止用 `v-if` 删行删卡(身份/状态
 *  不同却看到不同指标集 = 业主点名缺陷)。 */
export const EMPTY_VALUE = '—'

/** GALLIUM_V1 D11.3(V-015②):钱包流水正负着色单源。
 *  FRANCIUM_V1 D1(令③):方向色改判为红涨绿跌(收入红 / 支出绿),委托 `lib/tone.ts`。 */
export { amountToneOf } from './tone'

/**
 * 日期时间显示轨 = `Intl.DateTimeFormat` 的字段投影(STACK_V1 DA-02 · C-04)。
 *
 * **契约不变**:`yyyy-MM-dd HH:mm:ss`、与浏览器语言环境无关(HARMONY_V1 D5 的全站
 * 唯一时间形态)。改的是**实现位** —— 旧形态把「本地时区的年月日秒换算 + 补零」又
 * 手写了一遍;而同一件事的**第二份实现**确实长在了 `lib/activity.ts`(日键手搓),
 * 两份会漂。
 *
 * 载体取 `en-GB` + `hourCycle: 'h23'`:CLDR 里「拉丁数字 + 公历 + 六字段全给」的最小
 * 锚定档,任何语种下同串(`hour12: false` 有 `24:xx` 陷阱,勿用)。取 `formatToParts`
 * 而非 `format()`,因为 `en-GB` 的缺省字段序是 `d/m/y` —— 要的是**字段**不是**排版**。
 *
 * 实测(探针 `scripts/validation/da02_intl_probe.mjs`):5 000 枚随机 instant 与旧手搓
 * **逐字节相等**,含午夜 / `23:59:59` / 闰日 / DST 两侧 / 公元 99·999·10000 年
 * (ICU 对不足四位之年不补零,与手搓同形)。格式化器**常驻单例**:每枚
 * `new Intl.DateTimeFormat` ≈36µs,一张 100 行表要 200 次调用 ≈7ms;缓存后 ≈0.6ms。
 */
const DISPLAY_FORMAT = new Intl.DateTimeFormat('en-GB', {
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hourCycle: 'h23',
})

/** 本地时区 Date → 六字段的两枚常用组合(全仓唯一取用处) */
function localParts(d: Date): { date: string, hm: string, time: string } {
  let y = '', mo = '', da = '', h = '', mi = '', se = ''
  for (const part of DISPLAY_FORMAT.formatToParts(d)) {
    switch (part.type) {
      case 'year': y = part.value; break
      case 'month': mo = part.value; break
      case 'day': da = part.value; break
      case 'hour': h = part.value; break
      case 'minute': mi = part.value; break
      case 'second': se = part.value; break
      default: break
    }
  }
  return { date: `${y}-${mo}-${da}`, hm: `${h}:${mi}`, time: `${h}:${mi}:${se}` }
}

/** 本地时区 Date → `yyyy-MM-dd HH:mm:ss` */
function formatLocal(d: Date): string {
  const { date, time } = localParts(d)
  return `${date} ${time}`
}

/**
 * 秒 → 人话时长(RHODIUM_V1 D3,业主要求③):额度窗口时长轨唯一实现。
 *
 * 旧形态在 `PlansPortalPage.windowLabel` 与 `PlanEditPage.humanizeWindow` 各写一份
 * 同构阶梯(且都硬编码 86400/3600 魔数)⇒ 两处措辞会漂。
 *
 * 单位串交 `Intl` 的 **unit 轨**(STACK_V1 DA-03):此前直出 `d/h/m`,在 ja/ko/pt 下
 * `m` 既像分也像米、`d` 是纯英文缩写 ⇒ 破折号之外第二处「没翻译的界面文本」。
 * 实测取 `unitDisplay:'long'` 而非 `narrow`/`short`:`narrow` 在 en/ja 仍给 `1d/1h`
 * (正是本条要消的歧义),`short` 在 pt 给 `1 h`、en 给 `1 hr`;`long` 五语全拼
 * (zh `1天 1小时` / ja `1 日 1 時間` / ko `1일 1시간` 与 short 同形,en `1 hour`、
 * pt `1 hora` 才真叫翻译)。台账原方写的 `RelativeTimeFormat` **不采纳** ——
 * 它必带时态介词("3 天前 / 3 days ago"),时长没有"相对何时"。
 */
function durationUnit(n: number, unit: 'day' | 'hour' | 'minute'): string {
  return new Intl.NumberFormat(numberLocale(), { style: 'unit', unit, unitDisplay: 'long' }).format(n)
}

export function durationFromSeconds(seconds: number): string {
  const d = Math.floor(seconds / 86_400)
  const h = Math.floor((seconds % 86_400) / 3_600)
  const m = Math.round((seconds % 3_600) / 60)
  if (d > 0) return h > 0 ? `${durationUnit(d, 'day')} ${durationUnit(h, 'hour')}` : durationUnit(d, 'day')
  if (h > 0) return m > 0 ? `${durationUnit(h, 'hour')} ${durationUnit(m, 'minute')}` : durationUnit(h, 'hour')
  return durationUnit(m, 'minute')
}

/** 后端时间为 RFC3339 UTC（如 2026-09-04T12:34:56Z），展示为用户本地时区的
 *  `yyyy-MM-dd HH:mm:ss`(HARMONY_V1 D5/R8:格式统一 + 时区自适应) */
export function formatDateTime(rfc3339: string | null | undefined): string {
  if (!rfc3339) return EMPTY_VALUE
  const d = new Date(rfc3339)
  if (Number.isNaN(d.getTime())) return rfc3339
  return formatLocal(d)
}

export function formatDate(rfc3339: string | null | undefined): string {
  if (!rfc3339) return EMPTY_VALUE
  const d = new Date(rfc3339)
  if (Number.isNaN(d.getTime())) return rfc3339
  return localParts(d).date
}

/** 本地 Date → RFC3339 UTC 秒级（与后端 created_at 字典序比较兼容） */
export function toRfc3339Utc(d: Date): string {
  return d.toISOString().replace(/\.\d{3}Z$/, 'Z')
}

/** FERRUM_V1 D7:UTC epoch **秒** → 本地时间显示串(提现单时间戳的单一转换点;
 *  与 `formatDateTime` 同为六字段本地时区口径)。 */
export function formatEpochSeconds(epochSec: number | null | undefined): string {
  if (epochSec === null || epochSec === undefined || !Number.isFinite(epochSec)) return EMPTY_VALUE
  return formatDateTime(toRfc3339Utc(new Date(epochSec * 1000)))
}

/** 日期选择器值（yyyy-MM-dd）→ 当地当日 00:00 的 RFC3339；date_to 需要当日 23:59:59 */
export function dayStartRfc3339(ymd: string): string {
  const d = new Date(`${ymd}T00:00:00`)
  return toRfc3339Utc(d)
}

export function dayEndRfc3339(ymd: string): string {
  const d = new Date(`${ymd}T00:00:00`)
  d.setHours(23, 59, 59, 999)
  return toRfc3339Utc(d)
}

/** 本地 Date → `yyyy-MM-dd`(本地日;日期选择器默认值/区间等输入语义用,
 *  替换各页 `toISOString().slice(0,10)` 的 UTC 日旁路) */
export function localYmd(d: Date): string {
  return localParts(d).date
}

/** CREST_V1 D9(业主要求⑨):日期区间选择器统一缺省 = 当天向前共一周
 *  (`today-6 .. today`,与 `7d` 预设档同源),取代旧 AURUM D12「今天..今天」单日线。
 *  全部自定义区间轨(趋势卡/账单/管理台用量/提供商用量)挂载即预填此窗口。
 *  `lookbackDays` 仅供显式更宽缺省的版面覆写(FORGE_V1 D11 逐模型分析 = 29 天,
 *  业主拍板 FG-5「近 30 天」)—— 日期算术仍单源,禁版面各自手写。 */
export function defaultRangeYmd(lookbackDays = 6): { from: string, to: string } {
  const to = new Date()
  const from = new Date()
  from.setDate(to.getDate() - lookbackDays)
  return { from: localYmd(from), to: localYmd(to) }
}

/** VANTAGE_V1 D1(业主要求①):用量明细窗口 = 最近一周(含今天共 7 天)。
 *  窗口轨 = `defaultRangeYmd(USAGE_DETAIL_DAYS - 1)`;标题天数直读本常量,
 *  禁版面各自手写 6/7(日期算术单源纪律同上)。 */
export const USAGE_DETAIL_DAYS = 7

/** 明细窗口的 `[from, to]`(今天向前共 `USAGE_DETAIL_DAYS` 天,VANTAGE D1) */
export function detailRangeYmd(): { from: string, to: string } {
  return defaultRangeYmd(USAGE_DETAIL_DAYS - 1)
}

/**
 * 单请求输出速度(PLATINUM_V2 D6 / ADR-PT-07;与后端 `/api/v1/admin/usage/speed` 同门槛)。
 *
 * `generation_ms = latency − ttft`;仅当 completion ≥ 100 且 generation ≥ 100ms
 * 才给值(短生成的分片抖动会让速度失真)。null = 样本不足,呈现层显示 `—`。
 */
export function tokensPerSecond(
  completion: number | null | undefined,
  latency: number | null | undefined,
  ttft: number | null | undefined,
): number | null {
  if (completion == null || latency == null || ttft == null) return null
  const generation = latency - ttft
  if (completion < 100 || generation < 100) return null
  return completion / (generation / 1000)
}

export function formatLatency(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return EMPTY_VALUE
  return t('logs.latencyMs', { ms })
}

/** HARMONY_V1 D5/F23:成功率单源(0..1 → 百分比字符串;替换四处手写 toFixed)。
 *  UNTRITRIUM 批4:分母 0 = null ⇒ '—'(没量不伪装成 0%,ZENITH D3「null → '0%'」退役) */
/** NU-01:百分比走 `style: 'percent'` 而非「乘 100 再拼 `%'`」——
 *  后者把小数点硬成 `.`(pt 读 "96.3%" 里的点是千分位),且符号位置由不得 CLDR。
 *  缺省档仍是 1 位小数(与旧串逐字同形),null/NaN → '—'。 */
export function formatPercent(ratio: number | null | undefined, digits = 1): string {
  if (ratio === null || ratio === undefined || Number.isNaN(ratio)) return EMPTY_VALUE
  return new Intl.NumberFormat(numberLocale(), {
    style: 'percent',
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  }).format(ratio)
}

/** SPECTRUM_V1 D2:成功率轴刻度单源 —— 入参已是百分比数值(0..100,yAccessor 已
 *  乘 100),输出整百分比(如 "96%"),替换趋势卡此前误用 formatTick 的无后缀缺陷。
 *  NU-01:整档也过 locale(轴上出现小数时不得硬出 `.`)。 */
export function formatAxisPercent(v: number): string {
  return formatPercent(v / 100, 0)
}

/** 图表轴标签单源(D5/F23③):`M/D` 或 `M/D HH:mm`(替换 UsageTrendCard 手写 Intl)。
 *  **DA-02 刻意决定的范围外一件**:月日不补零、序为 `M/D` —— 轴标签是图表几何的一部
 *  分(`pickAxisTicks` 的枚数预算按标签字符数估),locale 化会改宽度并让既算的预算与
 *  实际不符;而"没翻译的界面文本"这条判据在这里不成立(`9/4` 无词、无英文缩写)。
 *  时分侧仍走 `localParts`(补零是 `HH:mm` 的契约,不该手搓)。 */
export function formatAxisDay(d: Date): string {
  return `${d.getMonth() + 1}/${d.getDate()}`
}

export function formatAxisHour(d: Date): string {
  return `${formatAxisDay(d)} ${localParts(d).hm}`
}

/** 日粒度字段的日历日展示(UTC_UI_V1 W4):订阅 start/end_date 等按"所选日历日"
 * 语义存储(本地日 → UTC 零点),展示取 RFC3339 前 10 位原样呈现,不做时区换算
 * —— 否则负偏移用户会把所选日期看成前一天。 */
export function formatDateOnly(rfc3339: string | null | undefined): string {
  if (!rfc3339) return EMPTY_VALUE
  const m = /^(\d{4}-\d{2}-\d{2})/.exec(rfc3339)
  return m?.[1] ?? rfc3339
}

/**
 * 吞吐显示(WO-126 D6 令⑥;WO-141 令④ 单位词入 i18n 轨):tokens/s 一位小数;
 * null = 「—」。与 `formatLatency` 同范式 —— 单位串由词表出,禁模板手拼英文单位。
 */
export function formatThroughputTps(tps: number | null | undefined): string {
  return tps == null ? EMPTY_VALUE : t('models.throughputTps', { v: tps.toFixed(1) })
}
