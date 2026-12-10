import type { RouteLocationNormalizedGeneric } from 'vue-router'
import { describe, expect, it } from 'vitest'
import { guardDecision, postLoginTarget, safeNext } from '../guards'

function fakeRoute(fullPath: string, meta: Record<string, unknown> = {}): RouteLocationNormalizedGeneric {
  return {
    fullPath,
    path: fullPath.split('?')[0]!,
    meta,
  } as unknown as RouteLocationNormalizedGeneric
}

describe('guardDecision 守卫矩阵', () => {
  const allow = { action: 'allow' }

  it('未登录访问受保护页 → 登录页携带 next', () => {
    const d = guardDecision(fakeRoute('/dashboard', { requiresAuth: true }), { authed: false, admin: false })
    expect(d).toEqual({ action: 'redirect', to: { path: '/login', query: { next: '/dashboard' } } })
  })

  it('已登录访问受保护页 → 放行', () => {
    expect(guardDecision(fakeRoute('/dashboard', { requiresAuth: true }), { authed: true, admin: false })).toEqual(allow)
  })

  it('已登录访问 guestOnly → 回仪表盘', () => {
    expect(guardDecision(fakeRoute('/login', { guestOnly: true }), { authed: true, admin: false }))
      .toEqual({ action: 'redirect', to: { path: '/dashboard' } })
  })

  it('未登录访问 guestOnly → 放行', () => {
    expect(guardDecision(fakeRoute('/login', { guestOnly: true }), { authed: false, admin: false })).toEqual(allow)
  })

  it('非管理员访问 admin 路由 → 403', () => {
    expect(guardDecision(fakeRoute('/admin/users', { requiresAuth: true, requiresAdmin: true }), { authed: true, admin: false }))
      .toEqual({ action: 'redirect', to: { path: '/403' } })
  })

  it('管理员访问 admin 路由 → 放行', () => {
    expect(guardDecision(fakeRoute('/admin/users', { requiresAuth: true, requiresAdmin: true }), { authed: true, admin: true })).toEqual(allow)
  })

  it('未登录访问 admin 路由 → 登录页（requiresAuth 优先）', () => {
    const d = guardDecision(fakeRoute('/admin/users', { requiresAuth: true, requiresAdmin: true }), { authed: false, admin: false })
    expect(d).toEqual({ action: 'redirect', to: { path: '/login', query: { next: '/admin/users' } } })
  })

  it('公开页放行', () => {
    expect(guardDecision(fakeRoute('/403'), { authed: false, admin: false })).toEqual(allow)
  })
})

describe('OPAL_V1 D4:landing_enabled 门户总闸分流', () => {
  const allow = { action: 'allow' }

  it('开 → 未登录访问 / 放行(门户)', () => {
    expect(guardDecision(fakeRoute('/'), { authed: false, admin: false, landingEnabled: true })).toEqual(allow)
  })

  it('开 → 已登录访问 / 放行(恒门户,CTA 见「进入控制台」)', () => {
    expect(guardDecision(fakeRoute('/'), { authed: true, admin: false, landingEnabled: true })).toEqual(allow)
  })

  it('关 → 未登录访问 / 重定向登录页', () => {
    const d = guardDecision(fakeRoute('/'), { authed: false, admin: false, landingEnabled: false })
    expect(d).toEqual({ action: 'redirect', to: { path: '/login' } })
  })

  it('关 → 已登录访问 / 重定向控制台', () => {
    const d = guardDecision(fakeRoute('/'), { authed: true, admin: false, landingEnabled: false })
    expect(d).toEqual({ action: 'redirect', to: { path: '/usage' } })
  })

  it('缺省(未升级后端)→ 放行,与出厂开放同值', () => {
    expect(guardDecision(fakeRoute('/'), { authed: false, admin: false })).toEqual(allow)
  })

  it('仅精确 / 受分流,子路径不受影响', () => {
    expect(guardDecision(fakeRoute('/usage'), { authed: false, admin: false, landingEnabled: false })).toEqual(allow)
  })
})

describe('开放重定向防护', () => {
  it('safeNext 接受站内路径', () => {
    expect(safeNext('/logs?page=2')).toEqual({ next: '/logs?page=2' })
  })

  it('safeNext 拒绝协议相对路径与外域', () => {
    expect(safeNext('//evil.example.com')).toEqual({})
    expect(safeNext('https://evil.example.com')).toEqual({})
    expect(safeNext(undefined)).toEqual({})
  })

  it('postLoginTarget 优先站内 next，否则仪表盘', () => {
    expect(postLoginTarget({ next: '/logs' })).toEqual({ path: '/logs' })
    expect(postLoginTarget({ next: '//evil.com' })).toEqual({ path: '/dashboard' })
    expect(postLoginTarget({})).toEqual({ path: '/dashboard' })
  })
})

describe('NOVA_V1 D3:selfOrAdmin 用户信息页守卫', () => {
  const allow = { action: 'allow' }
  const meta = { requiresAuth: true, selfOrAdmin: true }
  const routeWith = (id: string) =>
    ({
      ...fakeRoute(`/user/${id}`, meta),
      params: { id },
    }) as RouteLocationNormalizedGeneric

  it('本人访问 → 放行', () => {
    expect(guardDecision(routeWith('u-1'), { authed: true, admin: false, userId: 'u-1' })).toEqual(allow)
  })

  it('非 admin 访问他人 → 403', () => {
    expect(guardDecision(routeWith('u-2'), { authed: true, admin: false, userId: 'u-1' }))
      .toEqual({ action: 'redirect', to: { path: '/403' } })
  })

  it('admin 访问任意用户 → 放行', () => {
    expect(guardDecision(routeWith('u-2'), { authed: true, admin: true, userId: 'u-1' })).toEqual(allow)
  })

  it('未登录 → 登录页携带 next', () => {
    const d = guardDecision(routeWith('u-1'), { authed: false, admin: false, userId: undefined })
    expect(d).toEqual({ action: 'redirect', to: { path: '/login', query: { next: '/user/u-1' } } })
  })
})

describe('WO-111 G9-T1(令⑬):selfOrAdmin `/id/:username` 双轨守卫', () => {
  const allow = { action: 'allow' }
  const meta = { requiresAuth: true, selfOrAdmin: true }
  const routeWithName = (username: string) =>
    ({
      ...fakeRoute(`/id/${username}`, meta),
      params: { username },
    }) as RouteLocationNormalizedGeneric

  it('本人(用户名命中)→ 放行', () => {
    expect(guardDecision(routeWithName('alice'), { authed: true, admin: false, userId: 'u-1', username: 'alice' })).toEqual(allow)
  })

  it('非 admin 访问他人用户名 → 403', () => {
    expect(guardDecision(routeWithName('bob'), { authed: true, admin: false, userId: 'u-1', username: 'alice' }))
      .toEqual({ action: 'redirect', to: { path: '/403' } })
  })

  it('admin 访问任意用户名 → 放行', () => {
    expect(guardDecision(routeWithName('bob'), { authed: true, admin: true, userId: 'u-1', username: 'alice' })).toEqual(allow)
  })
})
