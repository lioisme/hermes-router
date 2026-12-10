import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import Breadcrumbs from '@/components/layout/Breadcrumbs.vue'
import { t, type MessageKey } from '@/locales'
import { CODE_SHAPE_RE, routeParamText } from '@/lib/pageTitle'

/**
 * CHROMA_V1 D6(业主要求⑥ · 不变量 V41)—— 页题取键单源解引用。
 *
 * 症状:系统设置页 Appbar 显示 `e=>zS(String(e.section??""))`。根因不在编码/词典,
 * 而在 `meta.titleKey` 的**函数形态**(设置分区按 `:section` 动态取键)被
 * `Breadcrumbs.vue` 以 `as MessageKey` 强转后直喂 `t()` —— `t()` 的未知键回落
 * (`?? key`)返回**函数对象本身**,插值即打印其源码。
 *
 * 夹具刻意复刻真实记录形态(函数取键器 + 静态键),`j22` e2e 再在真浏览器里
 * 走真实路由表(单元面钉机制,e2e 面钉装配)。
 */
const routeRef = vi.hoisted(() => ({ current: {} as Record<string, unknown> }))

const RouterLinkStub = vi.hoisted(() => ({
  name: 'RouterLink',
  props: ['to'],
  inheritAttrs: false,
  setup: (_: unknown, { slots }: { slots: { default?: () => unknown } }) => () => slots.default?.(),
}))

vi.mock('vue-router', () => ({
  useRoute: () => routeRef.current,
  useRouter: () => ({ push: vi.fn() }),
  /** STACK_V1 OR-02:官方 `BreadcrumbLink` 走 reka `Primitive :as="RouterLink"`
   *  ⇒ 组件把链接件当**值**传入,`global.stubs` 那套「按名解析」够不着,桩必须从模块出口给。 */
  RouterLink: RouterLinkStub,
}))

function mountCrumb(route: Record<string, unknown>) {
  routeRef.current = route
  const wrapper = mount(Breadcrumbs)
  // 末位 = 当前页(aria-current=page)
  return wrapper.get('[aria-current="page"]').text().trim()
}

describe('Breadcrumbs 页题取键(CHROMA D6)', () => {
  it('函数形态取键器 → 渲染译文而非其源码', () => {
    // 与 router/index.ts 的 `console/settings/:section` 记录同形
    const label = mountCrumb({
      path: '/console/settings/auth',
      params: { section: 'auth' },
      meta: {
        titleKey: (params: Record<string, unknown>) =>
          `consoleSettings.sections.${routeParamText(params.section)}` as MessageKey,
      },
    })
    expect(label).toBe(t('consoleSettings.sections.auth'))
    expect(label).not.toMatch(CODE_SHAPE_RE)
  })

  it('静态键形态 → 渲染译文', () => {
    const label = mountCrumb({ path: '/keys', params: {}, meta: { titleKey: 'nav.keys' } })
    expect(label).toBe(t('nav.keys'))
  })

  it('未知分区(取键器兜底总题)不产空串也不产码形状', () => {
    const label = mountCrumb({
      path: '/console/settings/nope',
      params: { section: 'nope' },
      meta: {
        titleKey: (params: Record<string, unknown>) =>
          (params.section === 'identity'
            ? 'consoleSettings.sections.identity'
            : 'nav.systemSettings') as MessageKey,
      },
    })
    expect(label).toBe(t('nav.systemSettings'))
  })

  it('无 titleKey 的记录只剩工作台区,末位恒有文本(V41 自证:三形态均有译文)', () => {
    expect(mountCrumb({ path: '/usage', params: {}, meta: {} })).toBe(t('nav.workspace'))
  })
})
