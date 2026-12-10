import { beforeEach, describe, expect, it, vi } from 'vitest'
import { configureRoutePrefetch, prefetchIdle, prefetchTo } from '../routePrefetch'

/**
 * 路由 chunk 预取(MOSCOVIUM_V1 D10;WO-114 令⑤)行为钉:
 * - 预取的是 route.components 持有的动态 import 函数;
 * - 幂等(同目的地二次调用零重复);
 * - 解析失败静默(零抛出);未注入 resolve = 整体 no-op。
 */

const fnsByPath = new Map<string, () => Promise<unknown>>()

const stubResolve = (to: unknown) => {
  const path = typeof to === 'string' ? to : String((to as { path?: string }).path ?? '')
  if (path === '/broken') throw new Error('resolve failed')
  return {
    matched: [
      {
        name: path,
        path,
        components: { default: fnsByPath.get(path) ?? (() => Promise.resolve({})) },
      },
    ],
  }
}

beforeEach(() => {
  fnsByPath.clear()
  configureRoutePrefetch(stubResolve as never)
})

describe('routePrefetch', () => {
  it('prefetchTo: 预取 matched 组件 loader,且同目的地幂等', () => {
    const loader = vi.fn(() => Promise.resolve({}))
    fnsByPath.set('/usage', loader)
    prefetchTo('/usage')
    expect(loader).toHaveBeenCalledTimes(1)
    // 幂等:同 matched 键二次调用零重复
    prefetchTo('/usage')
    expect(loader).toHaveBeenCalledTimes(1)
    // loader 拒绝 = 静默(不产生未处理 rejection)
    fnsByPath.set('/other', () => Promise.reject(new Error('chunk fail')))
    expect(() => prefetchTo('/other')).not.toThrow()
  })

  it('prefetchTo: 解析失败静默(零抛出)', () => {
    expect(() => prefetchTo('/broken')).not.toThrow()
  })

  it('未注入 resolve = 整体 no-op(装配前导航面零依赖)', () => {
    configureRoutePrefetch(null as never)
    expect(() => prefetchTo('/anything')).not.toThrow()
  })

  it('prefetchIdle: idle 回调内逐项预取', () => {
    vi.stubGlobal('requestIdleCallback', (cb: () => void) => cb())
    const loaderA = vi.fn(() => Promise.resolve({}))
    const loaderB = vi.fn(() => Promise.resolve({}))
    fnsByPath.set('/a', loaderA)
    fnsByPath.set('/b', loaderB)
    prefetchIdle(['/a', '/b'])
    expect(loaderA).toHaveBeenCalledTimes(1)
    expect(loaderB).toHaveBeenCalledTimes(1)
    vi.unstubAllGlobals()
  })
})
