/**
 * 公共基础数据服务注册表(FRANCIUM_V1 D5;第八十六次业主令⑤)。
 *
 * 门户 / 关于 / 生态图鉴 / 市场观测 / 流向分析 / 模型目录是公共数据服务,不属于控制台。
 * 「路由 / 导航 / 设置键 / 可见闸」只有这一份声明,消费面:
 *  * `router/index.ts` —— 顶层公共路由(必须早于 AppShell 注册);
 *  * `lib/publicNav.ts` —— 两壳菜单入口;
 *  * `ConsoleSettingsPage` —— 公共面开关(landing/ecosystem/rankings 三闸 +
 *    推理区的 models_public 闸);
 *  * `stores/public-config.ts` —— 配置快照与派生闸。
 *
 * EINSTEINIUM_V1 D4(第九十六次令④):非控制台功能界面与门户同地位。
 * 出厂值与迁移 127 = 全部开放;关态 = 运营急停(导航缺位 + 匿名路由回登录 +
 * 数据 API 401/403;rankings 另由 `rankings_public ∧ usage_analytics_public`
 * 两级 AND 守住)。
 */
import type { IconNode } from 'lucide'
import { Boxes, Compass, House, Trophy } from 'lucide'
import type { MessageKey } from '@/locales'
import type { SeoPublicWhen } from '@/lib/seo'

export type PublicSurfaceKey = 'portal' | 'ecosystem' | 'rankings' | 'models'

/** 设置键沿用既有四枚(改语义不改键,零迁移)。 */
export type PublicSurfaceSettingsKey = 'landing_enabled' | SeoPublicWhen

export interface PublicSurface {
  key: PublicSurfaceKey
  /** 顶层公共路由(绝对路径) */
  route: string
  labelKey: MessageKey
  icon: IconNode
  settingsKey: PublicSurfaceSettingsKey
  /** 匿名放行闸(缺省 = 恒公开,如门户) */
  publicWhen?: 'ecosystem_public' | 'rankings_public' | 'models_public'
  testId: string
}

export const PUBLIC_SURFACES: readonly PublicSurface[] = [
  { key: 'portal', route: '/', labelKey: 'nav.portal', icon: House, settingsKey: 'landing_enabled', testId: 'appbar-portal' },
  { key: 'ecosystem', route: '/ecosystem', labelKey: 'nav.ecosystem', icon: Compass, settingsKey: 'ecosystem_public', publicWhen: 'ecosystem_public', testId: 'appbar-ecosystem' },
  { key: 'rankings', route: '/rankings', labelKey: 'nav.rankings', icon: Trophy, settingsKey: 'rankings_public', publicWhen: 'rankings_public', testId: 'appbar-rankings' },
  { key: 'models', route: '/models', labelKey: 'nav.models', icon: Boxes, settingsKey: 'models_public', publicWhen: 'models_public', testId: 'appbar-models' },
] as const

export interface PublicSurfaceContext {
  landingEnabled: boolean
  ecosystemEnabled: boolean
  rankingsPublic: boolean
  modelsPublic: boolean
}

/** 四面启停判定(唯一实现;导航/路由/设置同吃)。 */
export function surfaceEnabled(surface: PublicSurface, ctx: PublicSurfaceContext): boolean {
  switch (surface.settingsKey) {
    case 'landing_enabled': return ctx.landingEnabled
    case 'ecosystem_public': return ctx.ecosystemEnabled
    case 'rankings_public': return ctx.rankingsPublic
    case 'models_public': return ctx.modelsPublic
  }
}
