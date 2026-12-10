/** BROMINE_V1 D8（令⑨）：Tab = 本地视图 + `?view=` 镜像；replace 不产生历史。
 *  THORIUM_V1 D3（令②）真源反转：tab = 本地 ref（点击即切），replace 经 watch
 *  在微任务后落地 —— 断言点从同步变 nextTick 后（契约不变，时序锚搬家）。 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

const routerMock = vi.hoisted(() => ({ replace: vi.fn() }))
const routeMock = vi.hoisted(() => ({ query: {} as Record<string, string> }))

vi.mock('vue-router', () => ({
  useRoute: () => routeMock,
  useRouter: () => routerMock,
}))

import { useTabView } from '@/composables/useTabView'

const VIEWS = ['platform', 'catalog'] as const

beforeEach(() => {
  routerMock.replace.mockReset()
  routeMock.query = {}
})

describe('useTabView（BROMINE_V1 D8）', () => {
  it('缺失/非法 view 回落 fallback（不 404、不空屏）', () => {
    const { tab, normalize } = useTabView(VIEWS, 'platform')
    expect(tab.value).toBe('platform')
    expect(normalize('bogus')).toBe('platform')
    expect(normalize(42)).toBe('platform')
    expect(normalize('catalog')).toBe('catalog')
  })

  it('写 view 走 replace 且保留其它查询票据（不产生历史）', async () => {
    routeMock.query = { next: '/usage' }
    const { tab } = useTabView(VIEWS, 'platform')
    tab.value = 'catalog'
    await nextTick()
    expect(routerMock.replace).toHaveBeenCalledWith({ query: { next: '/usage', view: 'catalog' } })
  })

  it('值未变时不写路由（避免无意义 history/replace 抖动）', async () => {
    routeMock.query = { view: 'catalog' }
    const { tab } = useTabView(VIEWS, 'platform')
    tab.value = 'catalog'
    await nextTick()
    expect(routerMock.replace).not.toHaveBeenCalled()
  })

  it('THORIUM D3:tab.set 同步生效(本地先行,不等 replace)', () => {
    routeMock.query = { view: 'platform' }
    const { tab } = useTabView(VIEWS, 'platform')
    tab.value = 'catalog'
    expect(tab.value).toBe('catalog')
  })
})
