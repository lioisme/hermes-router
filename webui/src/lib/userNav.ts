/**
 * 工作台(用户域)导航注册表(COBALT_V1 D1 / 不变量 V341 · 业主第四十九次后令①)。
 *
 * 存在理由:管理域已有单源(`lib/adminNav.ts`,NICKEL_V1 D1),而**用户域条目仍是
 * `AppSidebar.vue` 里的手写数组** —— 「功能 ↔ 入口」在第一性上不对称:管理域任何
 * 一次改版都会被注册表对账臂照出,用户域却可以静默剪掉某功能的唯一入口。
 *
 * 本模块 = 用户域的同一张声明位。契约(由 `user_nav_parity.mjs` 与 vitest 双判):
 *  * **每个** AppShell 用户域页面路由(排除参数段/书签护腿)必须被某条目的 `to`
 *    段前缀覆盖(零孤儿);
 *  * **每条** 目必须指向路由表真实存在的路径(零幽灵);
 *  * 侧栏件禁再出现手写用户域数组(注册表直出);
 *  * `sidebar` = 一级常驻(侧栏条目);false = 非侧栏可达面(设置经 AppbarUser 菜单、
 *    图鉴经公共域内链 —— 仍须在册,以证「无功能无入口」不成立)。
 */
import type { IconNode } from 'lucide'
import {
  Activity,
  Award,
  CircleUserRound,
  CreditCard,
  Gift,
  KeyRound,
  MessageSquareText,
  MonitorSmartphone,
  ScrollText,
  ShieldCheck,
  Settings,
  Wallet,
} from 'lucide'
import type { MessageKey } from '@/locales'

export interface UserNavEntry {
  /** 稳定 id(测试对账锚) */
  key: string
  /** 路由绝对路径(与 `router/index.ts` 的 AppShell 子条逐字同源) */
  to: string
  /** 条目名(五语键;`nav.*` 域) */
  labelKey: MessageKey
  icon: IconNode
  /** 是否常驻侧栏(一级入口) */
  sidebar: boolean
  /** 活跃判定:精确匹配(默认落点 `/usage` 需精确,否则它在所有页都点亮) */
  exact?: boolean
  /** 仅管理员可见(默认 false) */
  adminOnly?: boolean
}

/**
 * 声明序 = 侧栏展示序(组内)。NEODYMIUM_V1 §7.2 任务域聚类 + **TERBIUM_V1 D6**
 * (第六十三次业主令⑯「按使用频率、重要性、相关性排列」)改判:
 * 计量账务(用量 → 账单 → 钱包)→ **接入与开发前置**(密钥 → 调试台 —— 自助签发/
 * 改名/删除与开发验证 = 高频面,按使用频率应前置于低频配置面)→ 目录与商业
 * (模型目录)→ 生态发现(排行榜)→ 增长(邀请恒尾);非侧栏面尾随。
 * 排序原则(登记位):使用频率 > 任务相关性 > 管理装配链;埋点数据接入后按实测微调。
 */
export const USER_NAV: readonly UserNavEntry[] = [
  { key: 'usage', to: '/usage', labelKey: 'nav.usage', icon: Activity, sidebar: true, exact: true },
  { key: 'billing', to: '/billing', labelKey: 'nav.billing', icon: ScrollText, sidebar: true },
  { key: 'wallet', to: '/wallet', labelKey: 'nav.wallet', icon: Wallet, sidebar: true },
  // RADIUM_V1 D8:用户域唯一凭据管理面(实例目录页退役)
  { key: 'credentials', to: '/credentials', labelKey: 'nav.credentials', icon: ShieldCheck, sidebar: true },
  // DUBNIUM_V1 D1(令①):「我的上游」界面退役 —— 账单页为生产/消费两型唯一交易面
  // (LAWRENCIUM_V1 D7 立项的面按最新令意改判退役;旧入口书签 301 归 /billing)。
  // TERBIUM D6(令⑯):接入与开发(密钥/调试台)前置于低频配置面(模型/计划)
  { key: 'keys', to: '/keys', labelKey: 'nav.keys', icon: KeyRound, sidebar: true },
  { key: 'playground', to: '/playground', labelKey: 'nav.playground', icon: MessageSquareText, sidebar: true },
  // EINSTEINIUM_V1 D4(令④):模型目录升顶层公共面(入口 = Appbar 公共菜单
  // `appbar-models`;不再占控制台侧栏 —— 点击即离控制台壳)。本注册表只收
  // AppShell 用户域路由(零幽灵判据),公开面归 `lib/publicNav.ts`。
  // PLUTONIUM_V1：生产者工作室（生产/消费双角色）
  { key: 'invites', to: '/invites', labelKey: 'nav.invites', icon: Gift, sidebar: true, adminOnly: false },
  // WO-162(令①③):奖励中心(任务领取 + 我的额度卡)
  { key: 'rewards', to: '/rewards', labelKey: 'nav.rewards', icon: Award, sidebar: true },
  // ── 非侧栏可达面(仍须在册;入口 = AppbarUser 菜单)──────────────────────
  // 注:图鉴(`/ecosystem`)自 COBALT_V1 D18 起属**公共领域**路由(顶层,非 AppShell
  // 子条)⇒ 不归本注册表;其入口(连门户/关于/控制台)= Appbar 的 NavigationMenu,
  // 声明位 = `lib/publicNav.ts`(LUTETIUM_V2 D6/令⑩ 收敛,旧「门户页脚 + 关于页内链」作废)。
  // SAMARIUM_V1 D3:收银台 = 支付域独立界面(非侧栏常驻;入口 = 钱包「充值」,
  // 跳转即用;**不反射**进侧栏)。
  { key: 'checkout', to: '/checkout', labelKey: 'checkout.title', icon: CreditCard, sidebar: false },
  { key: 'profile', to: '/id/:username', labelKey: 'nav.profile', icon: CircleUserRound, sidebar: false },
  { key: 'settings', to: '/settings', labelKey: 'nav.settings', icon: Settings, sidebar: false },
  { key: 'sessions', to: '/sessions', labelKey: 'nav.sessions', icon: MonitorSmartphone, sidebar: false },
] as const

/** 侧栏条目(声明序;`sidebar` 过滤由调用方给)。 */
export function userNavOf(opts: { sidebar: boolean }): UserNavEntry[] {
  return USER_NAV.filter(e => e.sidebar === opts.sidebar)
}

/**
 * 规范用户资料页路径(UNQUADUNIUM_V1 令⑧):优先 `/id/{username}`;
 * 无用户名才回落 `/user/{uuid}`(该形保留可用,服务端 noindex)。
 * 全站用户入口唯一实现 —— 禁各页再手拼 `/user/${id}`。
 */
export function userProfilePath(user: { username?: string | null, id?: string | null } | null | undefined): string {
  const username = user?.username?.trim()
  return username ? `/id/${encodeURIComponent(username)}` : `/user/${user?.id ?? ''}`
}

/** 路径段序列(前后斜杠归一)。 */
function segments(p: string): string[] {
  return p.replace(/^\/+|\/+$/g, '').split('/').filter(Boolean)
}

/** 路由被注册表覆盖的判据:存在条目其路径是**该路由的段前缀**。 */
export function coversUserRoute(entryPath: string, routePath: string): boolean {
  const a = segments(entryPath)
  const b = segments(routePath)
  if (a.length > b.length) return false
  return a.every((seg, i) => seg === b[i])
}

/**
 * 零孤儿对账:给定路由表用户域路径集合,返回**未被任何条目覆盖**的路径。
 *
 * 排除面 = 含 `:` 参数段的路由(详情/结果页由前半段覆盖判定吸收,如
 * `/payments/:topupNo`、`/user/:id`)与书签护腿(redirect-only)。调用方须自行
 * 先剔除公共路由(顶层非 AppShell 子条)。
 */
export function uncoveredUserRoutes(userPaths: readonly string[]): string[] {
  return userPaths
    .map(p => segments(p).join('/'))
    .filter(p => !p.split('/').includes(':'))
    .filter(p => !USER_NAV.some(e => coversUserRoute(segments(e.to).join('/'), p)))
    .sort()
}

/** 幽灵条目对账:注册表里没有任何真实路由可归属的条目。 */
export function ghostUserEntries(userPaths: readonly string[]): string[] {
  const routes = userPaths.map(p => segments(p).join('/'))
  return USER_NAV
    .filter(e => !routes.some(r => r === segments(e.to).join('/') || coversUserRoute(segments(e.to).join('/'), r)))
    .map(e => e.key)
    .sort()
}
