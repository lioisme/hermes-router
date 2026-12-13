import { expect, test, type Page } from '@playwright/test'
import { adminApi, adminToken, apiLogin, collectConsoleErrors, env, gotoApp, switchLang } from '../fixtures/helpers'
// IC-05 同律:语种清单/期望串表吃 `locales/langs`(零运行时依赖,node 侧可 import)
import { ALL_LANGS, type Lang } from '../../src/locales/langs'

/**
 * TECHNETIUM_V1(第三十七次业主后令)立面 + YTTRIUM_V1 D3 重构(第三十八次业主后令):
 * 「排行榜」端到端 = **全体登录用户可见**的三张榜(模型 / 模型厂商 / 客户端)
 * 独立页 `/rankings`,一次请求三维并出。
 *
 * 本 project 的存储态就是**普通用户**(`user.json`)⇒ 「非管理员可见」不是断言
 * 出来的角色豁免,而是「这一页在这个态下真渲染出了图」这一事实本身。
 *
 * YTTRIUM_V1 增量判据(业主令⑤⑥⑦):
 *  · 厂商维重锚 = `model_vendor`(模型作者,非渠道驱动);
 *  · 口径档 `metric` 切换真换参数重取(`rank_by` 随口径回显);
 *  · 「今天」档 = hour 粒度(24 小时柱,R-01 单柱病灶根除);
 *  · 三榜**单列纵排**(业主令⑥;并排网格退役);
 *  · 可见名次行退役 ⇒ 等值文本轨 = sr-only 表(V228′;testid 在 DOM 但不可见)。
 *
 * XENON_V1 增量判据(第四十次业主后令①②⑨):
 *  · **柱区上方零段名**(D1):`ranking-legend` 胶囊行退役 ⇒ 断言其**不在**;
 *    段身份唯一出口 = 悬停 tooltip(判据 = `[data-vis-tooltip]` 浮现且含段名);
 *  · **榜头区间总 Token**(D3):模型榜右上角 `ranking-total-tokens` 恒显;
 *  · **口径缺省 = tokens**(D2:模型榜纵轴以 Token 数值展示热门度)。
 *
 * 服务端侧的「关闸 ⇒ 403 / 开关即时生效」由后端集成用例
 * (`zirconium_analytics.rs`)负责 —— 本件刻意**不打**真实 settings,改以 route 桩
 * 喂同一枚稳定码,测的是呈现层对那一码的判断。
 */

const RANKINGS = '**/v1/analytics/rankings**'

/** 取本窗口内该页发出的排行榜请求(按序)。 */
function rankingsRequests(page: Page): URL[] {
  const seen: URL[] = []
  page.on('request', (r) => {
    if (r.method() === 'GET' && new URL(r.url()).pathname.endsWith('/api/v1/analytics/rankings')) {
      seen.push(new URL(r.url()))
    }
  })
  return seen
}

/** 数据筛选器 = Popover + Command:先开触发钮,再点选项。 */
async function pickFilter(page: Page, testid: string, value: string) {
  await page.locator(`[data-testid="${testid}"]`).click()
  const option = page.locator(`[data-testid="${testid}-option-${value}"]`)
  await expect(option).toBeVisible()
  // 选项列表随取数更新会整体重挂;actionability 重试会撞 detach ⇒ 直接派发 click。
  await option.dispatchEvent('click')
}

test.describe('TK 排行榜(普通用户态)', () => {
  test('真取数 + 三榜真渲染:一次请求、单列卡与图在场、SVG 真出图、sr 等值表在场', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const reqs = rankingsRequests(page)
    // ① 首帧取数成功且三维全出(种子 alice 近 30 天有调用 ⇒ 空态即缺陷)。
    //    读**页面自己发出的那一次**响应:`page.request` 不共享 localStorage 里的
    //    JWT,直连必 401 = 测的是夹具形状而不是产品行为。
    const firstRankings = page.waitForResponse(r => r.url().includes('/api/v1/analytics/rankings'))
    await gotoApp(page, '/rankings')
    const res = await firstRankings
    expect(res.status(), '排行榜端点须对普通用户开放(200 = 带本人 JWT 的那次)').toBe(200)
    const body = await res.json()
    expect(body.rank_by, '名次口径必须自述(ADR-TK3;XENON D2 缺省 = tokens)').toBe('tokens')
    expect(body.boards.map((b: { dim: string }) => b.dim), '业主点名三维并出(YTTRIUM:厂商维 = model_vendor)')
      .toEqual(['model', 'model_vendor', 'client'])

    // ② 三榜 testid 全在场 + SVG 真出图;sr-only 等值表三份在场(V228′)
    await expect(page.locator('[data-testid="ranking-boards"]')).toBeVisible()
    for (const dim of ['model', 'model_vendor', 'client']) {
      await expect(page.locator(`[data-ranking-dim="${dim}"]`)).toBeVisible()
    }
    await expect(page.locator('[data-testid="ranking-chart"] svg')).toHaveCount(3)
    await expect(page.locator('[data-testid="ranking-sr-table"]')).toHaveCount(3)
    // 等值文本轨在 DOM(sr-only 不可见 ⇒ 判 attached 而非 visible)
    expect(await page.locator('[data-testid^="ranking-rank-"]').count()).toBeGreaterThanOrEqual(3)

    // ②b XENON_V1 D1(业主第四十次后令①):柱区上方**零段名文本** ——
    // THALLIUM D2.1 的恒显胶囊行已作废,段身份唯一出口 = 悬停 tooltip。
    await expect(
      page.locator('[data-testid="ranking-legend"]'),
      '段身份胶囊行必须退役(业主令①:柱状图上方不显示名称)',
    ).toHaveCount(0)

    // ②c **PLUMBUM_V1 D11(第七十一次业主令⑨ / 审计 PB-38)**:区间总 Token 已从
    //    模型榜卡头右上角**移入「统计口径」卡**(与口径控件同址);数值仍服务端直出
    //    (V252 前端零求和),故判据改指新落点并断言旧位置零残留。
    const total = page.locator('[data-testid="ranking-controls-total-tokens"]')
    await expect(total, '统计口径卡必须展示总 Token 用量').toBeVisible()
    await expect(total).toContainText(/\d/)
    await expect(
      page.locator('[data-ranking-dim="model"] [data-testid="ranking-total-tokens"]'),
      '旧落点(模型榜卡头右上角)必须零残留',
    ).toHaveCount(0)

    // ②d 悬停契约(业主令①):悬停柱体给出**该桶的时段 + 各段身份**
    const vendorBoard = page.locator('[data-ranking-dim="model_vendor"]')
    const plot = vendorBoard.locator('[data-testid="ranking-chart"]')
    // 先滚入视口:unovis 十字线有「容器在视口内」闸(`_isContainerInViewport`),
    // 三榜纵排时第二榜底部落到 900px 视口之外 ⇒ 不滚动则悬停恒不触发(实测)。
    await plot.scrollIntoViewIfNeeded()
    const pbox = await plot.boundingBox()
    expect(pbox, '图表容器无几何 ⇒ 悬停无从谈起').toBeTruthy()
    // 两步移动:unovis 十字线吃 pointermove 事件流,单点跳变在部分路径下不触发
    await page.mouse.move(pbox!.x + pbox!.width * 0.45, pbox!.y + pbox!.height * 0.5)
    await page.mouse.move(pbox!.x + pbox!.width * 0.5, pbox!.y + pbox!.height * 0.45)
    // 判据落在**内容**:`<div data-vis-tooltip>` 是无样式包装盒(子件绝对定位 ⇒ 自身
    // 零几何),`toBeVisible` 会把它误判成「未浮现」;真正承载内容的是 unovis 挂进
    // `[data-vis-xy-container]` 的那枚 tooltip 元素(XENON D1 实测定位;三榜各一枚,
    // 故按榜取,全局 first() 会读到模型榜那枚)。
    const tip = vendorBoard.locator('[data-vis-xy-container] div[class*="tooltip"]').first()
    await expect(tip, '悬停柱体必须浮现该桶明细(tooltip 是段身份唯一出口)').toBeVisible()
    // ① 时段:tooltip 标题 = 该桶标签(时间)
    await expect(tip, 'tooltip 必须给出该桶的时段').toContainText(/\d+\/\d+/)
    // ② 段明细:tooltip 必须逐段列出(时段行 + 各段行)——
    // 段名走 i18n 投影(哨兵键 `other` → 「其他厂商」,与 API 原串不同形),故判据
    // 落在**结构**上而非某个字面量:行数 ≥3(标题 + 至少两段)且至少一行带数值。
    const lines2 = (await tip.innerText()).split('\n').map(x => x.trim()).filter(Boolean)
    // SILICON_V1 D3 修订下界 3 → 2:份额维的**零量桶**只给「该时段无调用」一行
    // (+ 时段标题),不再逐段列 0 值(V275:「无数据」≠「份额 0」,逐段 0 是噪声)。
    // 有数据桶仍是「时段 + 逐段」,结构由下面的**数值行**判据守住。
    expect(lines2.length, 'tooltip 必须给出「时段 + 明细」(业主令①)').toBeGreaterThanOrEqual(2)
    expect(lines2.some(x => /\d/.test(x)), 'tooltip 段行必须带数值(原值直出)').toBe(true)

    // ③ 单列纵排(业主令⑥):三卡同列宽 = 板块容器逐卡占满一行
    const widths = await page.locator('[data-testid="ranking-board"]').evaluateAll(
      els => els.map(el => el.getBoundingClientRect().width),
    )
    expect(widths.length).toBe(3)
    expect(Math.abs(widths[0]! - widths[1]!), '单列 = 每卡等宽(并排网格会分列)').toBeLessThan(2)

    // ④ 缺省档 = 近 30 天 + Token 口径(XENON D2:模型榜以 Token 数值展示热门度)
    const first = reqs[0]
    expect(first?.searchParams.get('granularity')).toBe('day')
    expect(first?.searchParams.get('metric')).toBe('tokens')
    expect(Number(first?.searchParams.get('from'))).toBeGreaterThan(0)

    // ⑤ 切时间档 = 重取且粒度随档对齐(近一年 = 月桶;近 24 小时 = hour 桶,R-01)
    // SILICON_V1 D4 改判:档位词面「今天」→「近 24 小时」,窗口由**本地日历日**改为
    // **滚动 24 小时**(`now-86400 .. now`)⇒ 请求 from 必须落在 `now-86400` 附近。
    await pickFilter(page, 'ranking-range', '365d')
    await expect.poll(() => reqs.some(r => r.searchParams.get('granularity') === 'month'), { message: '切近一年未换月桶' }).toBe(true)
    const before24h = Math.floor(Date.now() / 1000)
    await pickFilter(page, 'ranking-range', '24h')
    await expect.poll(() => reqs.some(r => r.searchParams.get('granularity') === 'hour'), { message: '切近 24 小时未换小时桶' }).toBe(true)
    const last = reqs[reqs.length - 1]!
    expect(last.searchParams.get('granularity'), '近 24 小时档 = hour 粒度').toBe('hour')
    const from = Number(last.searchParams.get('from'))
    expect(
      Math.abs(from - (before24h - 86_400)),
      `近 24 小时 = 滚动窗(实测 from=${from},期望≈now-86400=${before24h - 86_400})`,
    ).toBeLessThanOrEqual(120)

    // ⑥ 切口径档 = 重取且 rank_by 随口径回显(YTTRIUM D3;V223 扩面)
    await pickFilter(page, 'ranking-metric', 'calls')
    await expect.poll(() => reqs.some(r => r.searchParams.get('metric') === 'calls'), { message: '切调用量口径未换参数' }).toBe(true)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  /**
   * NICKEL_V1 D3(第四十八次业主后令③)· **切档/切口径后悬停仍可用**。
   *
   * 旧缺陷:十字线挂数据身份 key ⇒ 切换即重挂载,而 `@unovis/vue` 容器不接纳重挂载的
   * 新实例(无监听、元素不入树)⇒ 悬停**永久**无 tooltip(首个测试只在切换**之前**悬停,
   * 故长期逃逸)。本用例在**每次**切换之后都复判一次 —— 判据与「切哪个菜单」无关。
   */
  test('NICKEL D3:每次切档/切口径后悬停仍出 tooltip(与切换菜单无关)', async ({ page }) => {
    await gotoApp(page, '/rankings')
    const board = page.locator('[data-ranking-dim="model_vendor"]')
    const plot = board.locator('[data-testid="ranking-chart"]')
    await plot.scrollIntoViewIfNeeded()
    const tip = board.locator('[data-vis-xy-container] div[class*="tooltip"]').first()
    const hover = async (tag: string) => {
      const box = await plot.boundingBox()
      expect(box, `${tag}: 图表无几何`).toBeTruthy()
      await page.mouse.move(box!.x + box!.width * 0.45, box!.y + box!.height * 0.5)
      await page.mouse.move(box!.x + box!.width * 0.5, box!.y + box!.height * 0.45)
      await expect(tip, `${tag} 之后悬停必须出 tooltip(回连契约失守 = 用户不可读段值)`).toBeVisible()
    }
    await hover('初始')
    for (const range of ['365d', '24h', '7d', '30d']) {
      await pickFilter(page, 'ranking-range', range)
      await page.waitForTimeout(400) // 等重取 + 图表重绘
      await plot.scrollIntoViewIfNeeded()
      await hover(`切到 ${range}`)
    }
    for (const metric of ['calls', 'tokens']) {
      await pickFilter(page, 'ranking-metric', metric)
      await page.waitForTimeout(400)
      await plot.scrollIntoViewIfNeeded()
      await hover(`切到 ${metric} 口径`)
    }
  })

  test('总闸关(403 analytics_disabled)= 中性未开放态、零重试钮', async ({ page }) => {
    // 桩只喂「稳定码 → 呈现判断」这一小段:真关闸的行为由后端集成用例负责
    await page.route(RANKINGS, (route) => {
      void route.fulfill({
        status: 403,
        contentType: 'application/json',
        body: JSON.stringify({ error: { message: 'usage analytics is not open', type: 'invalid_request_error', code: 'analytics_disabled' } }),
      })
    })
    await gotoApp(page, '/rankings')
    await expect(page.locator('[data-testid="ranking-disabled"]')).toBeVisible()
    // 重试不可能改变运营决定 ⇒ 钮不得出现(出现 = 把管理决定伪装成故障)
    await expect(page.locator('[data-testid="ranking-retry"]')).toHaveCount(0)
    await expect(page.locator('[data-testid="ranking-disabled"]')).toContainText('未开放')
  })
})

// ─── OPAL_V1 D10(第四十三次业主后令⑩):榜名与份额语义 —— 五语文案逐语断言 ─────
// 页题「市场观测」;byModel/byModelVendor/byClient = 热门模型 / 模型厂商 / 客户端
// (TERMS §17;旧榜名词面由审计臂 OP-14 禁回潮)。
// **DUBNIUM_V1 D7(第一百零二次业主令⑨)改判**:「市场份额」四字删 ⇒ 榜名
// 五语同步(zh 模型厂商/客户端 · en Vendors/Clients · ja/ko/pt 同位词根)。
const BOARD_TEXT: Record<Lang, { pageTitle: string, byModel: string, byModelVendor: string, byClient: string }> = {
  zh: { pageTitle: '市场观测', byModel: '热门模型', byModelVendor: '模型厂商', byClient: '客户端' },
  en: { pageTitle: 'Market overview', byModel: 'Trending models', byModelVendor: 'Model vendors', byClient: 'Clients' },
  ja: { pageTitle: '市場観測', byModel: '人気モデル', byModelVendor: 'モデルベンダー', byClient: 'クライアント' },
  ko: { pageTitle: '시장 관측', byModel: '인기 모델', byModelVendor: '모델 벤더', byClient: '클라이언트' },
  pt: { pageTitle: 'Observação do mercado', byModel: 'Modelos em alta', byModelVendor: 'Provedores de modelos', byClient: 'Clientes' },
}

test.describe('OPAL D10 榜名与份额语义(五语)', () => {
  // IC-05 对账臂:期望串表必须**恰好**覆盖语种全集(加第六语而忘登记 = 静默少覆盖)
  test('期望串表与语种清单同源', () => {
    expect(Object.keys(BOARD_TEXT).sort()).toEqual([...ALL_LANGS].sort())
  })

  for (const lang of ALL_LANGS) {
    const exp = BOARD_TEXT[lang]!

    test(`${lang} · 页题「市场观测」+ 三榜正名`, async ({ page }) => {
      const errors = collectConsoleErrors(page)
      await gotoApp(page, '/rankings')
      await switchLang(page, lang)
      // 页题(可见面):`ranking.pageTitle` 渲染在页头 h1(角色查询,避开 `<title>`)
      await expect(
        page.getByRole('heading', { level: 1, name: exp.pageTitle }),
        '页题 = 市场观测(OPAL D10 正名)',
      ).toBeVisible()
      // 三榜名 = 各维 sr 等值表 caption(每维恰一份;sr-only = 判 attached/DOM 文本)
      await expect(
        page.locator('[data-ranking-dim="model"] [data-testid="ranking-sr-table"]'),
        '模型维榜名 = 热门模型',
      ).toContainText(exp.byModel)
      await expect(
        page.locator('[data-ranking-dim="model_vendor"] [data-testid="ranking-sr-table"]'),
        '模型厂商维榜名 = 模型厂商(DUBNIUM D7 删「市场份额」四字)',
      ).toContainText(exp.byModelVendor)
      await expect(
        page.locator('[data-ranking-dim="client"] [data-testid="ranking-sr-table"]'),
        '客户端维榜名 = 客户端(DUBNIUM D7 删「市场份额」四字)',
      ).toContainText(exp.byClient)
      expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
    })
  }
})

// ─── OPAL_V1 D7(第四十三次业主后令⑦):公网开放四象限(BERKELIUM D5:匿名 429 已退役)──
// rankings_public / ecosystem_public 出厂关 ⇒ 与 JWT-only 现状逐字节兼容;开启后
// 匿名按「两级 AND」(∧ usage_analytics_public)放行且走**门户壳**(无侧栏),
// (BERKELIUM D5 令④:匿名 per-IP 节流已随限流面清零退役。)行为语义已由后端集成用例
// `opal_d7_rankings_public_two_gate_and_anon_throttle` 逐段钉死;这里用真实
// 网关回环断言 SPA 侧事实:守卫转向 /login、匿名门户壳渲染、登录态完整壳、
// wire 401/200/429 稳定码、settings 翻转即时生效。单测试串行链 + 结尾复位,
// 不污染 runId 的同窗口并发。

/** 匿名导航:清浏览器存储(token 住 localStorage)后再访问。 */
async function anonGoto(page: Page, path: string) {
  // 先落一个同源首访页才能写 localStorage(Playwright 的 user.json 已播种 alice)。
  await page.goto('/', { waitUntil: 'domcontentloaded' })
  await page.evaluate(() => localStorage.clear())
  await page.goto(path, { waitUntil: 'domcontentloaded' })
}

/** 把一组 access/refresh 注入 localStorage(模拟 user.json 状态的受控登录)。 */
async function seedAuth(page: Page, access: string, refresh: string) {
  await page.goto('/', { waitUntil: 'domcontentloaded' })
  await page.evaluate(([a, r]) => {
    localStorage.setItem('hermes-router:access', a)
    localStorage.setItem('hermes-router:refresh', r)
  }, [access, refresh] as const)
}

test.describe.serial('OPAL D7 公网开放四象限(真实网关回环)', () => {
  test('关/开 × 匿名/登录 四态,结尾复位出厂(BERKELIUM D5:匿名节流已退役)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const P = (from: number, to: number) => `/api/v1/analytics/rankings?from=${from}&to=${to}`

    // ① 建立可复现负控基态(显式关闸;EINSTEINIUM_V1 D4 起出厂 = 开)。
    const r0 = await api.patch('/api/v1/admin/settings', {
      rankings_public: false,
      ecosystem_public: false,
      usage_analytics_public: true,
    })
    expect(r0.status(), `settings 负控基态: ${r0.status()}`).toBe(200)

    // ② 关 × 匿名:wire 401 invalid_api_key(稳定码)+ SPA 守卫 → /login
    const now = Math.floor(Date.now() / 1000)
    const anon401 = await page.request.get(P(now - 86_400, now + 86_400))
    expect(anon401.status(), '关闸匿名 wire 必须 401').toBe(401)
    expect((await anon401.json()).error.code, '关闸匿名稳定码 = invalid_api_key(逐字节兼容 JWT-only)').toBe('invalid_api_key')
    await anonGoto(page, '/rankings')
    await expect(page, '关闸匿名 SPA 必须被守卫重定向到 /login').toHaveURL(/\/login/)

    // ③ 开 × 匿名:wire 200 + 门户壳(无侧栏)渲染三榜。
    const r1 = await api.patch('/api/v1/admin/settings', {
      rankings_public: true,
      ecosystem_public: true,
      usage_analytics_public: true,
    })
    expect(r1.status(), `开闸: ${r1.status()}`).toBe(200)
    const anon200 = await page.request.get(P(now - 86_400, now + 86_400))
    expect(anon200.status(), '开闸匿名 wire 必须 200').toBe(200)
    await anonGoto(page, '/rankings')
    await expect(page, '开闸匿名 SPA 须放行到 /rankings').toHaveURL(/\/rankings/)
    await expect(page.locator('[data-testid="ranking-boards"]')).toBeVisible()
    await expect(
      page.locator('[data-slot="sidebar"]'),
      '匿名须用门户壳:侧栏不得在场',
    ).toHaveCount(0)

    // ⑤ 开 × 登录:完整控制台壳(侧栏在场)。
    const userCred = await apiLogin(page, env.users.user, env.users.password)
    await seedAuth(page, userCred.access_token, userCred.refresh_token)
    await page.goto('/rankings', { waitUntil: 'domcontentloaded' })
    await expect(page).toHaveURL(/\/rankings/)
    await expect(page.locator('[data-testid="ranking-boards"]')).toBeVisible()
    // FRANCIUM D5:市场观测属公共壳(AuthShell),登录态也不得回控制台侧栏。
    await expect(
      page.locator('[data-slot="sidebar"]'),
      '公共数据服务不得寄居控制台壳',
    ).toHaveCount(0)

    // ⑥ 关 × 登录:名人面总闸 usage_analytics_public 关 → 403 analytics_disabled
    //    → 中性空态(与页面桩测同码,真实 settings 回环再验一遍)。
    await api.patch('/api/v1/admin/settings', {
      usage_analytics_public: false,
      rankings_public: true,
    })
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(page.locator('[data-testid="ranking-disabled"]')).toBeVisible()
    await expect(page.locator('[data-testid="ranking-disabled"]')).toContainText('未开放')

    // ⑦ 结尾复位公开面(新出厂 = 开;负载测试不污染后续用例)。
    const r7 = await api.patch('/api/v1/admin/settings', {
      rankings_public: true,
      ecosystem_public: true,
      usage_analytics_public: true,
    })
    expect(r7.status(), `结尾复位: ${r7.status()}`).toBe(200)

    // ⑥ 关态 403 是**页面自发请求**该断言的预期 403(浏览器把 ≥400 网络失败记进
    // console),属产品语义的呈现腿而非缺陷;其余任何 console 错误必须为零。
    const unexpected = errors.filter((e) => !e.includes('status of 403'))
    expect(unexpected, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
