import { expect, type Page, type Request } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { dirname, join } from 'node:path'
import { STORAGE_KEYS } from '../../src/lib/storage'

/**
 * T9 公共助手。
 *
 * * `env` —— 引导器导出的运行环境(baseURL / 账号 / 实体 id);
 * * `expectNoRefetch` —— **D1 范式**断言:写操作后不得出现整表重取请求
 *   (行级就地更新 = 前端 patchItem,而非重新拉取列表);
 * * `switchLang` —— 五语切换(持久化到 `STORAGE_KEYS.lang`,键名从 `src/lib/storage.ts` 取),
 *   供 i18n 矩阵复用。
 */
const here = dirname(fileURLToPath(import.meta.url))

export interface E2EEnv {
  base: string
  mockBase: string
  runId: string
  mailPort: number
  users: { admin: string; user: string; password: string; adminPassword: string }
  ids: { alice: string; admin: string; bob: string; carol: string }
  /** J8 兑换码核销:一枚有效明码(种子生成) */
  redeem: { code: string }
  /** HORIZON D13 m01 路由矩阵:详情页实体 id */
  channels: { a: number }
  instances: { a: number }
  vms: { chat: number }
  /** PALLADIUM D2:引导器登记的备用 origin(与页面 origin 异源但可达) */
  ingress: { altOrigin: string }
  /** BISMUTH_V1 批次三:支付通道种子(引导器以管理员创建;J27 自算 EPay md5 签名) */
  payment: { providerId: number; pid: string; secret: string; checkoutHost: string }
}

export const env: E2EEnv = JSON.parse(readFileSync(join(here, '..', '.state', 'env.json'), 'utf8'))

/** 每 worker 内复用的管理员 token(见 apiLogin 注释)。 */
let adminLogin: { tokens: { access_token: string, refresh_token: string }, until: number } | null = null

/** 引导器 SMTP 收件池读口:最近一封投给 toAddr(包含匹配)的信;无则 null。 */
export async function readMail(page: Page, toAddr: string): Promise<{ from: string, to: string[], data: string } | null> {
  const res = await page.request.get(`http://127.0.0.1:${env.mailPort}/__mail`, { params: { to: toAddr } })
  if (res.status() !== 200) return null
  return res.json()
}

/**
 * 从信件正文提取验证码(len 随 settings code_length)。
 *
 * 邮件 HTML 内联 CSS 十六进制色值(如 `color:#111827`,Tailwind gray-900)
 * 与正文数字混排,裸 `\d{len}` 会先命中色值致取错码。故先剔除 `#` 前缀的
 * 十六进制串,再匹配独立(前后非数字)的 len 位数字串。
 */
export function extractCode(message: { data: string } | null | undefined, len = 6): string {
  const stripped = (message?.data ?? '').replace(/#[0-9a-fA-F]{6}\b/g, ' ')
  const re = new RegExp(`(?<!\\d)\\d{${len}}(?!\\d)`)
  const m = stripped.match(re)
  if (!m) throw new Error(`no ${len}-digit code in mail to`)
  return m[0]
}

/** 轮询等待验证码邮件到达(发信异步;缺省 8s)。 */
export async function waitMailCode(page: Page, toAddr: string, len = 6, timeoutMs = 45000): Promise<string> {
  const dl = Date.now() + timeoutMs
  while (Date.now() < dl) {
    const msg = await readMail(page, toAddr)
    if (msg) {
      const c = extractCode(msg, len)
      if (c) return c
    }
    await page.waitForTimeout(300)
  }
  throw new Error(`no mail code to ${toAddr} within ${timeoutMs}ms`)
}

/** 首访入口:等待应用挂载(nav / 表单任一可见)。 */
export async function gotoApp(page: Page, path = '/') {
  await page.goto(path, { waitUntil: 'domcontentloaded' })
  await expect(page.locator('#app')).toBeVisible()
}

/**
 * 断言「动作期间零列表重取」。
 * 判定面:对同一资源集合的 `GET`(列表端点)在动作窗口内不得出现。
 * 用法:
 * ```ts
 * const guard = expectNoRefetch(page, [/\/admin\/users\?/])
 * await page.getByRole('button', { name: '启用' }).click()
 * await guard.assert()
 * ```
 */
export function expectNoRefetch(page: Page, patterns: RegExp[]) {
  const hits: string[] = []
  const listener = (req: Request) => {
    if (req.method() !== 'GET') return
    const url = req.url()
    if (patterns.some((re) => re.test(url))) hits.push(url)
  }
  page.on('request', listener)
  return {
    hits,
    async assert() {
      page.off('request', listener)
      expect(hits, `写操作后不得整表重取;实际命中:\n${hits.join('\n')}`).toHaveLength(0)
    },
    stop() { page.off('request', listener) },
  }
}

/**
 * 语言切换(写**独立单值键** `hermes-router:lang` 并重载)。
 * STACK_V1 DM-03:语种从 UI 偏好 JSON 里拆出 ⇒ 旧形态往 `hermes-router:ui` 塞 lang
 * 的写法会静默失效(i18n 矩阵八个用例就是这么红的 —— e2e 夹具是存储契约的
 * 第二份抄写位,必须跟着载体走)。键名从 `src/lib/storage.ts` 取,不再手抄。
 */
export async function switchLang(page: Page, lang: string) {
  await page.evaluate(([l, key]) => {
    localStorage.setItem(key, l)
  }, [lang, STORAGE_KEYS.lang] as const)
  await page.reload({ waitUntil: 'domcontentloaded' })
}

/** 读取公开配置(未登录可见面的数据源)。 */
export async function publicConfig(page: Page) {
  const res = await page.request.get('/api/v1/public/config')
  expect(res.status()).toBe(200)
  return res.json()
}

/** 断言无控制台错误(旅程末统一调用;收集而非立即失败)。 */
export function collectConsoleErrors(page: Page) {
  const errors: string[] = []
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()) })
  page.on('pageerror', (e) => errors.push(String(e)))
  return errors
}

// ---------------------------------------------------------------------------
// 鉴权助手:page.request 不共享 cookie/localStorage,JWT 必须经 `Authorization`
// 头直发;`loginAs` 将 access/refresh 注入 localStorage 供页面内 store 消费。
// ---------------------------------------------------------------------------

/** 直连 `/auth/login` 取 token 对(不触碰浏览器存储)。 */
export async function apiLogin(page: Page, username: string, password: string): Promise<{ access_token: string, refresh_token: string }> {
  // 全矩阵有 60+ 处 admin 登录;每次登录都在 user_sessions 里新建一行,而会话
  // 上限 100 会把 **storageState 里的种子 admin 会话**挤掉(late-run UI 用例
  // 因此 401 → 元素消失,随机红)。管理员凭据复用一枚 token,/auth/me 只验签
  // 不铸会话;凭据仍正确、判据不变。
  const admin = username === env.users.admin && password === env.users.adminPassword
  if (admin && adminLogin && adminLogin.until > Date.now()) {
    const me = await page.request.get('/api/v1/auth/me', {
      headers: { Authorization: `Bearer ${adminLogin.tokens.access_token}` }, timeout: 10_000,
    })
    if (me.ok()) return adminLogin.tokens
    adminLogin = null
  }
  // debug 网关的 Argon2(64MiB×3) 在 4 worker 并发登录时会超过默认 10s 动作预算。
  const res = await page.request.post('/api/v1/auth/login', { data: { username, password }, timeout: 30_000 })
  expect(res.status(), `login ${username}: ${res.status()}`).toBe(200)
  const tokens = await res.json()
  if (admin) adminLogin = { tokens, until: Date.now() + 30 * 60_000 }
  return tokens
}

/** 管理员 token(种子 valadm;供 adminApi 建户/改 settings 等编排)。 */
export async function adminToken(page: Page): Promise<string> {
  const { access_token } = await apiLogin(page, env.users.admin, env.users.adminPassword)
  return access_token
}

/** 带 `Authorization: Bearer` 的管理端 API 门面(方法小写)。 */
export function adminApi(page: Page, token: string) {
  const h = { Authorization: `Bearer ${token}` }
  return {
    async get(url: string) { return page.request.get(url, { headers: h }) },
    async post(url: string, data?: unknown) { return page.request.post(url, { headers: h, data }) },
    async put(url: string, data?: unknown) { return page.request.put(url, { headers: h, data }) },
    async patch(url: string, data?: unknown) { return page.request.patch(url, { headers: h, data }) },
    async delete(url: string) { return page.request.delete(url, { headers: h }) },
  }
}

/**
 * 以任意账号登录并把 token 对注入 localStorage 后导航(path 缺省 /usage)。
 * 用于需专用账号(付费订阅/改密等会污染 alice 的破坏性旅程)。
 */
export async function loginAs(page: Page, username: string, password: string, path = '/usage') {
  const { access_token, refresh_token } = await apiLogin(page, username, password)
  // RADIUM_V1 D12：token **先于任何页面脚本**写入（init script），不再先落 `/login` 再导航。
  // 旧形态先 `goto('/login')` ⇒ 应用启动读到的仍是项目 storageState 里那对**陈旧** token，
  // 于是刷新链打一发 401（控制台错误），长跑（>token TTL）后逐条变成「零控制台错误」用例的假红。
  // 判据未放宽：仍是同一对真 token、仍要求零控制台错误；只是不再故意先制造一次失效请求。
  await page.addInitScript((tokens: { a: string, r: string }) => {
    localStorage.setItem('hermes-router:access', tokens.a)
    localStorage.setItem('hermes-router:refresh', tokens.r)
  }, { a: access_token, r: refresh_token })
  await page.goto(path, { waitUntil: 'domcontentloaded' })
  await expect(page.locator('#app')).toBeVisible()
}

/**
 * 路由表 → **独立 UI 面**清单(有 `component:` 且非 `redirect:` 的记录;布局壳 `/` 除外)。
 *
 * 为什么读源码而不是 import `router/index.ts`:那个模块 import 了全部 `.vue` 页面,
 * Playwright 的 node 侧跑不动;而「覆盖矩阵由路由表派生」要的就是**同一份事实**——
 * 读文本 + 只认 `path:`/`component:`/`redirect:` 三个键,是唯一不需要构建步骤的取法。
 * 派生失准(漏页/多页)的表现:对账用例把差异整条打印出来,一眼可辨。
 */
export function routerSurfacePatterns(): string[] {
  const src = readFileSync(join(here, '..', '..', 'src', 'router', 'index.ts'), 'utf8')
  const lines = src.split('\n')
  const out: string[] = []
  for (let i = 0; i < lines.length; i += 1) {
    const m = /^\s*path:\s*'([^']+)'/.exec(lines[i] ?? '')
    if (!m) continue
    // 记录体一般 8 行内出现 component:/redirect;(取 12 行容组件懒导入的换行形态)
    const win = lines.slice(i, i + 12).join('\n')
    const comp = win.indexOf('component:')
    const red = win.indexOf('redirect:')
    if (comp < 0 || (red >= 0 && red < comp)) continue
    const p = m[1] as string
    if (p === '/') continue
    out.push(p.startsWith('/') ? p : `/${p}`)
  }
  return [...new Set(out)]
}

/** 路由模式 → 可匹配具体路径的式子(`:x` 一段、`:x?` 可缺省段;尾部斜杠宽容)。 */
export function patternToRe(pattern: string): RegExp {
  const norm = pattern.startsWith('/') ? pattern : `/${pattern}`
  const body = norm
    .replace(/[.+^${}()|[\]\\]/g, '\\$&')
    .replace(/\/:[^/]+\?/g, '(?:/[^/]+)?')
    .replace(/:[^/]+/g, '[^/]+')
  return new RegExp(`^${body}/?$`)
}

/**
 * 全站路由清单(几何门禁与重复文本门禁**共用一份** —— 两份清单必然漂移,
 * 曾是 m01 与探针覆盖不一致的根因)。含匿名面、裸壳与系统设置五分区。
 *
 * NIOBIUM_V1 D5/V123:清单**不再靠人手维护完整性** —— `m01` 的
 * 「路由面覆盖矩阵自证」用例读 `src/router/index.ts` 的全部**有组件的**记录做对账,
 * 新增一页而没进本清单 ⇒ 当场红(匿名面走 `anonRoutes()` 的在册豁免,理由逐条写明)。
 * 本清单曾经漏掉 `/invites` 等 7 条接入路由 —— 业主报「邀请页 URL 溢出」时,
 * 全站几何/重复文本/a11y 四道类级门禁从未加载过那一页,这就是覆盖口径不一致的代价。
 */
export function appRoutes(): string[] {
  return [
    // 工作台
    // OPAL_V1 D4(第四十三次业主后令④):公开门户首页 —— `/` 直渲 LandingPage 门户壳
    // (无守卫;首个 `/` 记录先注册者胜,admin 态直访也落门户壳)。矩阵单源纪律
    // (NIOBIUM D5/V123):新增公开面不登记 = m01 几何 / d01 重复文本 / j22 代码形状 /
    // a01 a11y 四道类级门禁都看不见这一屏(门户首页此前从未进任何类级闸)。
    '/',
    '/usage',
    // SILICON_V1 D1(业主第四十二次后令①):排行榜页是本令折叠掉帧的**点名面**,
    // 此前从未进窄屏几何矩阵 ⇒ 与 /usage 一并纳入。
    '/rankings',
    // XENON_V1 D8(第四十次业主后令④):模型厂商图鉴 —— 新增页面必须进矩阵,
    // 否则 m01 窄屏几何 / d01 同屏重复文本 / a01 axe 三道闸都看不见这一屏
    // (本表与路由表的对账臂即为此存在)。
    '/ecosystem',
    // RADIUM_V1 D8(令⑥):用户域唯一凭据管理面(实例目录页退役,旧路径仅 redirect)
    '/credentials',
    // 2026-12-15 令⑤:添加凭证 = 独立创建页,进同一窄屏几何/重复文本/axe 矩阵
    '/credentials/new',
    // 2026-12-15 令⑥:活动中心(任务清单弹层),进同一矩阵
    '/rewards',
    // SAMARIUM_V1 D3:收银台(支付域独立界面;intent 驱动但为完整功能页,
    // 按矩阵单源纪律入列 —— 豁免登记行随之撤销)
    '/checkout',
    '/models',
    // GERMANIUM_V1 批次五(业主令④):商城与本人订单两屏必须进矩阵
    // (m01 几何 / j22 代码形状文本 / j23 弹层判据都只跟路由表走,漏一行 = 这三道闸看不见这一屏)
    '/billing',
    '/wallet',
    // BISMUTH_V1 批次三(V-018):支付结果页 —— 矩阵用「不存在的单号」进,
    // 判的是**中性空态的窄屏几何**(该页是资金面唯一会长期停在空态的屏)
    '/payments/00000000000000000000000000000000',
    // NIOBIUM D5:R1 的案发现场(VANADIUM 期就接入,从未进矩阵)
    '/invites',
    '/playground',
    '/keys',
    `/user/${env.ids.alice}`,
    // CLARITY_V1 D6(要求④):`/connections` 专属页已退役为 redirect,
    // 其落地面 = 上一行的本人资料页 ⇒ 路由矩阵不再单列(矩阵只计独立 UI 面)
    '/settings',
    // FERRUM_V1 D3(ADR-FR-03/11;AC-10):管理端提供商页面族(列表/画廊/新建/编辑/模型)
    // 整链退役 —— 路由只余 redirect 书签腿(redirect 记录不入本矩阵;矩阵只计独立 UI 面)。
    // 供给接入面在用户侧「模型托管」(D4),管理端审裁视图住「平台模型详情 → 上游」。
    // RUBIDIUM_V1 D1(第五十一次业主后令①②):管理侧 Tab 化合并 —— 矩阵逐 Tab 访问
    // (Tab 身份在路径段 ⇒ 每一 Tab 都是独立 UI 面;子资源编辑/详情页随迁新路径)。
    // FERRUM_V1 D12(m01 基线求实):`/console/models` 与 `/console/platform-account`
    // 两条在役管理面从未进矩阵 —— 自证臂当场红,属 D11「改锚」档 ⇒ 补登。
    // RADIUM_V1 D3/D4(令②⑤):模型目录迁设置、提供商卡片页入矩阵;老三条一级页退役(仅 redirect)。
    '/console/models',
    '/console/providers',
    '/console/models/platform',
    '/console/models/platform/new',
    `/console/models/platform/${env.vms.chat}/edit`,
    `/console/models/platform/${env.vms.chat}`,
    // SAMARIUM D3/D4:支付治理与路由治理独立管理面(参数化 :tab 各枚一静态腿)
    '/console/payments',
    '/console/payments/orders',
    // FERRUM_V1 D7(令⑦;Q-2 人工打款 MVP):提现处理队列 = 支付治理台第四分区
    // (Tab 身份在路径段 ⇒ 独立 UI 面;逐分区进矩阵,否则该屏无任何类级门禁路过)。
    '/console/payments/withdrawals',
    '/console/routing',
    '/console/routing/policies',
    // FERRUM_V1 D5/D11(ADR-FR-09):计划/订阅域物理退役 —— 路由记录整链注销
    // (`/console/plans` 只余书签 redirect)⇒ 本矩阵不得再留死行(死路径落 404 兜底页)。
    // 平台账户功能退役:`/console/platform-account` 只余书签 redirect ⇒ 不再入矩阵,
    // 财务流水面由支付治理「钱包流水」Tab 承接。
    // BISMUTH_V1 批次三:支付治理台三分区(通道 / 充值台账 / 回调尝试)逐分区进矩阵 ——
    // 三张表列面不同,只访裸路径 = 另两屏的窄屏几何与代码形状文本无人路过(V123)
    '/console/commerce/payments/providers',
    '/console/commerce/payments/orders',
    '/console/commerce/payments/attempts',
    // ACTINIUM_V1 D10(第八十八次业主令⑦):`/console/commerce` 由 redirect **升为
    // 真实组件记录**(商业治理宿主;旧形态让侧栏条目指向 redirect ⇒ 站在落点再点
    // = 零反馈)。凡组件记录即独立 UI 面 ⇒ 必须进矩阵,否则窄屏几何 / 重复文本 /
    // 代码形状 / a11y 四道类级门禁都看不见这一屏。
    // WO-153 令③/④:兑换码 = 独立一级条目(旧「商贸」宿主退役为书签 redirect,
    // 矩阵只计独立 UI 面)⇒ 清单随之改指,新页必须进矩阵(否则四道类级门禁看不见)。
    '/console/redeem-codes',
    '/console/users',
    // NIOBIUM D5:邀请关系台账(RUBIDIUM D1 落点 = 用户管理 invites Tab)
    '/console/users/invites',
    // SILICON_V1 D8:接入地址实体页已退役(收编进设置 API 分区)⇒ 本矩阵不再单列;
    // 其内容现随 `/console/settings/api`(本清单上一段)一起被扫。
    // 邮件中心四分区(VANADIUM D5:Tab 身份在路径段 ⇒ 每一屏都是独立路由)
    '/console/mail',
    '/console/mail/senders',
    '/console/mail/outbox',
    '/console/mail/scenes',
    '/console/mail/assets',
    '/console/usage',
    // NIOBIUM D5:管理端「按用户看用量」深链(VANADIUM D5 迁路径段)
    `/console/usage/user/${env.ids.alice}`,
    '/console/oauth',
    // CHROMA_V1 D5(业主要求⑤):治理面 = 列表 + 专属编辑页两屏(矩阵须同时覆盖)
    '/console/oauth/github/edit',
    // UNTRISEPTIUM_V1 令③:绑定名单独立页退役(按绑定筛选收敛到用户列表;
    // 路由与覆盖矩阵同步摘除,「路由表有、矩阵无」对账臂不受影响)
    // EINSTEINIUM_V1:路由面覆盖自证照出的漏项(新增页必须进矩阵或显式登记)。
    '/console/oauth/providers/new',
    // WO-163 令①:营销域落点(旧渠道面归位后新增;覆盖自证臂照出的漏项)
    '/console/marketing',
    // OPAL_V1 D11(第四十三次业主后令⑪):客户端 UA 白名单治理页 —— 新增页面必须进
    // 矩阵,否则 m01 窄屏几何 / d01 同屏重复文本 / j22 代码形状 / a01 a11y 四道类级
    // 门禁都看不见这一屏(对账臂 = 「路由表里有、矩阵与豁免都没有」当场红)。
    '/console/identification',
    // UNBIHEXIUM_V1 D5 复核:公告管理台(WO-119/120 落地页)与公共个人主页 —— 路由表
    // 在册而矩阵漏登(覆盖自证臂当场红)。新增页面必须进矩阵(同上纪律)。
    '/console/announcements',
    `/id/${env.users.admin}`,
    // YTTERBIUM_V1 D3(第六十八次业主令③):模型厂商识别规则页 —— 新增页面必须进
    // 矩阵(与上一条同纪律:不进则 m01 几何 / d01 重复文本 / j22 代码形状 / a01 a11y
    // 四道类级门禁都看不见这一屏)。
    // 系统设置七分区（WO-164 令⑨：site/auth/api/inference/billing/data/legal）
    '/console/settings',
    '/console/settings/site',
    '/console/settings/auth',
    '/console/settings/api',
    '/console/settings/inference',
    '/console/settings/billing',
    '/console/settings/data',
    '/console/settings/legal',
    // 裸壳
    // OPAL_V1 D12(第四十三次业主后令⑫):关于页 —— 公开门户壳,与门户首页同矩阵
    // (m01 几何 / d01 重复文本 / j22 代码形状 / a01 a11y 四道类级门禁都要看见这一屏)
    '/about',
    '/403',
  ]
}

/**
 * 在册未覆盖面(NIOBIUM D5/V123):派生对账允许的存在集,**每条必须写理由**。
 *
 * 与 `m01::CONTENT_SCROLL_DEBT` 同一形态 —— 「没做」要写成可被反驳的登记,
 * 不能靠清单没人提来蒙过。新增页面若既不进 `appRoutes()` 也不进本表,对账当场红。
 *
 * 前六条不是真未覆盖,而是**归另一个 project**:`m01` 以 admin 存储态跑,
 * 访问 `/login` 会被守卫弹回 `/usage` ⇒ 塞进矩阵只会量到被重定向后的那一页,
 * 反而把「登录页窄屏几何」伪装成已验。真判据住 anon project 的用例里(逐条注明)。
 */
export const REGISTERED_UNCOVERED: Array<{ pattern: string, reason: string }> = [
  { pattern: '/login', reason: 'anon project 的 j01-anon 与 b01 首帧用例覆盖(admin 态进不去该页)' },
  { pattern: '/register', reason: 'anon project 的 j02-register 覆盖(注册两步流真机)' },
  { pattern: '/invite/:invite', reason: 'anon project 的 j26-invites 覆盖(链接预填与坏码两腿)' },
  { pattern: '/verify-email', reason: 'anon project 的 j02-register 验证码步覆盖' },
  { pattern: '/forgot-password', reason: 'anon project 的 j03-forgot 覆盖' },
  { pattern: '/auth', reason: 'anon project 的 OAuth 回调用例覆盖(RFC 6749 §4.1.2 外部契约)' },
  { pattern: '/:pathMatch(.*)*', reason: 'j01-anon 的 404 断言覆盖' },
  { pattern: '/credentials/:id', reason: '凭据详情页需真实凭据 id;列表页 /credentials 已在矩阵,详情由 j37 覆盖' },
  { pattern: '/console/providers/:id', reason: '提供商三面详情需实例 id;卡片页 /console/providers 已在矩阵,三面由 j37 覆盖' },
  // URANIUM_V1 D12:PROTACTINIUM D3 拆出的三独立界面(需实例 id;j37 三面旅程覆盖)
  { pattern: '/console/providers/:id/config', reason: '提供商配置编辑面需实例 id;由 j37 三独立界面旅程覆盖' },
  { pattern: '/console/providers/:id/models', reason: '提供商上游模型面需实例 id;由 j37 三独立界面旅程覆盖' },
  { pattern: '/console/providers/:id/credentials', reason: '提供商凭证面需实例 id;由 j37 三独立界面旅程覆盖' },
  { pattern: '/console/providers/new', reason: '新建提供商为表单流,由 j37 的创建用例覆盖' },
  { pattern: 'console/mail/assets/:id', reason: '邮件素材编辑页需一个素材集 id,引导器未播种 ⇒ 待 e2e_boot 扩种子后并入矩阵(全站字段最密的一屏,窄屏几何确未量过)' },
]
