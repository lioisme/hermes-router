/**
 * 建单之后的去向(TELLUR_V1 批次四:载体形态由服务端给,不由客户端猜)。
 *
 * 判据归这两枚纯函数,导航留在调用方(各自的 `router` 实例,lib 层零路由依赖)。
 * 微信 Native 的 `code_url` 是 `weixin://` 串 —— 整页 `assign` 它 = 浏览器打不开的空页,
 * 所以 qrcode 形态必须留在站内（收银台支付单面板）出码;`redirect` 形态才整页跳 PSP。
 */
import type { PaymentTopupDto } from '@/api'

/** 可整页跳的 PSP 收银台地址;`null` = 留在站内面板(qrcode 形态或 PSP 串缺失的兜底) */
export function pspRedirectOf(
  topup: Pick<PaymentTopupDto, 'checkout_kind' | 'checkout_url'>,
): string | null {
  return topup.checkout_kind === 'redirect' && topup.checkout_url ? topup.checkout_url : null
}

/** 收银台当前支付单路由(唯一拼装处;单号只作服务端拉单身份,V-018) */
export function checkoutPathOf(topupNo: string): string {
  return `/checkout?topup=${encodeURIComponent(topupNo)}`
}

/**
 * 待付单剩余时间(`mm:ss`;WO-156)。`expires_at` 为服务端 ISO 串,
 * 非法/过期一律 `00:00`(过期落 `expired` 由后端 sweep 负责,前端不猜状态)。
 */
export function remainingLabel(expiresAt: string, nowMs: number): string {
  const ms = Date.parse(expiresAt) - nowMs
  if (!Number.isFinite(ms) || ms <= 0) return '00:00'
  const total = Math.floor(ms / 1000)
  const mm = String(Math.floor(total / 60)).padStart(2, '0')
  const ss = String(total % 60).padStart(2, '0')
  return `${mm}:${ss}`
}
