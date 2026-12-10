/**
 * 管理导航注册表(NICKEL_V1 D1 / 不变量 V329–V330 · 业主第四十八次后令①⑦)。
 *
 * 存在理由:管理面功能此前靠**逐页手写**维持入口 —— 侧栏两条硬编码数组 + 各页
 * 头部的横排内链条;于是「邮件 / 第三方平台 / 客户端识别」三枚被降级为
 * 他页内链,其中客户端识别的唯一入口落在**公网可开放**的排行榜页(业主令⑦点名)。
 * 根因不是谁疏漏,而是「哪些功能存在、各自从哪进」**没有唯一声明位**,任何一次
 * 页面改版都可能静默剪掉某功能的唯一入口。
 *
 * 本模块 = 该声明位。契约(由测试与宪法臂双向钉死):
 *  * **每个** `requiresAdmin` 路由必须被某条目的 `path` 段前缀覆盖(零孤儿);
 *  * **每条** 目必须指向路由表真实存在的路径(零幽灵);
 *  * 任何管理功能的入口**只能**在这张表里声明 —— 用户域/公共域源码禁 `/console`
 *    字面量(`NK-07a` 臂),侧栏两组禁再出现硬编码数组(`NK-01b` 臂);
 *  * RUBIDIUM D1 两层化:合并页条目(sidebar:true)= 侧栏一级;Tab 级条目
 *    (sidebar:false)= 合并页内 Tab,`path` 含 Tab 段且指向真实 Tab 路由。
 *  * SAMARIUM_V1 D3(第六十次业主要求③):支付治理从商业宿主迁出为一级条目
 *    (`console/payments`,sidebar:true)—— 支付治理独立界面(FERRUM_V1 D5 起订阅域退役)。
 *  * **CERIUM_V1 D6(业主令⑥)改判**:管理总览页(`ConsoleIndexPage` + 路由
 *    `console` + `overview` 条目)整链退役 —— 业主裁定「不需要这样的界面」。
 *    `sidebar:false` 条目的一级入口 = 所属合并页的侧栏条(兑换码 → 商业治理),
 *    「无功能仅住他页内链」由 NK-02a 零孤儿单腿承接;`descKey`(总览卡说明独占)
 *    与 `exact`(总览精确匹配独占)两字段随之失去消费面,一并退役。
 */
import type { IconNode } from 'lucide'
import {
  BarChart3,
  BellRing,
  CreditCard,
  Ticket,
  Cpu,
  Landmark,
  Link2,
  Mail,
  MonitorSmartphone,
  Route,
  Server,
  SlidersHorizontal,
  Trophy,
  Users,
} from 'lucide'
import type { MessageKey } from '@/locales'

/** 侧栏分组(与 `AppSidebar` 的两个管理组逐字对应;序 = 展示序) */
export type AdminNavGroup = 'business' | 'general'

export interface AdminNavEntry {
  /** 稳定 id(路由 :key / 测试对账锚 / 总览页卡 id) */
  id: string
  /** 路由基路径(与 `router/index.ts` 的 `console/...` 条逐字同源;Tab 级条目 = 含 Tab 段) */
  path: string
  /** 条目名(五语键;`nav.*` 域) */
  labelKey: MessageKey
  icon: IconNode
  group: AdminNavGroup
  /** 是否常驻侧栏(一级入口);false = 合并页内 Tab(一级入口 = 所属合并页侧栏条) */
  sidebar: boolean
}

/**
 * 声明序 = 展示序(组内)。侧栏条目序与 `NEODYMIUM_V1 §7.2` 的任务域聚类同律:
 * 业务管理 = 装配链序(模型管理 → 商业治理 → 全局用量;FERRUM_V1 D3 起提供商条目退役);
 * 通用管理 = 平台自身治理(用户 → 喂养面三枚 → 系统设置;总览条目已随 CERIUM D6 退役)。
 *
 * RUBIDIUM_V1 D1(第五十一次业主后令①②)两层化:
 *  * 合并页(`sidebar: true`) = 侧栏一级条目 —— 模型管理 / 商业治理把原四枚/四枚
 *    一级条目收拢为两枚(侧栏管理 11 → 10 条);
 *  * Tab 级功能(`sidebar: false`) = 合并页内的 Tab,`path` 直指**真实 Tab 路由**
 *    (路由表按 Tab 立静态记录 ⇒ 深链可达;原「总览页每功能恰一卡」腿已随 CERIUM D6 退役)。
 */
export const ADMIN_NAV: readonly AdminNavEntry[] = [
  // ── 业务管理(AI·Token 装配链)───────────────────────────────────────────
  // WO-156(156次令⑥):业务管理只留装配链(全局用量 → 提供商 → 模型 → 路由治理);
  // 兑换码/平台账户/支付治理属通用基础设施,迁通用设置组。`/console` 落点随首项。
  {
    id: 'usage',
    path: 'console/usage',
    labelKey: 'nav.adminUsage',
    icon: BarChart3,
    group: 'business',
    sidebar: true,
  },
  // RADIUM_V1 D3(令⑤⑥):提供商管理 = 卡片网格 → 三面(配置/上游模型/凭据)。
  // **DUBNIUM_V1 D5(第一百零二次业主令⑤)改判**:实例界面 = 表格列表
  // (全站唯一表格宿主 StackTable;`ProviderCard` 退役,动作四项入行尾菜单);
  // 三面 IA 不变。实例模型 / 实例凭据两条一级条目退役(面住提供商详情);
  // 上游模型升为模型管理 Tab。
  {
    id: 'providers',
    path: 'console/providers',
    labelKey: 'nav.providers',
    icon: Server,
    group: 'business',
    sidebar: true,
  },
  {
    // 合并页:平台模型 + 上游模型双 Tab(PROMETHIUM_V1 D5/令⑨平台第一;RUBIDIUM D1/V359 建制,Tab 身份在路径段)
    id: 'models',
    path: 'console/models',
    labelKey: 'nav.adminModels',
    icon: Cpu,
    group: 'business',
    sidebar: true,
  },
  {
    // SAMARIUM_V1 D4(业主要求④):路由治理一级条目(策略/归因规则/健康与回放)
    id: 'routing',
    path: 'console/routing',
    labelKey: 'nav.routingGovernance',
    icon: Route,
    group: 'business',
    sidebar: true,
  },
  {
    // 合并页:用户列表 | 邀请关系 双 Tab(RUBIDIUM D1;旧 /console/invite-relations redirect)
    id: 'users',
    path: 'console/users',
    labelKey: 'nav.adminUsers',
    icon: Users,
    group: 'general',
    sidebar: true,
  },
  {
    // UNHEXHEXIUM_V1 W2(令⑥⑦):营销 = 通用基础设施(非 AI 业务),归通用设置组
    // WO-166 令③:位置改判 —— 紧随用户管理之后(营销面向用户域),不再居其上方。
    id: 'marketing',
    path: 'console/marketing',
    labelKey: 'nav.marketing',
    icon: Trophy,
    group: 'general',
    sidebar: true,
  },
  {
    // WO-153 令③/④(业主裁决 Q3:收款与兑换码并非一个领域):兑换码 = **独立一级条目**。
    // 旧「商贸」宿主随域拆而退役(支付参数并入 `/console/payments`,兑换码独住本页);
    // 路径 = `console/redeem-codes`(旧 `console/commerce*` 一律书签 redirect)。
    id: 'redeem-codes',
    path: 'console/redeem-codes',
    labelKey: 'nav.adminRedeemCodes',
    icon: Ticket,
    group: 'general',
    sidebar: true,
  },
  // AURUM_V2 D7（业主令②）：平台账户 = 财务对手方（账本科目 / 结算 / 对账）
  {
    id: 'platform-account',
    path: 'console/platform-account',
    labelKey: 'nav.platformAccount',
    icon: Landmark,
    group: 'general',
    sidebar: true,
  },
  // ── 通用管理(平台治理)──────────────────────────────────────────────────

  // NICKEL D1:三枚被降级为他页内链的功能**恢复一级入口**(业主令①点名)
  {
    // SAMARIUM_V1 D3:支付治理 = 支付域独立界面(一级条目;商业宿主三 Tab 收口)
    id: 'payments',
    path: 'console/payments',
    labelKey: 'nav.payments',
    icon: CreditCard,
    group: 'general',
    sidebar: true,
  },
  {
    id: 'oauth',
    path: 'console/oauth',
    labelKey: 'nav.adminOauth',
    icon: Link2,
    group: 'general',
    sidebar: true,
  },
  {
    id: 'mail',
    path: 'console/mail',
    labelKey: 'nav.mail',
    icon: Mail,
    group: 'general',
    sidebar: true,
  },
  {
    // BROMINE_V1 D7（令⑧）：客户端识别 + 模型厂商识别合并为单宿主两 Tab；
    // 一级入口只保留这一条（旧两条路径 = redirect 书签腿）。
    id: 'identification',
    path: 'console/identification',
    labelKey: 'nav.identification',
    icon: MonitorSmartphone,
    group: 'general',
    sidebar: true,
  },
  {
    // 令②(第一百一十九次):公告管理(一套公告实体 + 阅读统计)
    id: 'announcements',
    path: 'console/announcements',
    labelKey: 'nav.announcements',
    icon: BellRing,
    group: 'general',
    sidebar: true,
  },
  {
    id: 'settings',
    path: 'console/settings',
    labelKey: 'nav.systemSettings',
    icon: SlidersHorizontal,
    group: 'general',
    sidebar: true,
  },
  // ── Tab 级功能:合并页内的 Tab(sidebar:false ⇒ 仅总览页卡;一级入口 = 宿主页侧栏条)
  // RUBIDIUM D1:`path` 直指真实 Tab 路由(路由表逐 Tab 立记录)⇒ 总览卡深链即开对应 Tab。
  // FERRUM_V1 D4（令⑦ / ADR-FR-04）：上游模型独立面退役 —— 原 `upstream-models`
  // Tab 级条目（`console/models/upstream`）随 `/console/models/upstream` 路由
  // 转 redirect 一并删除；上游模型只读视图住「平台模型详情 → 上游」。


] as const

/** 组 → 条目(声明序;`sidebar` 过滤由调用方给,便于总览页取全量)。 */
export function adminNavOf(
  group: AdminNavGroup,
  opts: { sidebar: boolean },
): AdminNavEntry[] {
  return ADMIN_NAV.filter(e => e.group === group && e.sidebar === opts.sidebar)
}

/** 路径段序列(前后斜杠归一;`console/models/platform/:id/edit` → ['console','models','platform',':id','edit']) */
function segments(p: string): string[] {
  return p.replace(/^\/+|\/+$/g, '').split('/').filter(Boolean)
}

/**
 * 路由被注册表覆盖的判据:存在条目其路径是**该路由的段前缀**。
 * `console/models` 覆盖 `console/models/platform/:id/edit`;裸 `console`(总览路由)
 * 已随 CERIUM D6 退役为 redirect 书签腿 ⇒ 零孤儿断言排除该字面量(redirect 不承载功能)。
 */
export function coversRoute(entryPath: string, routePath: string): boolean {
  const a = segments(entryPath)
  const b = segments(routePath)
  if (a.length > b.length) return false
  return a.every((seg, i) => seg === b[i])
}

/**
 * 零孤儿对账(供测试与宪法臂同吃):给定路由表的管理面路径集合,
 * 返回**未被任何条目覆盖**的路径。
 *
 * 排除面 = `console`(总览自身,它是覆盖者而非被覆盖者)与 `:section` 类参数段
 * (参数段由前半段覆盖判定吸收,无需另立条目)。
 */
export function uncoveredAdminRoutes(adminPaths: readonly string[]): string[] {
  return adminPaths
    .map(p => segments(p).join('/'))
    .filter((p) => {
      if (p === 'console') return false
      return !ADMIN_NAV.some(e => coversRoute(e.path, p))
    })
    .sort()
}

/** 幽灵条目对账:注册表里没有任何真实路由可归属的条目 */
export function ghostAdminEntries(adminPaths: readonly string[]): string[] {
  const routes = adminPaths.map(p => segments(p).join('/'))
  return ADMIN_NAV
    .filter((e) => {
      // 条目路径要么本身就是一条路由,要么是某条路由的段前缀(其子资源/编辑态登录在它名下)
      return !routes.some(r => r === e.path || coversRoute(e.path, r))
    })
    .map(e => e.id)
    .sort()
}
