import { mountInHost } from '@/tests/host'
import { defineComponent, h, ref } from 'vue'
import { describe, expect, it } from 'vitest'
import { useRevealGate } from '@/composables/useRevealGate'

/**
 * MENDELEVIUM_V1 D4(业主令⑦):一体呈现门单源判据。
 * jsdom 短路径 = 「宿主内出现 SVG」为等价信号(真实浏览器判据由 e2e 权威面覆盖)。
 */
function host(withSvg: boolean) {
  return defineComponent({
    setup() {
      const el = ref<HTMLElement | null>(null)
      const gate = useRevealGate({ host: el, timeoutMs: 80 })
      return () => h('div', [
        h('div', { ref: el }, withSvg ? [h('svg', [h('path', { d: 'M0 0' })])] : []),
        h('span', { 'data-testid': 'state' }, gate.ready.value ? 'ready' : gate.failed.value ? 'failed' : 'pending'),
      ])
    },
  })
}

describe('useRevealGate(MENDELEVIUM_V1 D4 令⑦)', () => {
  it('图元落位 ⇒ 双帧后揭示(ready)', async () => {
    const w = mountInHost(host(true))
    await new Promise(r => setTimeout(r, 120))
    expect(w.get('[data-testid="state"]').text()).toBe('ready')
    w.unmount()
  })

  it('超时无图元 ⇒ 显式错误态(failed;禁永久骨架)', async () => {
    const w = mountInHost(host(false))
    await new Promise(r => setTimeout(r, 200))
    expect(w.get('[data-testid="state"]').text()).toBe('failed')
    w.unmount()
  })
})
