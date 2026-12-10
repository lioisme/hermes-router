import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import QrCode from '@/components/app/QrCode.vue'

/**
 * KRYPTON_V1 D2:出码**失败**面的判据(HZ-06「零静默 catch」在 QR 上的兑现)。
 *
 * 与 `qr-code.spec.ts` 拆开的理由:失败面必须让编码器真抛错,而真编码判据必须
 * 让它真成功 —— 一个文件里只能生效一种模块替身,拆两文件后两支各自都能真红。
 */
vi.mock('qrcode', () => ({
  default: {
    toString: vi.fn(async () => {
      throw new Error('encode failed')
    }),
  },
}))

describe('QrCode 编码失败', () => {
  it('出声 emit error 且不渲染空图', async () => {
    const w = mount(QrCode, {
      props: { value: 'https://example.com/authorize?state=abc' },
    })
    await vi.waitFor(() => expect(w.emitted('error')).toBeTruthy())
    expect(w.emitted('error')!).toHaveLength(1)
    expect(w.find('img').exists()).toBe(false)
  })

  it('空值不会误报错误', async () => {
    const w = mount(QrCode, { props: { value: '' } })
    await vi.waitFor(() => expect(w.emitted('error')).toBeFalsy())
    expect(w.find('img').exists()).toBe(false)
  })
})
