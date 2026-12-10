import { INVITE_QUERY_KEY, inviteCodeOf } from '@/lib/domain/invite'
import type { RouteLocationNormalizedGeneric } from 'vue-router'

export type GuardDecision =
  | { action: 'allow' }
  | { action: 'redirect'; to: { path: string; query?: Record<string, string> } }

/** 纯函数守卫矩阵（便于单测）：requiresAuth / guestOnly / requiresAdmin /
 *  selfOrAdmin(NOVA_V1 D3:用户信息页 —— 管理员可看任意用户,本人可看自己)/
 *  registrationDisabled（HARMONY_V1 D8:站内注册关闭时 /register 重定向登录页）/
 *  publicWhen（OPAL_V1 D7 → EINSTEINIUM_V1 D4:顶层公共路由 —— `to.meta.publicWhen`
 *  声明所需设置键,对应 `/api/v1/public/config` 布尔为 true 时匿名放行;登录态恒可达,
 *  与总闸后端判定同源。AppShell 内不再有公开子路由,故不存在 requiresAuth 旁路)。*/
export function guardDecision(
  to: RouteLocationNormalizedGeneric,
  ctx: {
    authed: boolean
    admin: boolean
    userId?: string
    /** WO-111 G9-T1(令⑬):`/id/:username` 双轨的本人判定键(session.me.user.username) */
    username?: string
    registrationEnabled?: boolean
    landingEnabled?: boolean
    rankingsPublic?: boolean
    ecosystemPublic?: boolean
    modelsPublic?: boolean
  },
): GuardDecision {
  // RT-02:键与形状来自 `router/meta.ts` 的 RouteMeta 增强(官方 Augment RouterMeta 轨)。
  // 旧形态在此就地做 `as` 形状断言 = 把路由表的形状抄第二份,写错键名无人拦。
  const { requiresAuth, guestOnly, requiresAdmin, selfOrAdmin } = to.meta

  // FRANCIUM_V1 D5(令⑤):公共数据服务关态 = 匿名不可达。顶层公共路由不带
  // `requiresAuth`(匿名本可进),故闸必须在此独立判定,不能只在 requiresAuth 分支内。
  if (!ctx.authed && to.meta.publicWhen === 'rankings_public' && !ctx.rankingsPublic) {
    return { action: 'redirect', to: { path: '/login', query: safeNext(to.fullPath) } }
  }
  if (!ctx.authed && to.meta.publicWhen === 'ecosystem_public' && !ctx.ecosystemPublic) {
    return { action: 'redirect', to: { path: '/login', query: safeNext(to.fullPath) } }
  }
  if (!ctx.authed && to.meta.publicWhen === 'models_public' && !ctx.modelsPublic) {
    return { action: 'redirect', to: { path: '/login', query: safeNext(to.fullPath) } }
  }

  if (requiresAuth && !ctx.authed) {
    // EINSTEINIUM_V1 D4(EI-12):公开面已全部升顶层路由,AppShell 内零
    // `publicWhen` 子路由 ⇒ 这里不再有匿名旁路(旧分支已删除,防死代码回潮)。
    return { action: 'redirect', to: { path: '/login', query: safeNext(to.fullPath) } }
  }
  if (guestOnly && ctx.authed) {
    return { action: 'redirect', to: { path: '/dashboard' } }
  }
  // OPAL_V1 D4(业主令④):公开门户首页总闸 —— 关 → `/` 按会话态分流
  // (未登录直入登录面、已登录直入控制台;开 → 恒门户,已登录见「进入控制台」CTA)
  if (to.path === '/' && ctx.landingEnabled === false) {
    return { action: 'redirect', to: { path: ctx.authed ? '/usage' : '/login' } }
  }
  if (requiresAdmin && (!ctx.authed || !ctx.admin)) {
    // 已登录但非管理员 → 403；未登录走上面的 requiresAuth 分支（requiresAdmin 路由同时标记 requiresAuth）
    if (ctx.authed) return { action: 'redirect', to: { path: '/403' } }
  }
  // NOVA_V1 D3:selfOrAdmin = 本人 ∨ 管理员;他人且非 admin → 403。
  // WO-111 G9-T1(令⑬):`/id/:username` 双轨 —— 比对键随参数语义分流:
  // username 路径对 session.me.user.username,id 路径维持 UUID 比对。
  if (selfOrAdmin && ctx.authed && !ctx.admin) {
    const routeUsername = String(to.params.username ?? '')
    const selfHit = routeUsername
      ? routeUsername === (ctx.username ?? '')
      : String(to.params.id ?? '') === ctx.userId
    if (!selfHit) {
      return { action: 'redirect', to: { path: '/403' } }
    }
  }
  // HARMONY_V1 D8:后端关站内注册 → 前端同口径拒绝直访(提交才吃 403 已太晚);
  // OAuth 入口在登录页,不受此守卫影响。
  // VELUM_V1 D10(业主要求⑥):带邀请链接被洗到登录页时**必须带回码**,
  // 否则注册开关重新打开后码已丢失(链接是从分享者那里来的外部事实)。
  if ((to.path === '/register' || to.path.startsWith('/invite/')) && ctx.registrationEnabled === false) {
    const query: Record<string, string> = { signupClosed: '1' }
    const invite = inviteCodeOf({ ...to.params, ...to.query })
    if (invite) query[INVITE_QUERY_KEY] = invite
    return { action: 'redirect', to: { path: '/login', query } }
  }
  // VANADIUM_V1 D5(RK-05):历史分享链接 `/register?invite=X` 一次性归一为路径形态
  if (to.path === '/register') {
    const invite = inviteCodeOf(to.query as Record<string, unknown>)
    if (invite) return { action: 'redirect', to: { path: `/invite/${encodeURIComponent(invite)}` } }
  }
  return { action: 'allow' }
}

/** 仅接受站内路径（防开放重定向） */
export function safeNext(fullPath: unknown): Record<string, string> {
  if (typeof fullPath === 'string' && fullPath.startsWith('/') && !fullPath.startsWith('//')) {
    return { next: fullPath }
  }
  return {}
}

/** 登录成功后的跳转目标：优先 ?next（站内），否则仪表盘 */
export function postLoginTarget(query: Record<string, unknown>): { path: string } {
  const next = typeof query.next === 'string' ? query.next : ''
  if (next.startsWith('/') && !next.startsWith('//')) return { path: next }
  return { path: '/dashboard' }
}
