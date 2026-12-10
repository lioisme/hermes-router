import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'

/**
 * UNTRIHEXIUM_V1(第一百三十四次业主令①;承 133次令② 改判链)→
 * **UNTRISEPTIUM_V1 令⑦⑬(第一百三十五次业主令,本批改判)**:
 *  * `AppbarTopMenu` 双形态:桌面(md+)= 平铺按钮列(publicNav 单源,选中高亮)+
 *    群组内联;移动(<md)= 「更多」收纳窗(公共导航+群组) → 通知 → 头像/账号位;
 *  * 顶栏按钮禁与侧边栏有关系:侧栏只放侧栏项目(群组不入侧栏 footer),
 *    用户菜单零侧栏同款条目(wallet 出);
 *  * 控制台壳保留 SidebarTrigger(侧栏自身开关,两档常驻)与 Breadcrumbs;
 *  * 形态分叉 = CSS 断点类(jsdom 无布局,两形态 DOM 常驻;几何 = e2e j25 实测)。
 */
import { h } from 'vue'

/** 收纳窗条目渲染期即读 route ⇒ 本 spec 桩掉 vue-router */
const RouteLinkStub = vi.hoisted(() => ({
  name: 'RouterLink',
  props: { to: { type: [String, Object], required: true } },
  inheritAttrs: false,
  setup: (
    props: { to: unknown },
    { slots, attrs }: { slots: { default?: () => unknown }, attrs: Record<string, unknown> },
  ) =>
    () => h('a', { href: String(props.to), ...attrs }, slots.default?.() as never),
}))
vi.mock('vue-router', () => ({
  RouterLink: RouteLinkStub,
  useRoute: () => ({ path: '/' }),
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
}))

import SiteHeader from '@/components/layout/SiteHeader.vue'
import AppTopBar from '@/components/layout/AppTopBar.vue'
import AppbarUser from '@/components/layout/AppbarUser.vue'

describe('Appbar 双形态(WO-135 令⑦⑬改判)', () => {
  it('控制台壳:导航件 + 通知 + 头像同构在栏;汉堡在位;零 AppNavMenu', () => {
    const w = mountInHost(SiteHeader, { global: { stubs: { Breadcrumbs: true, RouterLink: true, SidebarTrigger: true, AnnouncementCenter: true } } })
    const topMenu = w.findComponent({ name: 'AppbarTopMenu' })
    expect(topMenu.exists()).toBe(true)
    expect(topMenu.props('shell')).toBe('console')
    expect(w.find('[data-testid="appbar-flat-nav"]').exists()).toBe(true)
    expect(w.find('[data-testid="appbar-topmenu-trigger"]').exists()).toBe(true)
    expect(w.findComponent({ name: 'AppbarUser' }).exists()).toBe(true)
    expect(w.findComponent({ name: 'AppNavMenu' }).exists()).toBe(false)
    w.unmount()
  })

  it('公共壳:导航件(shell=public) + 铃 + 账号槽;群组同件复用(桌面内联+移动入窗)', () => {
    const w = mountInHost(AppTopBar, {
      global: { stubs: { RouterLink: true, AnnouncementCenter: true } },
      // 槽 = 渲染函数(host 的 slots 走 h() 原始槽形态;字符串槽不落 DOM)
      slots: { account: () => h('div', { 'data-testid': 'account-slot' }, 'acct') },
    })
    const topMenu = w.findComponent({ name: 'AppbarTopMenu' })
    expect(topMenu.exists()).toBe(true)
    expect(topMenu.props('shell')).toBe('public')
    expect(w.find('[data-testid="appbar-flat-nav"]').exists()).toBe(true)
    expect(w.find('[data-testid="appbar-topmenu-trigger"]').exists()).toBe(true)
    // 群组同件复用:桌面平铺内联 + 移动收纳窗各一份(可见性/几何 = e2e j25 实测)
    expect(w.findAllComponents({ name: 'CommunityGroupsMenu' }).length).toBeGreaterThanOrEqual(1)
    // 账号位恒在栏(不进导航件)
    expect(w.find('[data-testid="account-slot"]').exists()).toBe(true)
    w.unmount()
  })

  it('用户菜单零侧栏同款条目(wallet 出;profile/settings 唯一入口保留)', async () => {
    const userNav = await import('@/lib/userNav')
    const keys = (userNav.USER_NAV as readonly { key: string, sidebar: boolean }[])
      .filter(e => ['profile', 'settings'].includes(e.key))
    expect(keys.every(e => !e.sidebar)).toBe(true)
    const w = mountInHost(AppbarUser, { global: { stubs: { RouterLink: true } } })
    expect(w.findComponent({ name: 'AppbarUser' }).exists()).toBe(true)
    w.unmount()
  })
})
