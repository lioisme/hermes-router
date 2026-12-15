/**
 * URL 形态策略单源(VANADIUM_V1 D5 / V115,第二十一次后令④)。
 *
 * 规则 = **页面身份必须在路径段**;`?` 只准承载「一次性票据」(回跳目标、会话态提示、
 * 外部 IdP 契约),且逐文件在册。判据是集合对账,不是「有没有 ?」—— 全禁 `?` 会打掉
 * OAuth 回调(RFC 6749 §4.1.2 的形态,改它 = 破坏协议)与登录回跳。
 *
 * 新增加载查询串的落点 = 必须同时在这里登记理由,否则 `url-shape.spec` 判红。
 */

/** 允许读写路由查询串/参数化 URL 的文件(相对 `webui/src`) */
export const QUERY_ALLOWED_FILES = [
  // 守卫:?next 回跳票据、?signupClosed 提示、历史 /register?invite= 一次性归一(RK-05)
  'router/guards.ts',
  // 守卫决策的执行体(把上一条产出的票据交给 vue-router)
  'router/index.ts',
  // 登录页:读取上述三类票据后推路径形态目标
  'pages/LoginPage.vue',
  // 全局守卫之外的登录腿:未登录时把 fullPath 存进 ?next
  'main.ts',
  // 验证码页:用户名/邮箱是「预填值」而非页面身份
  'pages/VerifyEmailPage.vue',
  // 门户首页(OPAL_V1 D4):未登录 CTA 携带 ?next=/usage 回跳票据(与登录页同一契约)
  'pages/LandingPage.vue',
  // OAuth 回调:?provider&code&state 由第三方 IdP 原样带回,不可改形态
  'oauth/pages/OAuthCallbackPage.vue',
  // UNPENTENNIUM D1(widget 桥):telegram 载荷 = ?provider&code&state 桥接既有
  // 回调页(code = widget 载荷 JSON;同一票据契约,复用而非新形态)
  'components/oauth/TelegramLoginWidget.vue',
  // SAMARIUM_V1 D3:收银台意图(?plan&cycle= 直购腿 / ?amount= 充值腿)——
  // 解析单源 lib/checkout.ts;query 是**跨页意图票据**(订阅页/钱包页 → 支付域),
  // 形态由 parseCheckoutIntent 白名单收口
  'pages/CheckoutPage.vue',
  // SAMARIUM_V1 D3:订阅页「去收银台」跳入(query:{plan,cycle} 出站票据构造,
  // 与 CheckoutPage 入站解析同契约)
  // BROMINE_V1 D8（令⑨）：宿主 Tab 的 `?view=` 同页镜像（单点消费；replace 不产生历史）。
  // 查询串是**视图状态**而非页面身份，旧 Tab 路径已全部 redirect。
  'composables/useTabView.ts',
  // ACTINIUM_V1 D7(第八十八次业主令①):驱动卡整卡导航到
  // `/console/providers/new?driver=<name>` —— 选择态是**跨页意图票据**,
  // 页面身份仍是路径段(与 V66「点击厂商 = 一次导航」同范式;入站解析单源 =
  // `pages/console/ProviderCreatePage.vue` 的 `driverParam`)。
  // 2026-12-15 令⑤:凭证列表把当前筛选实例作为 `?instance=<id>` 预选票据带到
  // 独立创建页;页面身份仍是 `/credentials/new` 路径段。
  'pages/user/CredentialCreatePage.vue',
  'components/console/DriverCard.vue',
  // ACTINIUM_V1 D10(第八十八次业主令⑦):设置分区白名单从路由守卫**下移**到本页
  // (守卫里那段因 redirect 先于守卫解析而恒不执行 = 死代码)。`?view=` 仍是
  // **同页视图状态**(useTabView 单源),本页只负责把非法值归一后回写 URL。
  'pages/console/ConsoleSettingsPage.vue',
  // ACTINIUM_V1 D7(第八十八次业主令①④):驱动选择态住 `?driver=`(入站解析单源)。
  // 页面身份仍是路径段(`/console/providers/new`);查询串只承载「选了哪个驱动」,
  // 使「配置态 ↔ 选择态」的原生后退与深链成立(零内存态)。
  'pages/console/ProviderCreatePage.vue',
  // LAWRENCIUM_V1 D3(令⑥):实例创建成功回列表并高亮新卡 —— `?created=<id>`
  // 是**一次性呈现票据**(非页面身份);列表身份仍是路径段 `/console/providers`。
  'pages/console/ProvidersPage.vue',
  // UNHEXTRIUM W3/W4(令③⑥):支付单行「继续支付」构造 `/checkout?topup=<单号>`
  // —— 单号只是服务端拉单身份(非页面身份),页面仍是 `/checkout`。
  'components/app/PaymentOrdersCard.vue',
  // RUTHENIUM D11 / WO-166:邀请码兼容形态 `/register?invite=<码>` 与路径形态
  // `/invite/<码>` 同键。查询串只是**一次性预填票据**,注册页身份仍是 `/register`。
  'pages/RegisterPage.vue',
] as const
