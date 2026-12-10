import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import QrCode from '@/components/app/QrCode.vue'

/**
 * KRYPTON_V1 D2:二维码呈现单源的判据本体(**真实 `qrcode` 编码**)。
 *
 * 为什么是真编码而不是打桩:全站出码点只有这一件,编码器与 data URI 形态的
 * 真伪就等于全部业务面(支付结果页 / 授权扫码)的出码真伪 —— 打桩等于把
 * 「渲染了个不存在的东西」这整类缺陷移出判据。失败面(编码失败必须出声)由
 * `qr-code-error.spec.ts` 承接(打桩需要,故拆两文件)。
 */
describe('QrCode', () => {
  it('空值不渲染 <img>(不留一枚空 src 的图)', async () => {
    const w = mount(QrCode, { props: { value: '' } })
    await nextTick()
    expect(w.find('img').exists()).toBe(false)
    expect(w.emitted()).toEqual({})
  })

  it('有值出真 SVG data URI(本地编码,零外部二维码服务)', async () => {
    const w = mount(QrCode, {
      props: { value: 'https://example.com/authorize?state=abc' },
    })
    await vi.waitFor(() => expect(w.find('img').exists()).toBe(true))
    const img = w.get('img')
    const src = String(img.attributes('src'))
    expect(src.startsWith('data:image/svg+xml;charset=utf-8,')).toBe(true)
    // 解码回来必须真是一张 SVG(空串/占位 = 「渲染了个不存在的东西」那类缺陷)
    const decoded = decodeURIComponent(src.split(',').slice(1).join(','))
    expect(decoded.trim().startsWith('<svg')).toBe(true)
    // 真出图:QR 是**图形**编码(内容落在模块里,不落文本)⇒ 判据取下一条
    expect(decoded).toContain('<path')
  })

  it('不同内容出不同的图(不是恒定占位图)', async () => {
    const a = mount(QrCode, {
      props: { value: 'https://example.com/authorize?state=aaaa' },
    })
    await vi.waitFor(() => expect(a.find('img').exists()).toBe(true))
    const srcA = String(a.get('img').attributes('src'))
    const b = mount(QrCode, {
      props: { value: 'https://example.com/authorize?state=bbbb' },
    })
    await vi.waitFor(() => expect(b.find('img').exists()).toBe(true))
    const srcB = String(b.get('img').attributes('src'))
    expect(srcA).not.toBe(srcB)
  })

  it('value 变更即重编码(竞态守卫不吞新值)', async () => {
    const w = mount(QrCode, { props: { value: 'https://example.com/a' } })
    await vi.waitFor(() => expect(w.find('img').exists()).toBe(true))
    const first = String(w.get('img').attributes('src'))
    await w.setProps({ value: 'https://example.com/b' })
    await vi.waitFor(() => expect(String(w.get('img').attributes('src'))).not.toBe(first))
  })

  it('size 与 alt 透传给 <img>(无障碍与占位尺寸由调用方声明)', async () => {
    const w = mount(QrCode, {
      props: { value: 'https://example.com/c', alt: 'authorization QR', size: 180 },
    })
    await vi.waitFor(() => expect(w.find('img').exists()).toBe(true))
    const img = w.get('img')
    expect(img.attributes('alt')).toBe('authorization QR')
    expect(img.attributes('width')).toBe('180')
    expect(img.attributes('height')).toBe('180')
  })

  it('margin 随入参(静区可声明)', async () => {
    const w = mount(QrCode, { props: { value: 'https://example.com/d', margin: 3 } })
    await vi.waitFor(() => expect(w.find('img').exists()).toBe(true))
    expect(w.emitted()).toEqual({})
  })
})
