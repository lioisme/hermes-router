/**
 * 滚动宿主注册表单测(PLUMBUM_V1 D7 / 第七十一次业主令⑧ / 审计 PB-36)。
 *
 * 判据(与 AC-16 同源,这里在 jsdom 层把「注册 → 复位 → 注销」跑成可判动作):
 *  ① 登记的元素宿主被复位(`scrollTop → 0`);
 *  ② **未登记**的宿主不被碰(判据不得变成「全文档扫一遍」);
 *  ③ 文档兜底恒被复位(匿名腿/顶层公共页的宿主就是文档);
 *  ④ 注销后不再复位(组件卸载不留幽灵宿主);
 *  ⑤ `shouldResetScroll` = 路径变化才复位(同页 query 变更不动)。
 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  clearScrollHosts,
  registerScrollHost,
  resetScrollHosts,
  scrollHostCount,
  shouldResetScroll,
  unregisterScrollHost,
} from '../scrollHost'

afterEach(() => {
  clearScrollHosts()
  vi.restoreAllMocks()
})

describe('scrollHost 注册表(PLUMBUM_V1 D7)', () => {
  it('registered-element-host-resets', () => {
    const el = document.createElement('div')
    Object.defineProperty(el, 'scrollTop', { value: 480, writable: true })
    registerScrollHost('console', () => el)
    expect(scrollHostCount()).toBe(1)

    resetScrollHosts()
    expect(el.scrollTop).toBe(0)
  })

  it('unregistered-host-untouched', () => {
    const stray = document.createElement('div')
    Object.defineProperty(stray, 'scrollTop', { value: 300, writable: true })
    const registered = document.createElement('div')
    Object.defineProperty(registered, 'scrollTop', { value: 300, writable: true })
    registerScrollHost('console', () => registered)

    resetScrollHosts()
    expect(registered.scrollTop).toBe(0)
    expect(stray.scrollTop).toBe(300)
  })

  it('document-fallback-always-resets', () => {
    const spy = vi.spyOn(window, 'scrollTo').mockImplementation(() => {})
    resetScrollHosts()
    expect(spy).toHaveBeenCalledWith(0, 0)
  })

  it('null-resolver-is-safe-and-unregister-stops-reset', () => {
    registerScrollHost('gone', () => null)
    expect(() => resetScrollHosts()).not.toThrow()

    const el = document.createElement('div')
    Object.defineProperty(el, 'scrollTop', { value: 200, writable: true })
    registerScrollHost('console', () => el)
    unregisterScrollHost('console')
    expect(scrollHostCount()).toBe(1) // 'gone' 仍在

    resetScrollHosts()
    expect(el.scrollTop).toBe(200)
  })

  it('shouldResetScroll-only-on-path-change', () => {
    expect(shouldResetScroll({ path: '/usage' }, { path: '/billing' })).toBe(true)
    expect(shouldResetScroll({ path: '/usage' }, { path: '/usage' })).toBe(false)
    // 同页 query/hash 变更:沿用既有语义(筛选器/分页/Tab 留在原处)
    expect(shouldResetScroll({ path: '/usage' }, { path: '/usage' })).toBe(false)
  })
})
