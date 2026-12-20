import { createRouter, createWebHistory, type RouteLocationNormalizedGeneric, type RouteLocationRaw, type RouteRecordRaw } from 'vue-router'
import { nextTick, watch } from 'vue'
import { onLangChange, t } from '@/locales'
import { guardDecision } from './guards'
import { resolveTitleKey, routeParamText } from '@/lib/pageTitle'
import { resetScrollHosts, shouldResetScroll } from '@/lib/scrollHost'
import { useSessionStore } from '@/stores/session'
import { useBrandStore } from '@/stores/brand'
import { usePublicConfigStore } from '@/stores/public-config'
import { PUBLIC_SURFACES } from '@/lib/publicSurfaces'
import { userProfilePath } from '@/lib/userNav'
// MOSCOVIUM_V1 D10(令⑤):chunk 预取注入(导航件悬停/聚焦/按下预取页壳 chunk)
import { configureRoutePrefetch } from '@/lib/routePrefetch'

const AppShell = () => import('@/components/layout/AppShell.vue')

/**
 * PROTACTINIUM_V1 D3:旧提供商详情 `?view=` 深链的面名 → 独立界面路径段
 * (视图身份改由路径承载;非法值/缺省 = 凭证面,与卡片点击落点一致)。
 */
function viewFace(view: unknown): 'config' | 'models' | 'credentials' {
  return view === 'config' || view === 'models' ? view : 'credentials'
}

// FRANCIUM_V1 D5(令⑤):公共基础数据服务 = 顶层公共路由,声明单源 `lib/publicSurfaces.ts`。
const SURFACE_COMPONENTS: Record<string, () => Promise<unknown>> = {
  portal: () => import('@/pages/LandingPage.vue'),
  ecosystem: () => import('@/pages/EcosystemPage.vue'),
  rankings: () => import('@/pages/RankingsPage.vue'),
  models: () => import('@/pages/ModelsPage.vue'),
}
const PUBLIC_SURFACE_ROUTES: RouteRecordRaw[] = PUBLIC_SURFACES.map(s => ({
  path: s.route,
  component: SURFACE_COMPONENTS[s.key]!,
  meta: { titleKey: s.key === 'portal' ? 'landing.pageTitle' : s.labelKey, publicWhen: s.publicWhen },
} as RouteRecordRaw))

// ACTINIUM_V1 D10:ZENITH D15 的六分区常量原供守卫白名单使用;该白名单已下移
// 到页面解析器(`ConsoleSettingsPage`)⇒ 本文件不再持有分区名单(单一住址)。

const routes: RouteRecordRaw[] = [
  // OPAL_V1 D4(第四十三次业主后令④):公开门户首页 —— `/` 直渲 LandingPage
  // (独立壳,复用 AuthShell 骨架,无侧栏)。**必须注册在 AppShell(requiresAuth)
  // 之前**:vue-router 4 同 path 先注册者胜,颠倒会遮蔽门户。
  // 关态(`landing_enabled=false`)分流在 guards(未登录 → /login、已登录 → /usage)。
  // FRANCIUM_V1 D5:门户 / 生态图鉴 / 市场观测由注册表直出;必须早于 AppShell。
  ...PUBLIC_SURFACE_ROUTES,
  // OPAL_V1 D12(第四十三次业主后令⑫):关于页 —— `/about` 公开直渲(门户壳,
  // 无 requiresAuth);番外入口 = 门户页脚 + 登录壳脚 + 关于页内链(→ /ecosystem)。
  // 公开路由必须注册在 AppShell(requiresAuth)之前 —— 同 path 先注册者胜。
  {
    path: '/about',
    component: () => import('@/pages/AboutPage.vue'),
    meta: { titleKey: 'about.pageTitle' },
  },
  {
    // WO-164 令⑦:法务页(默认停用;启用后公开可达,内容管理员配置)
    path: '/privacy',
    component: () => import('@/pages/PrivacyPage.vue'),
    meta: { titleKey: 'legal.privacyTitle' },
  },
  {
    path: '/terms',
    component: () => import('@/pages/TermsPage.vue'),
    meta: { titleKey: 'legal.termsTitle' },
  },
  {
    path: '/login',
    component: () => import('@/pages/LoginPage.vue'),
    meta: { guestOnly: true, titleKey: 'auth.loginTitle' },
  },
  // VANADIUM_V1 D5(第二十一次后令④):分享邀请链接 = **纯路径**形态 `/invite/<码>`
  // (旧 `/register?invite=` 由守卫一次性归一,RK-05)。与 /register 同层级、同 guestOnly
  // 语义 —— 放进控制台 children 会得到「外壳 + 注册页」的错形(e2e j26 首跑照出)。
  {
    path: '/invite/:invite',
    component: () => import('@/pages/RegisterPage.vue'),
    meta: { guestOnly: true, titleKey: 'auth.registerTitle' },
  },
  {
    path: '/register',
    component: () => import('@/pages/RegisterPage.vue'),
    meta: { guestOnly: true, titleKey: 'auth.registerTitle' },
  },
  // PORTAL_V3 D12:验证码与忘记密码(guest/authed 皆可达)
  {
    path: '/verify-email',
    component: () => import('@/pages/VerifyEmailPage.vue'),
    meta: { titleKey: 'authVerify.title' },
  },
  // AURUM_V1 D8:OAuth 回调(GitHub redirect URL = <origin>/auth;
  // guest/authed 双态可达 —— 绑定流由已登录用户发起,不设 guestOnly)
  {
    path: '/auth',
    component: () => import('@/oauth/pages/OAuthCallbackPage.vue'),
    meta: { titleKey: 'oauth.callbackTitle' },
  },
  {
    path: '/forgot-password',
    component: () => import('@/pages/ForgotPasswordPage.vue'),
    meta: { guestOnly: true, titleKey: 'forgot.title' },
  },
  // COBALT_V1 D18(第四十九次业主后令⑱):生态图鉴 = **公共领域**路由 —— 与关于页
  // 同族(自渲公共壳 AuthShell),**不再寄居 AppShell(控制台路由树)**;`publicWhen`
  // 保留为公网总闸(关态回登录)。SILICON_V1 D6a 正名与 OPAL D6 番外化语义不变。
  // 公开路由必须注册在 AppShell(requiresAuth)之前 —— 同 path 先注册者胜。
  // FRANCIUM_V1 D5:图鉴已由 PUBLIC_SURFACE_ROUTES 直出(见文件顶部)。
  {
    path: '/',
    component: AppShell,
    meta: { requiresAuth: true },
    children: [
      { path: '', redirect: '/usage' },
      // PORTAL_V2 D8:概览删除,书签重定向至用量总览
      { path: 'dashboard', redirect: '/usage' },
      // EINSTEINIUM_V1 D4(第九十六次令④):模型目录升**顶层公共路由**
      // (`PUBLIC_SURFACES` 直出,必须早于 AppShell) —— 匿名可达,与关于/图鉴
      // 同构;登录用户同一路径落公共壳(侧栏条目 href 不变)。
      {
        path: 'usage',
        component: () => import('@/pages/UsagePortalPage.vue'),
        meta: { titleKey: 'nav.usage' },
      },
      // FRANCIUM_V1 D5(令⑤):市场观测已升顶层公共路由(注册表直出),不再寄居控制台。
      // COBALT_V1 D18:图鉴已提升为**顶层公共域路由**;旧路径保留 redirect 护书签。
      { path: 'model-vendors', redirect: '/ecosystem' },
      // PORTAL_V2 D4:调用日志并入账单页
      { path: 'logs', redirect: '/billing' },
      {
        path: 'billing',
        component: () => import('@/pages/BillingPage.vue'),
        meta: { titleKey: 'nav.billing' },
      },
      // UNHEXTRIUM W4(令⑥):独立支付结果页退役 —— PSP 同步回跳旧链
      // (`/payments/:topupNo`)永久 redirect 到收银台当前支付单面板,防已发
      // return_url 404;状态仍以服务端拉单为准(V-018)。
      {
        path: 'payments/:topupNo',
        redirect: to => ({ path: '/checkout', query: { topup: String(to.params.topupNo ?? '') } }),
      },
      // SAMARIUM_V1 D3(业主要求③):收银台 = 支付域唯一用户面入口(充值腿 +
      // 订阅直购腿;订阅页/钱包页只负责跳入,零下单语义留在域外)。
      {
        path: 'checkout',
        component: () => import('@/pages/CheckoutPage.vue'),
        meta: { titleKey: 'checkout.title' },
      },
      // ZENITH D11:用户钱包(余额/兑换/流水;requiresAuth 由父级 AppShell meta 继承)
      {
        path: 'wallet',
        component: () => import('@/pages/WalletPage.vue'),
        meta: { titleKey: 'nav.wallet' },
      },
      // RADIUM_V1 D8(令⑥):用户域唯一凭据管理面 = /credentials;实例目录页退役。
      {
        path: 'provider-instances',
        redirect: '/credentials',
      },
      {
        path: 'credentials',
        component: () => import('@/pages/user/CredentialsPage.vue'),
        meta: { titleKey: 'nav.credentials' },
      },
      {
        path: 'credentials/new',
        component: () => import('@/pages/user/CredentialCreatePage.vue'),
        meta: { titleKey: 'provider.addCredential' },
      },
      {
        path: 'credentials/:id',
        component: () => import('@/pages/user/CredentialDetailPage.vue'),
        meta: { titleKey: 'provider.credentialDetail' },
      },
      // 旧书签只护链:旧页面不再渲染(AC-29)
      // DUBNIUM_V1 D1(令①):「我的上游」界面退役 —— 账单页为生产/消费两型唯一
      // 交易面(方向筛选 + data-direction 行指示),旧 `/upstream` 与 `/producer`
      // 书签一并归位账单。
      { path: 'producer', redirect: '/billing' },
      { path: 'upstream', redirect: '/billing' },
      { path: 'platform', redirect: '/credentials' },
      // ACTINIUM_V1 D10:此处原有第二条 `path: '/invite/:invite'`(与顶层同 path,
      // 子条用绝对路径)⇒ vue-router 先注册者胜,子条是**死记录**且让路由表自相
      // 矛盾。已删除;分享链接仍由顶层记录承载(零行为变化)。
      {
        // RUTHENIUM_V1 D11:我的邀请(个人码 + 受邀名单;V95 关系事务)
        path: 'invites',
        component: () => import('@/pages/InvitesPortalPage.vue'),
        meta: { titleKey: 'nav.invites' },
      },
      {
        // WO-162(令①③):奖励中心 —— 任务领取 + 我的额度卡
        path: 'rewards',
        component: () => import('@/pages/RewardsPortalPage.vue'),
        meta: { titleKey: 'nav.rewards' },
      },
      {
        path: 'playground',
        component: () => import('@/pages/PlaygroundPage.vue'),
        meta: { titleKey: 'nav.playground' },
      },
      {
        path: 'keys',
        component: () => import('@/pages/ApiKeysPage.vue'),
        meta: { titleKey: 'nav.keys' },
      },
      {
        // NOVA_V1 D3:用户信息页(管理员看任意用户 / 用户本人看自己;
        // 权限 = selfOrAdmin 动态守卫,他人且非 admin → 403)
        path: 'user/:id',
        component: () => import('@/pages/UserProfilePage.vue'),
        meta: { selfOrAdmin: true, titleKey: 'userProfile.title' },
      },
      {
        // WO-111 G9-T1(令⑬):双轨 URL —— `/id/{username}`(id 即用户名)与
        // `/user/{uuid}` 同页同守卫同 meta;按名解析 = GET /admin/users/by-username/
        // {username}(管理员),本人命中走会话快照(零详情请求)。
        path: 'id/:username',
        component: () => import('@/pages/UserProfilePage.vue'),
        meta: { selfOrAdmin: true, titleKey: 'userProfile.title' },
      },
      {
        // CLARITY_V1 D6(业主要求④):账号互联专属页退役。第三方登录的绑定/解绑/
        // 刷新档案已并入 `/user/:id` 本人视图(单列 + 更名「第三方登录」);
        // 两处并存 = 业主点名的功能冲突,且 `/connections` 只剩一层壳(PageHeader + 卡)。
        // 书签兼容:重定向到本人资料页(与 AppbarUser 同一取值口径)。
        path: 'connections',
        redirect: () => userProfilePath(useSessionStore().me?.user),
      },
      {
        path: 'settings',
        component: () => import('@/pages/SettingsPage.vue'),
        meta: { titleKey: 'nav.settings' },
      },
      {
        path: 'sessions',
        component: () => import('@/pages/SessionsPage.vue'),
        meta: { titleKey: 'nav.sessions' },
      },
      // ── 管理后台(PORTAL_V1 §5.3 商业命名路由;旧路径 redirect 兼容书签)──
      // CERIUM_V1 D6(业主令⑥「要求删除管理总览界面」):`/console` 总览页整链退役,
      // 旧书签 redirect 到管理域首个一级条目。UNTRIPENTIUM_V1(133次令③):
      // 业务管理首条目 = 全局用量(`/console/usage`;序 = 业主给定序,住 `lib/adminNav.ts`)。
      // 台账类子功能的一级入口 = 所属合并页侧栏条(注册表 `lib/adminNav.ts`)。
      {
        path: 'console',
        redirect: '/console/usage',
      },
      {
        // BROMINE_V1 D8（令⑨）：模型管理宿主 = 本地 Tab + `?view=` 镜像。
        // RADIUM_V1 D7(令③):Tab = 平台模型 / 上游模型。
        path: 'console/models',
        component: () => import('@/pages/console/ModelsAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.adminModels' },
      },
      {
        // 令②(第一百一十九次):公告管理(发布/撤回/浏览与已读统计)
        path: 'console/announcements',
        component: () => import('@/pages/console/AnnouncementsAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.announcements' },
      },
      // 范式先例 = `console/settings/:section`、`console/mail/:tab?`(合并页宿主形态)。
      // RADIUM_V1 D3(第八十七次业主令②⑤⑥):提供商管理 = 卡片网格宿主 + 新建页 + 三面详情。
      // FERRUM_V1 D3 的「提供商页族退役」按本令改判;旧 `console/provider-instances*`
      // 整族保留 redirect 书签腿一版(Deprecation 窗)。
      {
        path: 'console/providers',
        component: () => import('@/pages/console/ProvidersPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.providers' },
      },
      {
        path: 'console/providers/new',
        component: () => import('@/pages/console/ProviderCreatePage.vue'),
        meta: { requiresAdmin: true, titleKey: 'provider.create' },
      },
      // PROTACTINIUM_V1 D3(令④):配置编辑 / 上游模型 / 凭证 = **三个完全独立的
      // 界面**(Tab 聚合宿主退役);实例卡片本体点击 = 凭证管理(令④)。
      {
        path: 'console/providers/:id/config',
        component: () => import('@/pages/console/ProviderConfigPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'provider.config' },
      },
      {
        path: 'console/providers/:id/models',
        component: () => import('@/pages/console/ProviderModelsPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'provider.models' },
      },
      {
        path: 'console/providers/:id/credentials',
        component: () => import('@/pages/console/ProviderCredentialsPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'provider.credentials' },
      },
      {
        // 实例根路径 → 凭证管理(令④);旧 `?view=` 深链按参数映射到独立界面
        path: 'console/providers/:id',
        redirect: to => ({
          path: `/console/providers/${routeParamText(to.params.id)}/${viewFace(to.query.view)}`,
          query: {},
        }),
      },
      // PROTACTINIUM_V1 D3:旧 `?view=` 深链 → 独立界面(视图身份改由路径承载)
      {
        path: 'console/provider-instances',
        redirect: '/console/providers',
      },
      {
        path: 'console/provider-instances/:id/models',
        redirect: to => ({ path: `/console/providers/${routeParamText(to.params.id)}/models` }),
      },
      {
        path: 'console/provider-instances/:id/credentials',
        redirect: to => ({ path: `/console/providers/${routeParamText(to.params.id)}/credentials` }),
      },
      {
        path: 'console/provider-instances/:id',
        redirect: to => ({ path: `/console/providers/${routeParamText(to.params.id)}/credentials` }),
      },
      {
        path: 'console/instance-models',
        redirect: { path: '/console/models', query: { view: 'upstream' } },
      },
      {
        path: 'console/provider-credentials',
        redirect: '/console/providers',
      },
      {
        // 旧 Tab 路径只护书签（不再承载 Tab 身份）。
        path: 'console/models/platform',
        redirect: { path: '/console/models', query: { view: 'platform' } },
      },
      {
        // RADIUM_V1 D7(Q-3):模型目录面板迁入设置「数据」分区。
        // UNBIHEXIUM_V1 D3(业主令③):再迁回模型管理页(纠正反向 IA)。
        path: 'console/models/catalog',
        redirect: '/console/models',
      },
      {
        // RADIUM_V1 D7(令③):上游模型升为一等 Tab。
        path: 'console/models/upstream',
        redirect: { path: '/console/models', query: { view: 'upstream' } },
      },
      {
        path: 'console/upstream-models',
        redirect: { path: '/console/models', query: { view: 'upstream' } },
      },
      {
        path: 'console/platform-models',
        redirect: '/console/models/platform',
      },
      // NEXUS_V2 D3(REQ-03):平台模型新增/编辑独立页(随迁模型管理域;旧路径护书签)
      {
        path: 'console/models/platform/new',
        component: () => import('@/pages/console/PlatformModelEditPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'virtualModels.editPageCreateTitle' },
      },
      {
        path: 'console/models/platform/:id/edit',
        component: () => import('@/pages/console/PlatformModelEditPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'virtualModels.editPageEditTitle' },
      },
      {
        path: 'console/models/platform/:id',
        component: () => import('@/pages/console/PlatformModelDetailPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'virtualModels.detailTitle' },
      },
      {
        path: 'console/platform-models/new',
        redirect: '/console/models/platform/new',
      },
      {
        path: 'console/platform-models/:id/edit',
        redirect: to => ({ path: `/console/models/platform/${routeParamText(to.params.id)}/edit` }),
      },
      {
        path: 'console/platform-models/:id',
        redirect: to => ({ path: `/console/models/platform/${routeParamText(to.params.id)}` }),
      },
      // 商业治理(IRIDIUM_V1 令⑬):只剩兑换码;计划/订阅已删除。
      // SAMARIUM_V1 D3:支付治理 = 支付域独立界面(宿主三 Tab 收口;新一级条目
      // 住 `/console/payments/:tab`,旧 commerce 段 redirect 护书签)
      {
        path: 'console/payments',
        component: () => import('@/pages/console/ConsolePaymentsPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.payments' },
      },
      {
        // BROMINE_V1 D8（令⑨）：旧 Tab 路径只护书签。
        path: 'console/payments/:tab',
        redirect: to => ({ path: '/console/payments', query: { view: routeParamText(to.params.tab) } }),
      },
      // SAMARIUM_V1 D4(业主要求④):路由治理 = 策略/归因规则/健康与回放
      // 统一管理面(routingApi 全量消费;此前 API 在位前端零页面 = 黑箱)。
      {
        path: 'console/routing',
        component: () => import('@/pages/console/RoutingGovernancePage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.routingGovernance' },
      },
      {
        // BROMINE_V1 D8（令⑨）：旧 Tab 路径只护书签。
        path: 'console/routing/:tab',
        redirect: to => ({ path: '/console/routing', query: { view: routeParamText(to.params.tab) } }),
      },
      {
        path: 'console/commerce/payments/:tab?',
        redirect: to => {
          const t = routeParamText(to.params.tab)
          return t
            ? { path: '/console/payments', query: { view: t } }
            : { path: '/console/payments' }
        },
      },
      {
        // Gift codes now live inside the marketing surface (gift / task /
        // activity / gift code).
        path: 'console/redeem-codes',
        redirect: { path: '/console/marketing', query: { tab: 'codes' } },
      },
      {
        // 书签护腿:旧商业治理宿主一律 redirect 到新落点(深链不 404)。
        // 纯 redirect 腿**不挂** `requiresAdmin` —— 管理守卫在落点路由上执行;
        // 挂了反而让「零孤儿」判据把书签当成功能面(与 admin-nav 臂的 alias 口径同律)。
        path: 'console/commerce',
        redirect: { path: '/console/marketing', query: { tab: 'codes' } },
      },
      {
        path: 'console/commerce/redeem-codes',
        redirect: { path: '/console/marketing', query: { tab: 'codes' } },
      },
      {
        // Plans/subscriptions ledgers retired; old bookmarks land on gift codes.
        path: 'console/plans',
        redirect: { path: '/console/marketing', query: { tab: 'codes' } },
      },
      {
        path: 'console/subscriptions/:tab?',
        redirect: { path: '/console/marketing', query: { tab: 'codes' } },
      },
      {
        // BROMINE_V1 D8（令⑨）：旧 invites 路径只护书签（Tab = 同界面视图）。
        path: 'console/users/invites',
        redirect: { path: '/console/users', query: { view: 'invites' } },
      },
      {
        path: 'console/invite-relations',
        redirect: { path: '/console/users', query: { view: 'invites' } },
      },
      {
        // SILICON_V1 D8(业主第四十二次后令⑧):独立页物理退役 —— 功能太薄(单表五字段)
        // 不该占一级导航,且与设置页「摘要 + 跳转」并存 = 两处入口。现收编进
        // 设置页 API 分区(正名「服务地址」);本路由保留 **redirect** 护书签。
        path: 'console/ingress-lines',
        redirect: '/console/settings/api',
      },
      {
        // BROMINE_V1 D8（令⑨）：邮件中心宿主 = 本地 Tab + `?view=` 镜像。
        path: 'console/mail',
        component: () => import('@/pages/console/MailCenterPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.mail' },
      },
      {
        // 旧 Tab 路径只护书签。
        path: 'console/mail/:tab',
        redirect: to => ({ path: '/console/mail', query: { view: routeParamText(to.params.tab) } }),
      },
      {
        path: 'console/mail/assets/:id',
        component: () => import('@/pages/console/MailTemplateEditPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'mailTemplates.editTitle' },
      },
      {
        // ACTINIUM_V1 D10:原目标 `/console/mail/assets` **不存在路由记录**
        // (只有 `:id` 版),会被 `console/mail/:tab` 吞成 `?view=assets` ——
        // 指针说谎。现直指真实宿主形态。
        path: 'console/mail-templates',
        redirect: { path: '/console/mail', query: { view: 'assets' } },
      },
      {
        path: 'console/mail-templates/:id',
        redirect: (to) => ({ path: `/console/mail/assets/${String(to.params.id)}` }),
      },
      {
        // 平台账户功能已退役：旧书签落到支付治理（钱包流水/支付单/提现）。
        path: 'console/platform-account',
        redirect: { path: '/console/payments', query: { view: 'wallet' } },
      },
      {
        path: 'console/usage',
        component: () => import('@/pages/console/UsageAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.adminUsage' },
      },
      {
        // RUBIDIUM_V1 D1(第五十一次业主后令⑦):用户列表(合并页宿主 = 「用户管理」
        // 侧栏条;invites Tab 走 `/console/users/invites` 独立记录 —— `invites` 是
        // 必需字面量,可选段记录匹配不到它,必须另立,与 `console/usage/user/:userId` 同理由)
        path: 'console/users',
        component: () => import('@/pages/console/UsersAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.adminUsers' },
      },
      {
        // VANADIUM_V1 D5:用户维深链 = 路径段形态(UsersPage「查看用量」)。
        // 必须**另立一条记录**:`/console/usage/user/:userId?` 匹配不到基路径 ——
        // vue-router 的可选段只作用末段,`user` 是必需字面量(实测:管理端用量页整页不渲染)。
        path: 'console/usage/user/:userId',
        component: () => import('@/pages/console/UsageAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.adminUsage' },
      },
      {
        // APEX_V1 D4(要求④):独立上游用量页退役(并入提供商编辑页 ⑧ 用量区);
        // redirect 防旧书签死链。FERRUM_V1 D3:提供商编辑页随域退役 ⇒ 改锚
        // 全局用量页(管理端用量唯一界面)。
        path: 'console/upstream-usage',
        redirect: '/console/usage',
      },
      {
        // BROMINE_V1 D7（令⑧）：客户端识别 + 模型厂商识别 = 单宿主两 Tab。
        path: 'console/identification',
        component: () => import('@/pages/console/IdentificationAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.identification' },
      },
      {
        // UNHEXHEXIUM_V1 W2(令⑥):营销管理面(任务/奖励项/领取/已发卡)
        path: 'console/marketing',
        component: () => import('@/pages/console/MarketingAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.marketing' },
      },
      {
        // 旧路径只护书签：管理面改名营销（UNHEXHEXIUM_V1 W2）。
        path: 'console/rewards',
        redirect: { path: '/console/marketing' },
      },
      {
        // 旧路径只护书签：落到识别宿主对应视图。
        path: 'console/client-whitelist',
        redirect: { path: '/console/identification', query: { view: 'client' } },
      },
      {
        // 旧路径只护书签：落到识别宿主对应视图。
        path: 'console/model-vendor-rules',
        redirect: { path: '/console/identification', query: { view: 'vendor' } },
      },
      {
        // VANTAGE_V1 D8(REQ-04):第三方平台管理专属页 —— OAuth 治理唯一界面
        // (平台凭据 / 授权流程参数 / 注册总闸 / 绑定面;旧落点 = 设置页内嵌卡)
        path: 'console/oauth',
        component: () => import('@/oauth/pages/OAuthAdminPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'oauth.admin.pageTitle' },
      },
      {
        // BERKELIUM_V1 D4(第九十四次业主令③):新建 = **独立页面**(对话框退役);
        // 静态段 `providers/new` 先于 `:provider/edit` 声明,防参数腿误吞。
        path: 'console/oauth/providers/new',
        component: () => import('@/oauth/pages/OAuthProviderCreatePage.vue'),
        meta: { requiresAdmin: true, titleKey: 'oauth.admin.addTitle' },
      },
      {
        // CHROMA_V1 D5(业主要求⑤「浏览和编辑分离;编辑时可以编辑每一个配置」):
        // 列表只展示,凭据与声明字段的改动在专属页 —— 与 platform-models /
        // mail-templates 同式(「新增/编辑均为页面而非对话框」的既有契约,RECTIFY_V1 §6.1)。
        path: 'console/oauth/:provider/edit',
        component: () => import('@/oauth/pages/OAuthProviderEditPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'oauth.admin.editPageTitle' },
      },
      // UNTRISEPTIUM_V1 令③:`console/oauth/:provider/bindings`(绑定账号独立列表页)
      // 整链退役 —— 按绑定筛选收敛到用户管理列表(`/console/users?oauth_provider=…`)。
      // ZENITH D15:系统设置拆六分区子页(共用壳组件;单条目路径重定向品牌与注册)。
      // 注意:静态 redirect 记录与「可选参数」记录并存时,后者会遮蔽前者
      // (vue-router 对 /console/settings 同样命中 :section? 记录),
      // 故 :section 取必选参数 —— 空段只可能命中 redirect 记录。
      {
        // BROMINE_V1 D8（令⑨）：系统设置宿主 = 本地 Tab + `?view=` 镜像。
        path: 'console/settings',
        component: () => import('@/pages/console/ConsoleSettingsPage.vue'),
        meta: { requiresAdmin: true, titleKey: 'nav.systemSettings' },
      },
      {
        // 旧分区路径只护书签；未知分区由全局守卫回落品牌与注册。
        // UNBIHEXIUM_V1 D3(业主令③):mail 分区退役 ⇒ 书签改投邮件中心。
        path: 'console/settings/:section',
        redirect: to => {
          if (routeParamText(to.params.section) === 'mail') return '/console/mail'
          return { path: '/console/settings', query: { view: routeParamText(to.params.section) } }
        },
      },
      // 旧路径书签兼容(§5.3 R4);FERRUM_V1 D3:提供商列表退役 ⇒ 收拢到管理域首条目
      { path: 'console/channels', redirect: '/console/models' },
      // VANADIUM_V1 D4:码管理台 → 关系台账(仅护书签)
      // VANADIUM_V1 D4:码管理台 → 邀请关系台账(RUBIDIUM D1 落点 = /console/users/invites)
      { path: 'console/invites', redirect: '/console/users/invites' },
      // VENDOR_V1 旧路径 → 驱动目录(FERRUM_V1 D3:画廊随提供商面退役、单驱动无清单
      // 独立界面 ⇒ 旧书签收拢到管理域首条目,零 404)
      { path: 'console/protocols', redirect: '/console/models' },
      { path: 'console/drivers', redirect: '/console/models' },
      { path: 'console/physical-models', redirect: '/console/models/platform' },
      { path: 'console/virtual-models', redirect: '/console/models/platform' },
      { path: 'console/virtual-models/:id', redirect: to => ({ path: `/console/models/platform/${routeParamText(to.params.id)}` }) },
    ],
  },
  {
    path: '/403',
    component: () => import('@/pages/ForbiddenPage.vue'),
    meta: { titleKey: 'errors.forbiddenTitle' },
  },
  {
    path: '/:pathMatch(.*)*',
    component: () => import('@/pages/NotFoundPage.vue'),
    meta: { titleKey: 'errors.notFoundTitle' },
  },
]

const router = createRouter({
  history: createWebHistory(),
  routes,
  // CAESIUM_V1 D8(业主要求⑧ · 不变量 V50):**纵向滚动宿主自文档迁入 inset**
  // (`AppShell.vue`)。文档滚动的代价是 UA 滚动条画满视口右缘,把 Appbar 那一行
  // 也圈了进去 —— 业主原话「纵向滑动条包括了 Appbar 的区域」。
  //
  // **PLUMBUM_V1 D7(第七十一次业主令⑧ / 审计 PB-36)改判**:旧实现把「换页回顶」
  // 交给 `AppShell` 内的一条 `#app-scroll` 私有逻辑,本处则 `return false`
  // (框架兜底被主动放弃)⇒ 匿名公网腿与 `/`、`/about`、`/ecosystem` 等**文档滚动**
  // 的渲染腿换页后保留上一页位置(业主:A 页滑到底,进 B 页仍在底部)。
  // 现:宿主所有权收进 `lib/scrollHost.ts` 注册表,**本处是唯一复位点**:
  //  ① 锚点跳转 → 框架负责(内层宿主由 `scrollIntoView` 自行命中);
  //  ② 其余导航 → `{ top: 0 }` 兜底文档腿,并由 `afterEach` 复位全部已登记宿主
  //     (元素宿主如 `#app-scroll`,在 DOM 更新后于 `nextTick` 复位);
  //  ③ `history.scrollRestoration = 'manual'` 明确接管浏览器历史回滚行为。
  scrollBehavior(to) {
    if (to.hash) return { el: to.hash, behavior: 'smooth' }
    return { top: 0 }
  },
})

// PB-36:浏览器原生「历史滚动位置恢复」先关掉 —— 它只认文档,且会与注册表复位
// 打架(前退时把用户又送回底部)。显式接管 = 语义可判、可测。
if (typeof history !== 'undefined' && 'scrollRestoration' in history) {
  history.scrollRestoration = 'manual'
}

// PB-36:换页复位**全部已登记宿主**(元素宿主在 DOM 更新后复位;文档由
// `scrollBehavior` 的 `{ top: 0 }` 覆盖)。同页 query/hash 变更不复位。
router.afterEach((to, from) => {
  if (!shouldResetScroll(to, from)) return
  void nextTick(() => resetScrollHosts())
})

function installGuards(router_: typeof router) {
  const config = usePublicConfigStore()
  const brand = useBrandStore()
  router_.beforeEach(async (to) => {
    const session = useSessionStore()
    // 整页刷新时等待会话恢复完成，避免 isAdmin/isAuthed 竞态
    await session.ensureReady()
    // SUMMIT_V1 D3(业主要求③):导航即公共配置惰性 TTL 重取(触发点②);
    // 守卫读 computed 派生位,重取完成后下一跳即自愈(改注册开关不再需刷页)
    // OPAL_V1 D7:公网开放路由(`meta.publicWhen`)匿名首访必须等配置**一次就绪**
    // 再判定 —— 冷启动缺省(false)会把匿名访问公网面误弹回登录;登录态不等待
    // (现行为不变,普通路由仍走惰性 TTL 重取)。
    if (to.meta.publicWhen && !session.isAuthed) {
      await config.ensurePublicConfigReady()
    } else {
      config.ensurePublicConfigFresh()
    }
    const decision = guardDecision(to, {
      authed: session.isAuthed,
      admin: session.isAdmin,
      // NOVA_V1 D3:selfOrAdmin 动态判定(本人 id;管理员旁路)
      userId: session.me?.user.id,
      // WO-111 G9-T1(令⑬):`/id/:username` 双轨本人判定键
      username: session.me?.user.username,
      // HARMONY_V1 D8:站内(密码)注册开关 —— 关闭时 /register 直访重定向登录页
      registrationEnabled: config.registrationEnabled,
      // OPAL_V1 D4:公开门户首页总闸 —— 关态 `/` 分流(未登录 /login、已登录 /usage)
      landingEnabled: config.landingEnabled,
      // OPAL_V1 D7 → EINSTEINIUM_V1 D4:公共面总闸 —— 开态匿名放行
      //(rankings 与后端两级 AND 同源;models 与目录端点 models_public 同源)
      rankingsPublic: config.rankingsPublic,
      ecosystemPublic: config.ecosystemEnabled,
      modelsPublic: config.modelsPublic,
    })
    if (decision.action === 'allow') {
      // ACTINIUM_V1 D10:ZENITH D15 的「设置分区白名单」分支**已删除** ——
      // `console/settings/:section` 是 redirect 记录,匹配阶段即改写 `to.path`,
      // 守卫里判 `startsWith('/console/settings/')` 永假(死代码)。分区归一
      // 的责任位下移到页面解析器(`ConsoleSettingsPage` 的 `?view=` 归一 + URL 同步)。
      return true
    }
    return { path: decision.to.path, query: decision.to.query }
  })
  // HARMONY_V1 D4:标题组装单源(路由切换与语言切换共用)
  let brandWatched = false
  const applyTitle = (to: RouteLocationNormalizedGeneric) => {
    // CHROMA D6:取键解引用上收到 `lib/pageTitle.ts`(与面包屑同源;旧形态只此处解函数,
    // 面包屑漏 ⇒ 函数被当译文渲染成源码)
    const key = resolveTitleKey(to)
    // OBSIDIAN_V2 要求⑥:品牌段只可能来自内置数据(库值)。未取到时**不渲染品牌段**
    // —— 旧形态在此拼出厂厂牌名兜底 = 刷新闪出初始名的确切来源。
    const brandName = brand.brandName
    const page = key ? t(key) : ''
    // 品牌未就位时不覆盖服务端已注入的真名标题(冷启动无缓存时,旧赋值会把真名标题
    // 退回纯页面名 = 「登录」闪帧);配置到达后由下方 watch 以真名重刷。
    if (!brandName) return
    document.title = page ? `${page} · ${brandName}` : brandName
  }
  router_.afterEach((to) => {
    applyTitle(to)
    // SUMMIT_V1 D3:品牌名变更即时重刷标题(旧仅路由切换时更新;首跳注册一次)
    if (!brandWatched) {
      brandWatched = true
      watch(() => brand.brandName, () => applyTitle(router_.currentRoute.value))
    }
  })
  onLangChange(() => applyTitle(router_.currentRoute.value))
}

// MOSCOVIUM_V1 D10:预取装配(唯一注入点;resolve 就绪后导航件即可预取)
configureRoutePrefetch((to: RouteLocationRaw) => router.resolve(to))

export { installGuards }
export default router
