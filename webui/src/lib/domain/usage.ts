import type { UsageSummary, UsageSummaryEnvelope } from '@/api'

/** WO-151(业主令②):summary 取**调用侧全量单形** —— `direction=all`(含缺省)
 *  信封取 `total`(消费 + own 明细轨单源;生产行不计防双计),单形响应原样返回。
 *  看板 KPI 的唯一取数口(禁各页自解信封)。 */
export function summaryCallSide(s: UsageSummary | UsageSummaryEnvelope): UsageSummary {
  return 'total' in s ? s.total : s
}

/**
 * APOGEE_V1 D2.5:用量查询参数与时区取点单源。
 *
 * 背景(E14 口径散点):`-new Date().getTimezoneOffset()` 曾散落六处
 * (UsagePortalPage 三处 / console/UsageAdminPage 两处 / UsageTrendCard 一处),而
 * UserProfilePage、BillingPage 零 tz —— 同一后端
 * `UsageSpec` 谓词被参集撕开,提供商用量页日界退化为 UTC,与管理台不可对账。
 *
 * 本模块是全站**唯一**的时区取点与参集构造处(AP18 断言守护:除本文件外
 * 任何位置出现 `getTimezoneOffset()` 即审计 FAIL)。后端契约见
 * `历史任务书` 附录 D.1:
 *
 *   from/to(**UTC epoch 整数秒**,`to` 排他;SELENIUM_V1 D6/V178 取代 YMD 入参)
 *   | tz_offset_minutes(-840..840)
 *   | granularity=hour|day | group_by=… | page/page_size
 *
 * 语义:`tz_offset_minutes` 为**相对 UTC 的分钟偏移,东为正**(与
 * `getTimezoneOffset()` 符号相反),后端据此折算本地日界与桶键。
 */
/** 后端用量区间/筛选参数(统一形态;`tz_offset_minutes` 恒有值)。 */
export interface UsageFilterParams {
  user_id?: number | string
  username?: string
  virtual_model?: string
  status?: 'success' | 'error'
  channel_id?: number
  physical_model_id?: number
  credential_id?: number
  /** SELENIUM_V1 D6(V178):本地日历日折算出的 UTC epoch 秒界(`to` 排他) */
  from?: number
  to?: number
  tz_offset_minutes: number
  /** DA-04:区间的切换点日程(有两侧界才有值;缺省 = 恒定偏移 = 旧契约) */
  tz_transitions?: string
  /** ZINC_V1 D2b(令②):`consumed` | `produced` | `all` —— 方向轴(明细轨)。
   *  管理端缺省 = 全量(不落参);用户端缺省 = 消费(后端缺省,前端不落参即等价)。 */
  direction?: 'consumed' | 'produced' | 'all'
  /** WO-141 令⑫:模型档位(类型;normal/test/free) */
  model_tier?: string
}

/** camelCase 形态(既有 `usageTimeseriesRange` 等 API 签名消费)。 */
export interface UsageFilterParamsCamel {
  userId?: number | string
  username?: string
  virtualModel?: string
  status?: 'success' | 'error'
  channelId?: number
  physicalModelId?: number
  credentialId?: number
  from?: number
  to?: number
  tzOffsetMinutes: number
  /** DA-04:同 `tz_transitions`(camel 形态;API 层落参时转 `tz_transitions`) */
  tzTransitions?: string
  /** ZINC_V1 D2b(令②):同 `direction`(camel 形态) */
  direction?: 'consumed' | 'produced' | 'all'
  /** WO-141 令⑫:模型档位(camel 形态) */
  modelTier?: string
}

/** 参集输入(全可选;空值/空串一律不落参,与后端「缺省 = 不限」对齐)。 */
export interface UsageFilterOptions {
  model?: string
  /** WO-141 令⑫:模型档位(类型;normal/test/free) */
  modelTier?: string
  status?: 'success' | 'error'
  dateFrom?: string
  dateTo?: string
  userId?: number | string
  username?: string
  channelId?: number
  physicalModelId?: number
  credentialId?: number
  /** 缺省 = 浏览器本地时区(经 {@link usageTzOffset} 单源);显式传 = 覆盖 */
  tzOffsetMinutes?: number
  /**
   * SILICON_V1 D4:「近 24 小时」这类**滚动窗**的显式 UTC epoch 秒区间
   * (`to` 排他)。给出时优先于 `dateFrom`/`dateTo`(日历日),且切换点日程
   * 走 {@link usageTzTransitionsEpoch}。两枚须同时给(半给 = 忽略)。
   */
  fromEpoch?: number
  toEpoch?: number
  /**
   * ZINC_V1 D2b（第八十一次业主令②）：方向轴（明细轨）。
   * `'all'` = 显式全量（**要落参**：把「全量」与「不筛」分开，后端可审计）；
   * `undefined` = 不落参（走该域的后端缺省）。
   */
  direction?: 'consumed' | 'produced' | 'all'
}

/**
 * 当前浏览器时区相对 UTC 的分钟偏移(**东为正**,即后端 `tz_offset_minutes`)。
 *
 * 全站唯一取点:每次调用即时求值(而非模块级快照),夏令时切换后无需刷新页面
 * 即取到正确偏移。返回值恒在 `-840..=840`(后端校验域)。
 */
export function usageTzOffset(): number {
  return -new Date().getTimezoneOffset()
}

/** 切换点搜索的采样步长(6h:任何真实时区的 DST 切换都不可能在两个采样点之间出现多次) */
const TZ_SAMPLE_SECONDS = 6 * 3_600
/** 与后端 `TzRules::MAX_STEPS` 同值:超出即视为「这把尺子不适用」,回落单偏移 */
const TZ_MAX_TRANSITIONS = 8

/**
 * 查询区间的**切换点日程**(DA-04;后端 `tz_transitions="epoch:off[,epoch:off]"`)。
 *
 * 为什么要它:`tz_offset_minutes` 是**一个瞬时**的偏移,套整段区间时,只要区间跨过
 * 夏令时切换,前后半段的本地日界与小时桶就统一错一小时(pt/en/ja/ko 用户每年两次命中,
 * 且切换日那天只有 23 或 25 小时,恒定偏移结构上表达不出来)。
 *
 * 为什么在客户端算:时区数据库在这里(浏览器 `Date#getTimezoneOffset` 就是平台自带的
 * IANA 实现),而服务端的第一性约束是「仅 UTC、零本地时区推断」(R13/V2)——
 * 让它吃一份纯整数日程,比给它装一本时区库更合规,也零新依赖。
 *
 * 语义:首项恒为 `(区间起点, 当时生效偏移)` ⇒ 起点之后的每一段都被钉住,
 * 与 `tz_offset_minutes`(基准)是否同值无关。无显式两侧界(全期)= 不上送,
 * 行为退回旧契约(单偏移近似),不做无界采样。
 *
 * `offsetAt` 可注入 = 判据能在任何宿主时区里跑(测的是算术,不是本机钟)。
 */
export function usageTzTransitions(
  dateFrom: string | undefined,
  dateTo: string | undefined,
  base: number = usageTzOffset(),
  offsetAt: (d: Date) => number = d => -d.getTimezoneOffset(),
): string {
  const from = dateFrom ? Date.parse(`${dateFrom}T00:00:00`) / 1000 : Number.NaN
  const to = dateTo ? Date.parse(`${dateTo}T23:59:59`) / 1000 : Number.NaN
  if (!Number.isFinite(from) || !Number.isFinite(to) || to <= from) return ''
  return usageTzTransitionsEpoch(from, to, base, offsetAt)
}

/**
 * 同 {@link usageTzTransitions},但吃**显式 UTC epoch 秒区间**(SILICON_V1 D4)。
 *
 * 存在理由:「近 24 小时」是**滚动窗**(`now-86400 .. now`),没有对应的本地日历日,
 * 故 YMD 版无从表达。日历算术**仍只有一份**(上面的 YMD 版委托到本函数),
 * 禁第二份采样/二分实现;R13「后端仅 UTC」不破(仍是纯整数日程)。
 */
export function usageTzTransitionsEpoch(
  from: number,
  to: number,
  base: number = usageTzOffset(),
  offsetAt: (d: Date) => number = d => -d.getTimezoneOffset(),
): string {
  if (!Number.isFinite(from) || !Number.isFinite(to) || to <= from) return ''
  const steps: Array<[number, number]> = []
  let cursor = from
  const pin = offsetAt(new Date(from * 1000))
  let prev = pin
  steps.push([Math.floor(from), pin])
  // 二分找「第一个偏移不等于 prev 的秒」(6h 窗内 ≤ 13 次)
  const boundary = (lo: number, hi: number): number => {
    let a = lo
    let b = hi
    while (b - a > 1) {
      const mid = Math.floor((a + b) / 2)
      if (offsetAt(new Date(mid * 1000)) === prev) a = mid
      else b = mid
    }
    return b
  }
  while (cursor + TZ_SAMPLE_SECONDS <= to) {
    cursor += TZ_SAMPLE_SECONDS
    const off = offsetAt(new Date(cursor * 1000))
    if (off !== prev) {
      const at = boundary(cursor - TZ_SAMPLE_SECONDS, cursor)
      steps.push([at, off])
      if (steps.length > TZ_MAX_TRANSITIONS) return ''
      prev = off
    }
  }
  // 末样本之后再探一次:切换正好落在采样栅格之后时也要钉住
  const tail = offsetAt(new Date(to * 1000))
  if (tail !== prev) {
    const at = boundary(cursor, to)
    steps.push([at, tail])
    if (steps.length > TZ_MAX_TRANSITIONS) return ''
  }
  // 全程恒定且等于基准偏移 ⇒ 不上送(语义与单偏移完全相同,少一枚参数少一处噪声)
  if (steps.length === 1 && pin === base) return ''
  return steps.map(([at, off]) => `${at}:${off}`).join(',')
}

/** 本地日历日(`YYYY-MM-DD`)→ 该日零点的 UTC epoch 秒;空/非法 → undefined。 */
export function dayStartEpoch(ymd?: string): number | undefined {
  const v = ymd?.trim()
  if (!v) return undefined
  const ms = Date.parse(`${v}T00:00:00`)
  return Number.isNaN(ms) ? undefined : Math.floor(ms / 1000)
}

/** 本地日历日的**排他**右界(次日零点)—— 与旧 date-only 闭区间逐秒等价。 */
export function dayEndExclusiveEpoch(ymd?: string): number | undefined {
  const start = dayStartEpoch(ymd)
  return start === undefined ? undefined : start + 86_400
}

function trimmed(value: string | undefined): string | undefined {
  const s = value?.trim()
  return s ? s : undefined
}

/**
 * 构造统一用量参集(snake_case 形态;后端 `UsageSpec` 直接消费)。
 *
 * 空串/undefined 一律剔除(不落 `from=` 空参);`tz_offset_minutes`
 * 恒存在 —— 这是「三页零 tz 口径分叉」退役的关键。
 */
export function usageFilters(opts: UsageFilterOptions = {}): UsageFilterParams {
  const dateFrom = trimmed(opts.dateFrom)
  const dateTo = trimmed(opts.dateTo)
  const base = opts.tzOffsetMinutes ?? usageTzOffset()
  const rolling = opts.fromEpoch !== undefined && opts.toEpoch !== undefined
  return {
    user_id: opts.userId,
    username: trimmed(opts.username),
    virtual_model: trimmed(opts.model),
    status: opts.status,
    channel_id: opts.channelId,
    physical_model_id: opts.physicalModelId,
    credential_id: opts.credentialId,
    from: rolling ? opts.fromEpoch : dayStartEpoch(dateFrom),
    to: rolling ? opts.toEpoch : dayEndExclusiveEpoch(dateTo),
    tz_offset_minutes: base,
    tz_transitions: (rolling
      ? usageTzTransitionsEpoch(opts.fromEpoch!, opts.toEpoch!, base)
      : usageTzTransitions(dateFrom, dateTo, base)) || undefined,
    direction: opts.direction,
    model_tier: trimmed(opts.modelTier),
  }
}

/** 同 {@link usageFilters} 的 camelCase 形态(既有 API 签名消费)。 */
export function usageFiltersCamel(opts: UsageFilterOptions = {}): UsageFilterParamsCamel {
  const dateFrom = trimmed(opts.dateFrom)
  const dateTo = trimmed(opts.dateTo)
  const base = opts.tzOffsetMinutes ?? usageTzOffset()
  const rolling = opts.fromEpoch !== undefined && opts.toEpoch !== undefined
  return {
    userId: opts.userId,
    username: trimmed(opts.username),
    virtualModel: trimmed(opts.model),
    status: opts.status,
    channelId: opts.channelId,
    physicalModelId: opts.physicalModelId,
    credentialId: opts.credentialId,
    from: rolling ? opts.fromEpoch : dayStartEpoch(dateFrom),
    to: rolling ? opts.toEpoch : dayEndExclusiveEpoch(dateTo),
    tzOffsetMinutes: base,
    tzTransitions: (rolling
      ? usageTzTransitionsEpoch(opts.fromEpoch!, opts.toEpoch!, base)
      : usageTzTransitions(dateFrom, dateTo, base)) || undefined,
    direction: opts.direction,
    modelTier: trimmed(opts.modelTier),
  }
}

/** 用量区间跨度(本地日,闭区间)≤ 后端 `usage_max_range_days` 上限校验的
 * 本地护栏缺省值;超限请求由服务端 400 拦截(此处仅作前端预校验)。
 *
 * 说明:后端上限已 settings 化(`usage_max_range_days`,缺省 366),前端
 * 不硬编码业务上限,仅在预设窗口处使用与后端缺省一致的值以避免必然 400。 */
export const USAGE_RANGE_DAYS_DEFAULT = 366
