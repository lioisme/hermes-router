/**
 * TELLUR_V1 批次四:建单后去向的判据(纯函数面)。
 *
 * 症状只在「微信通道建单后浏览器白屏」这一类里出现,而它是**导航目标选错**:
 * qrcode 形态的串是 `weixin://`,整页 assign 它 = 打不开的空页。
 */
import { describe, expect, it } from 'vitest'
import { checkoutPathOf, pspRedirectOf, remainingLabel } from '../payment'

describe('pspRedirectOf(载体形态决定去向)', () => {
  it('redirect 且串非空 = 整页跳 PSP', () => {
    expect(pspRedirectOf({ checkout_kind: 'redirect', checkout_url: 'https://psp/pay?sign=1' }))
      .toBe('https://psp/pay?sign=1')
  })

  it('qrcode = 留在站内面板出码(weixin:// 串永不整页跳)', () => {
    expect(pspRedirectOf({ checkout_kind: 'qrcode', checkout_url: 'weixin://wxpay/bizpayurl?pr=1' }))
      .toBeNull()
  })

  it('形态未知或串为空 = 一律回落站内面板(assign 空串只会原地重载)', () => {
    expect(pspRedirectOf({ checkout_kind: null, checkout_url: 'https://psp/pay' })).toBeNull()
    expect(pspRedirectOf({ checkout_kind: 'redirect', checkout_url: '' })).toBeNull()
  })

  it('收银台当前支付单路由 = 单号进查询串并编码(V-018)', () => {
    expect(checkoutPathOf('018f3c2a')).toBe('/checkout?topup=018f3c2a')
    expect(checkoutPathOf('a/b')).toBe('/checkout?topup=a%2Fb')
  })
})

describe('remainingLabel (WO-156)', () => {
  it('formats the remaining window and clamps invalid/expired to 00:00', () => {
    const now = Date.parse('2026-11-27T10:00:00Z')
    expect(remainingLabel('2026-11-27T10:05:09Z', now)).toBe('05:09')
    expect(remainingLabel('2026-11-27T10:00:00Z', now)).toBe('00:00')
    expect(remainingLabel('2026-11-27T09:59:59Z', now)).toBe('00:00')
    expect(remainingLabel('not-a-date', now)).toBe('00:00')
  })
})
