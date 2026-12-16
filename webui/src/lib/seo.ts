/**
 * 公开面检索元数据的**唯一声明**(UNQUADUNIUM_V1 令①)。
 *
 * 消费面:
 *  * `directives`/守卫 —— 路径语义仍住 `router/index.ts` 与 `guards.ts`,本表不接管权限;
 *  * `vite.config.ts::seoManifest()` —— 构建期把本表 × 五语词典落成
 *    `webui/dist/seo-manifest.json`,由 Rust 文档腿读取;
 *  * 服务端 `web.rs` —— 按路径选 title/description/canonical/noindex,并据此产
 *    `/sitemap.xml` 与 `/robots.txt`;
 *  * `lib/__tests__/route-manifest.spec.ts` —— 与 `router/index.ts` 的字面 path 对账
 *    (新增路由不登记 = 门禁红,防服务端把真实页面当 404)。
 *
 * 纪律:本文件只放**路径 + 词典键**;文案一律住 `locales/*.ts`(五语同步门禁管辖)。
 */
export type SeoPublicWhen = 'ecosystem_public' | 'rankings_public' | 'models_public'

export interface SeoRoute {
  /** vue-router 路径(可含 `:param`) */
  path: string
  /** 页面标题词典键(服务端拼 ` · 品牌`;缺键由构建期 manifest 插件直接失败) */
  titleKey: string
  /** 检索摘要词典键 */
  descriptionKey: string
  /** 是否允许搜索引擎收录(私有面/跳转面恒 false) */
  indexable: boolean
  /** 公共面总闸(关态时站点地图不列;与 `lib/publicSurfaces.ts` 同键) */
  publicWhen?: SeoPublicWhen
}

/** 可索引与不可索引但**必须存在**的页面(后者服务端返回 200 壳 + noindex)。 */
export const SEO_ROUTES: readonly SeoRoute[] = [
  { path: '/', titleKey: 'landing.pageTitle', descriptionKey: 'seo.landing', indexable: true },
  { path: '/about', titleKey: 'about.pageTitle', descriptionKey: 'seo.about', indexable: true },
  { path: '/privacy', titleKey: 'legal.privacyTitle', descriptionKey: 'seo.privacy', indexable: false },
  { path: '/terms', titleKey: 'legal.termsTitle', descriptionKey: 'seo.terms', indexable: false },
  { path: '/models', titleKey: 'nav.models', descriptionKey: 'seo.models', indexable: true, publicWhen: 'models_public' },
  { path: '/ecosystem', titleKey: 'nav.ecosystem', descriptionKey: 'seo.ecosystem', indexable: true, publicWhen: 'ecosystem_public' },
  { path: '/rankings', titleKey: 'nav.rankings', descriptionKey: 'seo.rankings', indexable: true, publicWhen: 'rankings_public' },
  { path: '/login', titleKey: 'auth.loginTitle', descriptionKey: 'seo.login', indexable: false },
  { path: '/register', titleKey: 'auth.registerTitle', descriptionKey: 'seo.register', indexable: false },
  { path: '/forgot-password', titleKey: 'forgot.title', descriptionKey: 'seo.login', indexable: false },
  { path: '/verify-email', titleKey: 'authVerify.title', descriptionKey: 'seo.site', indexable: false },
  { path: '/invite/:invite', titleKey: 'auth.registerTitle', descriptionKey: 'seo.register', indexable: false },
  { path: '/auth', titleKey: 'oauth.callbackTitle', descriptionKey: 'seo.site', indexable: false },
  { path: '/403', titleKey: 'errors.forbiddenTitle', descriptionKey: 'seo.site', indexable: false },
] as const

/**
 * 私有面前缀(服务端 noindex / robots Disallow 同源)。含参数路径按前缀覆盖:
 * `/credentials/123`、`/payments/xxx`、`/id/alice`、`/user/<uuid>` 全族收口。
 */
export const PRIVATE_PREFIXES: readonly string[] = [
  '/console',
  '/admin',
  '/usage',
  '/billing',
  '/payments',
  '/checkout',
  '/wallet',
  '/credentials',
  '/invites',
  '/rewards',
  '/playground',
  '/keys',
  '/id',
  '/user',
  '/settings',
  '/sessions',
] as const

/**
 * 客户端已退役但保留书签的路径(redirect-only 路由;服务端必须放行 200 壳 + noindex)。
 * 与 `router/index.ts` 的顶层/AppShell 子跳转逐条对账(vitest `seo-manifest.spec.ts`)。
 */
export const KNOWN_REDIRECT_PATHS: readonly string[] = [
  '/connections',
  '/dashboard',
  '/model-vendors',
  '/logs',
  '/provider-instances',
  '/producer',
  '/upstream',
  '/platform',
] as const

/** 前缀命中(段边界;`/usage` 不吃 `/usagefoo`)。 */
export function isPrivatePath(path: string): boolean {
  return PRIVATE_PREFIXES.some(p => path === p || path.startsWith(`${p}/`))
}

/** 单个路径段通配匹配(`:param` 吃任意非空段;`*` 吃剩余)。 */
export function pathMatchesPattern(pattern: string, path: string): boolean {
  const a = pattern.split('/').filter(Boolean)
  const b = path.split('/').filter(Boolean)
  for (let i = 0; i < a.length; i++) {
    const seg = a[i]!
    if (seg === '*') return true
    if (i >= b.length) return false
    if (seg.startsWith(':')) {
      if (!b[i]) return false
      continue
    }
    if (seg !== b[i]) return false
  }
  return a.length === b.length
}

/** 服务端放行判据(公开放行路由 / 私有前缀 / 书签跳转)。 */
export function isKnownDocumentPath(path: string): boolean {
  return SEO_ROUTES.some(r => pathMatchesPattern(r.path, path))
    || KNOWN_REDIRECT_PATHS.some(p => pathMatchesPattern(p, path))
    || isPrivatePath(path)
}
