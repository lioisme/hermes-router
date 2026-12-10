/**
 * 公共域导航注册表(LUTETIUM_V2 D6 / 令⑩ · 业主第六十九次十三令)。
 *
 * 存在理由:公共壳的番外入口此前是 `components/layout/AppTopBar.vue` 里**就地硬编码的
 * 两枚 Button**(文案还借 `landing.*` 域),控制台壳 `SiteHeader.vue` 则一个公共入口都
 * 没有;同一目的地图鉴更存在三份实现(Appbar 按钮 / 关于页裸内链 / 排行榜页 PageHeader
 * 按钮)。根因与管理域同一枚(V329/V330):「有哪些入口、各自从哪进」没有唯一声明位,
 * 于是一次页面改版就能静默剪掉某功能的唯一入口,或者长出第三份。
 *
 * 本模块 = 公共域的同一张声明位(与 `lib/userNav.ts` / `lib/adminNav.ts` 同构),
 * 由顶栏「更多」收纳窗 `components/layout/AppbarTopMenu.vue` 直出,两壳全档共用
 * (UNTRIHEXIUM 令①:平铺导航 AppNavMenu 退役)。
 * 契约:
 *  * `scope` = 条目在哪个壳露面 —— `public`(仅公共壳)/ `console`(仅控制台壳)/
 *    `both`(两壳皆在)。控制台(`/usage`)两壳皆在(UNTRIENNIUM_V1 令⑤改判:
 *    顶栏按钮选中时必须**显示选中态**而非隐藏按钮 —— 旧判「登录用户本在控制台内,
 *    再给一个『进控制台』是自指」被业主令推翻,选中态由 `isActive` 呈现);
 *  * `testId` = 真机对账锚(宪法臂 `XN-14b2` / `PM-07a` 与 e2e j25 吃它)—— 入口
 *    收敛后锚点必须跟着**单源**走,否则臂会在已删除的载体上假绿;
 *  * `visibleWhen` = 公网总闸类可见条件(`stores/public-config.ts` 是唯一闸源)。
 *    判据在此只声明(**纯函数,吃上下文**),禁在本表 import store:注册表是纯数据面,
 *    才能被 vitest 与宪法臂逐条对账,也才不把 pinia 拖进 lib 层。
 */
import type { IconNode } from 'lucide'
import {
  Boxes,
  Compass,
  Info,
  LayoutDashboard,
  Trophy,
} from 'lucide'
import type { MessageKey } from '@/locales'

/** 条目在哪个壳露面(`public` = 公共壳 AuthShell/AppTopBar;`console` = 控制台壳 AppShell/SiteHeader) */
export type PublicNavScope = 'public' | 'console' | 'both'

/** 可见条件的上下文(值一律由调用方从 store 取;注册表不读 store) */
export interface PublicNavContext {
  /** 会话态(THORIUM_V1 D4/R-1:登录用户恒可见全部入口 —— 「杜绝有页面无入口」) */
  isAuthed: boolean
  /** 门户总闸(`public-config.landing_enabled`;**匿名**关态条目缺位) */
  landingEnabled: boolean
  /** 生态图鉴总闸(`public-config.ecosystem_public`;**匿名**关态条目缺位) */
  ecosystemEnabled: boolean
  /** 市场观测总闸(`public-config.rankings_public`;**匿名**关态条目缺位) */
  rankingsPublic: boolean
  /** 模型目录总闸(`public-config.models_public`;**匿名**关态条目缺位) */
  modelsPublic: boolean
}

export interface PublicNavEntry {
  /** 稳定 id(测试对账锚) */
  key: string
  /** 路由绝对路径(与 `router/index.ts` 顶层公共路由逐字同源) */
  to: string
  /** 条目名(五语键;`nav.*` 域) */
  labelKey: MessageKey
  /** 图标数据(MorphIcon 引擎消费;禁图标组件包) */
  icon: IconNode
  /** 露面壳(见 `PublicNavScope`) */
  scope: PublicNavScope
  /** 真机锚(e2e/宪法臂) */
  testId: string
  /** 可见条件(缺省 = 恒在) */
  visibleWhen?: (ctx: PublicNavContext) => boolean
}

/**
 * 声明序 = 菜单展示序 = **商业位序**(URANIUM_V1 D7 建制;**UNTRISEPTIUM_V1 令⑦
 * (第一百三十五次,2026-11-19)改判**:「顶栏的按钮的顺序要求是:控制台、模型目录、
 * 市场观测、生态图鉴、关于然后是群组、通知和头像组件。不再显示“门户”」⇒
 * portal 条目退役(路由 `/` 与 landing 页保留,仅导航面不再出门户入口),
 * 控制台升首。控制台(`/usage`)两壳皆在(UNTRIENNIUM_V1 令⑤:选中态呈现,
 * 禁隐藏按钮)。
 */
export const PUBLIC_NAV: readonly PublicNavEntry[] = [
  // UNTRISEPTIUM 令⑦:控制台居首;UNTRIENNIUM_V1 令⑤改判:scope both(两壳恒在,选中态由 isActive 呈现)
  { key: 'console', to: '/usage', labelKey: 'nav.console', icon: LayoutDashboard, scope: 'both', testId: 'appbar-console' },
  /**
   * EINSTEINIUM_V1 D4(第九十六次令④):模型目录升顶层公共面 ——
   * 匿名与登录同入口;关闸 = 运营急停(条目缺位 + 守卫回登录 + 数据面 401)。
   */
  {
    key: 'models',
    to: '/models',
    labelKey: 'nav.models',
    icon: Boxes,
    scope: 'both',
    testId: 'appbar-models',
    visibleWhen: ctx => ctx.isAuthed || ctx.modelsPublic,
  },
  /**
   * **THORIUM_V1 D4(R-1,第八十九次业主令③)改判**:入口与匿名可达性解耦 ——
   * 令③「杜绝有页面无入口」⇒ 条目对**已登录用户恒显**(FRANCIUM D5 的「关态 =
   * 导航缺位」只对**匿名**成立);公网闸回归本义 = 匿名可达性(路由守卫回登录 +
   * 数据 API 403 两腿不动)。出厂闸位(ecosystem_public/rankings_public = false)
   * 下登录态两壳仍见图鉴/市场观测入口 ⇒ 零「在册不可见」孤儿。
   */
  {
    key: 'rankings',
    to: '/rankings',
    labelKey: 'nav.rankings',
    icon: Trophy,
    scope: 'both',
    testId: 'appbar-rankings',
    visibleWhen: ctx => ctx.isAuthed || ctx.rankingsPublic,
  },
  {
    key: 'ecosystem',
    to: '/ecosystem',
    labelKey: 'nav.ecosystem',
    icon: Compass,
    scope: 'both',
    testId: 'appbar-ecosystem',
    visibleWhen: ctx => ctx.isAuthed || ctx.ecosystemEnabled,
  },
  // 「关于」恒尾(Q-6 A;UNTRISEPTIUM 令⑦ 新序末位)
  { key: 'about', to: '/about', labelKey: 'nav.about', icon: Info, scope: 'both', testId: 'appbar-about' },
] as const

/** 壳 → 条目(声明序;`visibleWhen` 在此求值,调用方零过滤逻辑)。
 *  THORIUM D4:ctx 必含 `isAuthed` —— 登录态恒显,闸门只裁**匿名**可见性。 */
export function publicNavOf(
  shell: 'public' | 'console',
  ctx: PublicNavContext,
): PublicNavEntry[] {
  return PUBLIC_NAV.filter(e =>
    (e.scope === 'both' || e.scope === shell) && (e.visibleWhen?.(ctx) ?? true),
  )
}
