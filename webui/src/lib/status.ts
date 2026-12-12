import { t, type MessageKey } from '@/locales'

export type StatusTone = 'success' | 'warning' | 'info' | 'muted' | 'destructive'

export interface BadgeVisual {
  variant: 'default' | 'secondary' | 'destructive' | 'outline'
  class: string
  label: string
}

function toneToVisual(tone: StatusTone, label: string): BadgeVisual {
  // AURORA_V1 D7:状态色一律走语义令牌(success/warning/info 单源 index.css),
  // 禁写死调色板色(emerald/amber/sky 形态)。
  switch (tone) {
    case 'success':
      return {
        variant: 'secondary',
        class: 'border-transparent bg-success/10 text-success-foreground',
        label,
      }
    case 'warning':
      return {
        variant: 'secondary',
        class: 'border-transparent bg-warning/10 text-warning-foreground',
        label,
      }
    case 'destructive':
      return {
        variant: 'destructive',
        class: '',
        label,
      }
    case 'info':
      return {
        variant: 'secondary',
        class: 'border-transparent bg-info/10 text-info-foreground',
        label,
      }
    case 'muted':
      return {
        variant: 'secondary',
        class: 'text-muted-foreground',
        label,
      }
  }
}

/** 结算状态与调用成败无关；两页共享闭集文案，未知值不泄露机器码。 */
export function settlementStatusBadge(status: string | null | undefined): BadgeVisual {
  switch (status) {
    case 'legacy': return toneToVisual('muted', t('billing.settlementLegacy'))
    case 'user_paid': return toneToVisual('success', t('billing.settlementUserPaid'))
    case 'partial_unbilled': return toneToVisual('warning', t('billing.settlementPartialUnbilled'))
    case 'platform_paid': return toneToVisual('info', t('billing.settlementPlatformPaid'))
    case 'platform_supplied': return toneToVisual('info', t('billing.settlementPlatformSupplied'))
    case 'zero_value': return toneToVisual('muted', t('billing.settlementZeroValue'))
    case 'unsettled': return toneToVisual('warning', t('billing.settlementUnsettled'))
    default: return toneToVisual('muted', t('billing.settlementUnknown'))
  }
}

/** 终态成败不从缺失状态猜测成功。
 *  UNBITRIUM_V1 D4(业主令⑤):「未知」词面退役 —— 缺失态归「失败」档词
 *  (closed-set;后端自 157 起失败行恒带 http_status,缺失 = 存量残行)。 */
export function callStatusBadge(status: string | null | undefined): BadgeVisual {
  switch (status) {
    case 'success': return toneToVisual('success', t('status.success'))
    case 'error': return toneToVisual('destructive', t('status.error'))
    default: return toneToVisual('muted', t('metrics.callStatus.failed'))
  }
}

/** BARIUM_V1 D4(TG09/TERMS §25):调用记录状态徽标单源 —— **码 + 五语文案**
 *  (禁行背景色补语义,宪审 BA-01b)。色档闭集:成功 = success / 429·5xx =
 *  destructive / 其余 4xx = warning / 200+error = 边界「200·中断」(destructive,
 *  落定码 200 不冒充 5xx,状态 error 说真话;细分归因 = error_code
 *  (client_disconnected/upstream_stream_incomplete/超时类;缺失回落「中断」))/
 *  码缺失(null) = muted「失败」词
 *  (UNBITRIUM D4:「未知」词面退役;迁移 157 已为存量失败行回填 503)。
 *  键面 `metrics.callStatus.*` 闭集权威 = TERMS §25(先登后写)。
 *  与 `callStatusBadge` 分工:后者 = 详情弹窗「状态」行(纯成败词);本件 =
 *  台账徽标列(码 + 文案),第 2 列(模型与 Key 之间,十一列闭集)。 */
export function httpStatusBadge(
  httpStatus: number | null | undefined,
  status: string | null | undefined,
  errorCode?: string | null,
): BadgeVisual {
  const isError = status === 'error'
  if (httpStatus === null || httpStatus === undefined || !Number.isInteger(httpStatus) || httpStatus < 100 || httpStatus > 599) {
    return toneToVisual('muted', t('metrics.callStatus.failed'))
  }
  const category = Math.floor(httpStatus / 100)
  if (category === 1) return toneToVisual('info', `${httpStatus}`)
  if (category === 2) {
    if (isError) {
      // 200+error 按 error_code 细分中断归因;未知/缺失(用户面白名单不下发)回落「中断」
      const key = errorCode === 'client_disconnected'
        ? 'metrics.callStatus.streamClientInterrupted'
        : errorCode === 'upstream_stream_incomplete'
          ? 'metrics.callStatus.streamUpstreamIncomplete'
          : errorCode === 'stream_idle_timeout' || errorCode === 'request_timeout'
            ? 'metrics.callStatus.streamTimeout'
            : 'metrics.callStatus.streamInterrupted'
      return toneToVisual('destructive', `${httpStatus} · ${t(key)}`)
    }
    return toneToVisual(status === 'success' ? 'success' : 'muted', `${httpStatus} ${t(status === 'success' ? 'metrics.callStatus.ok' : 'metrics.callStatus.failed')}`)
  }
  const tone: StatusTone = category === 5 || httpStatus === 429 ? 'destructive' : category === 4 ? 'warning' : 'info'
  const key = `metrics.callStatus.c${httpStatus}` as MessageKey
  // 闭集键命中即用;越出闭集的码(理论不可达,写点单源 = 后端落定码)走通用档词
  const label = t(key) !== key ? `${httpStatus} ${t(key)}` : `${httpStatus} ${t('metrics.callStatus.failed')}`
  return toneToVisual(tone, label)
}

// MOSCOVIUM_V1 D5:旧 `callStatusDot` 死代码退役(全仓零消费;状态呈现单源 =
// `httpStatusBadge` 徽标,BARIUM TG09 闭集;审计册 E3 留痕)。

/** 延迟前置色杆双阈值(RUBIDIUM_V1 D4/V363 常量单源;TERBIUM_V1 D1 改判:
 *  首字与耗时**各自独立定档** —— 两段竖线各吃自己的阈值,不再共用回退。
 *  单位 ms;绿 = 快 / 黄 = 可感 / 红 = 慢;语义令牌 bg-success/warning/destructive。 */
export const LATENCY_BAR_THRESHOLDS = {
  /** 首字(ms):<1000 绿,<3000 黄,≥3000 红 */
  ttftGood: 1000,
  ttftWarn: 3000,
  /** 耗时(ms):<5000 绿,<15000 黄,≥15000 红 */
  durationGood: 5000,
  durationWarn: 15000,
} as const

export type LatencyTone = 'success' | 'warning' | 'destructive'

/** 首字色档判定(独立定档;缺值 = 不出段) */
export function ttftTone(ttft: number | null | undefined): LatencyTone | null {
  if (ttft === null || ttft === undefined) return null
  return ttft < LATENCY_BAR_THRESHOLDS.ttftGood
    ? 'success'
    : ttft < LATENCY_BAR_THRESHOLDS.ttftWarn ? 'warning' : 'destructive'
}

/** 耗时色档判定(独立定档;缺值 = 不出段) */
export function durationTone(duration: number | null | undefined): LatencyTone | null {
  if (duration === null || duration === undefined) return null
  return duration < LATENCY_BAR_THRESHOLDS.durationGood
    ? 'success'
    : duration < LATENCY_BAR_THRESHOLDS.durationWarn ? 'warning' : 'destructive'
}

/** GALLIUM_V1 D5(业主令②/AC-13):主责域六值徽标单源 —— 六值各配一枚
 *  语义令牌底色(语义色单源 = index.css,AURORA D7),标签 = 五语键
 *  `adminUsage.errorSource*`。六值闭集权威 = 后端 `GatewayError::ERROR_SOURCES`。 */
export function errorSourceBadge(source: string | null | undefined): BadgeVisual | null {
  switch (source) {
    case 'client':
      return toneToVisual('muted', t('adminUsage.errorSourceClient'))
    case 'offer':
      return toneToVisual('info', t('adminUsage.errorSourceOffer'))
    case 'routing':
      return toneToVisual('warning', t('adminUsage.errorSourceRouting'))
    case 'driver':
      return toneToVisual('info', t('adminUsage.errorSourceDriver'))
    case 'upstream':
      return toneToVisual('destructive', t('adminUsage.errorSourceUpstream'))
    case 'platform':
      return toneToVisual('destructive', t('adminUsage.errorSourcePlatform'))
    default:
      return null
  }
}

/** 布尔启用态（后端 0/1 已在 API 层归一为 boolean） */
export function activeBadge(active: boolean): BadgeVisual {
  return active
    ? toneToVisual('success', t('status.active'))
    : toneToVisual('muted', t('status.inactive'))
}

/** CAESIUM_V1 D9(业主要求⑨):「路由开着却不会被调用」的原因徽标。
 *  视觉走既有 warning 语义令牌(单源),标签由调用方按原因给 ⇒ 不另起一套底色。 */
export function inactiveBadge(label: string): BadgeVisual {
  return toneToVisual('warning', label)
}

export function roleBadge(isAdmin: boolean): BadgeVisual {
  return isAdmin
    ? toneToVisual('info', t('settings.roleAdmin'))
    : toneToVisual('muted', t('settings.roleUser'))
}

/** 进行时呼吸点类串单源（UNBIHEXIUM_V1 D2 令①②：原 ModelCallsCard 模板内联手写
 *  归一出口；语义令牌律同 toneToVisual —— 禁写死调色板色）。入参 = `publicPhase`
 *  归一后的公开四态词（queued/requesting/responding/completed）。 */
export function inflightDotClass(publicPhase: string): string {
  const tone = publicPhase === 'queued'
    ? 'bg-warning'
    : publicPhase === 'responding'
      ? 'bg-info'
      : publicPhase === 'completed' ? 'bg-muted-foreground' : 'bg-success'
  return `inline-block size-1.5 shrink-0 rounded-full motion-safe:animate-pulse ${tone}`
}

