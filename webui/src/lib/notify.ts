/**
 * 反馈吐司单源(HORIZON_V1 D7;业主要求⑤ / V-7):
 * 成功/失败/警告一律经此模块,统一时长(成功 3s / 失败 6s + closeButton)、
 * richColors 与 1s 内同文案去重;文案全部 i18n 键(禁后端英文串直吐)。
 */
import { toast } from 'vue-sonner'
import { t, type MessageKey } from '@/locales'
import { ApiError, apiErrorMessage, normalizeError } from '@/api'

const DEDUP_MS = 1000
// RUTHENIUM_V1 D6:去重表上界(容量 64 + 写入时顺带清扫过期键)——
// 键 = 完整文案串,无界增长曾在册登记;容量触顶即清(1s 去重语义不受影响)。
const DEDUP_MAX = 64
const lastBySig = new Map<string, number>()

function duplicated(sig: string): boolean {
  const now = Date.now()
  if (lastBySig.size >= DEDUP_MAX) lastBySig.clear()
  const last = lastBySig.get(sig) ?? 0
  lastBySig.set(sig, now)
  return now - last < DEDUP_MS
}

type Params = Record<string, string | number>

export function notifySuccess(key: MessageKey, params?: Params): void {
  const text = t(key, params)
  if (duplicated(`ok:${text}`)) return
  toast.success(text, { duration: 3000 })
}

export function notifyWarn(key: MessageKey, params?: Params): void {
  const text = t(key, params)
  if (duplicated(`warn:${text}`)) return
  toast.warning(text, { duration: 6000, closeButton: true })
}

/**
 * 失败吐司:文案经 apiErrorMessage 归一(稳定码 → i18n;未映射码 →
 * errors.unknown 通用文案,禁后端英文直吐)。ctx 可选提供操作语境
 * (作主文案,错误详情作描述);same key 1s 去重。
 */
export function notifyError(err: unknown, ctx?: MessageKey): void {
  // POLONIUM_V1 D2(NE-10):**主动取消不是失败** —— 切路由/换筛选触发的中止不出吐司。
  // 判据走归一档(`aborted`),与 useAsyncData 的 isAbort 同源(单一事实,两处同判)。
  const normalized = normalizeError(err)
  if (normalized.kind === 'aborted') return
  let detail = apiErrorMessage(err)
  // STACK_V1 AU-05:开发面把后端每请求生成的 x-request-id 带进吐司(排查句柄);
  // 生产面不给用户看内部标识(与「机制旁白禁令」同口径)。
  if (import.meta.env.DEV && err instanceof ApiError && err.requestId) detail += ` · ${err.requestId}`
  // FULLVALIDATION_V1 D1(第七十三次业主令附加现象):**客户端缺陷档 + 调用方已给具体文案
  // ⇒ 描述行不再复述泛化文案**。旧形一次本地操作失败(剪贴板被拒等)会同时弹主文案
  // 「复制失败,请手动选择复制。」与描述行「页面出现异常,请刷新后重试」两条互相矛盾的
  // 文案 —— 业主在 NAS 上所见即此。现场不丢:归一化已把异常原文记进有界诊断环
  // (`recordFailure`),用户可「复制现场」。
  const showDetail = !(ctx && normalized.kind === 'client')
  const sig = `err:${ctx ? t(ctx) : ''}${detail}`
  if (duplicated(sig)) return
  toast.error(ctx ? t(ctx) : detail, {
    description: ctx && showDetail ? detail : undefined,
    duration: 6000,
    closeButton: true,
  })
}

/** 文本轨:只接受**已由「码 → i18n」出口归一**的串
 *  (`oauthErrorMessage` / `batchErrorLabel` 这类带上下文的合成文案)。
 *  禁在调用点拼字面量 —— 那些出口自身必须返回 `t(...)` 结果。 */
export function notifyErrorText(text: string): void {
  if (duplicated(`err:${text}`)) return
  toast.error(text, { duration: 6000, closeButton: true })
}

/** 批量操作聚合反馈(七个批量域同一判据:有失败 → warning,全成功 → success)。
 *  旧形态是 `toast[r.failed > 0 ? 'warning' : 'success'](...)` 动态方法名 × 7 份复制
 *  —— 直引轨退役后它既无类型也无去重,故收在此处。 */
export function notifyBatchResult(r: { succeeded: number, failed: number }): void {
  const params = { ok: r.succeeded, failed: r.failed }
  if (r.failed > 0) notifyWarn('batch.result', params)
  else notifySuccess('batch.result', params)
}

/** 读句柄失败兜底(useAsyncData 默认错误通道) */
export function notifyFromApiError(err: unknown): void {
  notifyError(err)
}
