import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, gotoApp, loginAs, publicConfig, switchLang } from '../fixtures/helpers'
// IC-05 同律:语种清单/期望串表吃 `locales/langs`(零运行时依赖,node 侧可 import)
import { ALL_LANGS, type Lang } from '../../src/locales/langs'

/**
 * OPAL_V1 D4(第四十三次业主后令④):公开门户首页(判据 e2e j31,AC-04)。
 *
 * 四态:
 *  ① 开(出厂 `landing_enabled=true`,063 播种)→ 匿名访问 `/` 直渲门户:
 *     品牌段(真实 brand_name)+ 功能卡 + 推理入口面自证 + 登录 CTA 全部在场;
 *  ② 关 → 匿名访问 `/` 被守卫分流重定向 `/login`(本件**不打真实 settings** ——
 *     j28 同律:服务端「开关即时生效」由后端集成用例负责,这里经 `/public/config`
 *     桩喂 `landing_enabled:false`,测的是「呈现层对那一码的判断」= 真实守卫链);
 *  ③ 开 + 已登录 → 恒门户 + 「进入控制台」CTA → 点击达 `/usage`;
 *  ④ 五语键对等(页题/标语/登录 CTA/关于逐语断言 + IC-05 清单对账)。
 */

const LANDING_TEXT: Record<Lang, { pageTitle: string, heroTagline: string, ctaLogin: string, ctaRegister: string, ctaConsole: string, aboutLink: string }> = {
  zh: { pageTitle: '首页', heroTagline: '自托管的多模型 API 网关', ctaLogin: '登录', ctaRegister: '注册', ctaConsole: '进入控制台', aboutLink: '关于' },
  en: { pageTitle: 'Home', heroTagline: 'Self-hosted multi-model API gateway', ctaLogin: 'Sign in', ctaRegister: 'Create account', ctaConsole: 'Go to console', aboutLink: 'About' },
  // FULLVALIDATION_V1 D6 改指:ja 的 about 链接词 OPAL_V1 期为「このプロジェクトについて」,
  // 后由 NICKEL(2bde33c,`about.pageTitle` → 概要)与 LUTETIUM_V2(826ac9c,nav 键
  // `aboutLink` → `about: '概要'`)两批**刻意改词**;本判据当时未同批改指 ⇒ 陈旧字面量。
  // 产品侧自洽(nav 与 about 页标题皆为「概要」),故按现词改指(判据强度不变)。
  ja: { pageTitle: 'ホーム', heroTagline: 'セルフホストのマルチモデル API ゲートウェイ', ctaLogin: 'ログイン', ctaRegister: 'アカウント作成', ctaConsole: 'コンソールへ', aboutLink: '概要' },
  ko: { pageTitle: '홈', heroTagline: '셀프 호스팅 멀티 모델 API 게이트웨이', ctaLogin: '로그인', ctaRegister: '회원가입', ctaConsole: '콘솔로 이동', aboutLink: '정보' },
  pt: { pageTitle: 'Início', heroTagline: 'Gateway de API mult-modelo auto-hospedado', ctaLogin: 'Iniciar sessão', ctaRegister: 'Criar conta', ctaConsole: 'Abrir consola', aboutLink: 'Sobre' },
}

/**
 * **UNTRIPENTIUM_V1(133次令②)**:Appbar 入口 = 桌面**平铺条目**(单层
 * NavigationMenuList,恒在 DOM、恒可见)—— 旧「开菜单后内容层断言」腿
 * (FERRUM D2 单触发器形态)随形态退役;条目断言直接落在栏上(强度不变)。
 */

test.describe('OPAL_V1 D4 公开门户首页', () => {
  test('态① · 开 + 匿名:`/` 直渲门户,品牌段/功能卡/推理入口面自证/登录 CTA 全在场', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const brand = (await publicConfig(page)).brand_name as string
    expect(brand, '出厂品牌名必须有值(`/public/config.brand_name` 单源)').toBeTruthy()

    await gotoApp(page, '/')
    await expect(page).toHaveURL(env.base + '/')

    // 品牌段:hero h1 = 真实 brand_name(零字面量兜底 = 值只会来自服务端)
    await expect(page.getByRole('heading', { level: 1 }), 'hero 标题必须 = 服务端品牌名').toHaveText(brand)
    await expect(page.getByText(LANDING_TEXT.zh.heroTagline, { exact: false })).toBeVisible()
    // 文档标题 = `landing.pageTitle · <brand>`(五语矩阵另列逐语断言)
    await expect(page).toHaveTitle(new RegExp(`首页.*${brand}`))

    // 功能亮点卡四枚(用户价值语言,零机制旁白由文案键保证)
    // URANIUM D12:锚点改吃稳定 testid(a11y 文案随语种/校对演化,不作选择器)
    const features = page.getByTestId('landing-features')
    await expect(features).toBeVisible()
    await expect(features.locator('[data-slot="card"]')).toHaveCount(4)

    // 推理入口面自证(`/public/config.ingress[]` 直出;协议+路径行在场)
    // STRONTIUM D11(业主令⑪):接入地址 = CopyableValue 代码块组件(值轨 =
    // `span.font-mono`,TI-04a 左内距在册);本断言随载体更新(mono 值轨含路径 /)。
    const ingress = page.getByTestId('landing-ingress')
    await expect(ingress, '网关入口腿必须自证(数据源非空)').toBeVisible()
    await expect(ingress.locator('span.font-mono').first()).toContainText('/')

    // CTA(未登录):登录主钮 + 注册 outline 钮(站内注册出厂开)
    // FERRUM_V1 D12(判据改指):NEPTUNIUM D7 起 Appbar 亦挂匿名「登录」位 ⇒ 全页同名链接
    // 两枚(strict mode 违规)。判据面收窄到**门户正文**(hero CTA 的所在),断言强度不变。
    await expect(page.getByRole('main').getByRole('link', { name: LANDING_TEXT.zh.ctaLogin })).toBeVisible()
    await expect(page.getByRole('main').getByRole('link', { name: LANDING_TEXT.zh.ctaRegister })).toBeVisible()
    // 「进入控制台」是已登录态专用 CTA,匿名态不得混出
    await expect(page.getByRole('link', { name: LANDING_TEXT.zh.ctaConsole })).toHaveCount(0)

    // 「关于」入口(路由直达 `/about`):UNTRISEPTIUM 令⑦起桌面 = 平铺条目(收纳窗仅移动端)
    const about = page.getByTestId('appbar-flat-nav').getByTestId('appbar-about')
    await expect(about, '桌面平铺条目必须渲染该语种可见名').toBeVisible()
    await expect(about).toHaveText(LANDING_TEXT.zh.aboutLink)
    await expect(about).toHaveAttribute('href', '/about')

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('态② · 关 + 匿名:`/` 经真实守卫链重定向 `/login`,门户不闪现', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    // 桩 = 真实配置快照改一枚键(其余字段逐字保真 ⇒ 只测「对那一码的判断」)
    const real = (await publicConfig(page)) as Record<string, unknown>
    await page.route('**/public/config**', (route) => {
      void route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({ ...real, landing_enabled: false }),
      })
    })
    // 先在 `/login` 挂载并等配置真落地(桩即时;waitForResponse 保证 store 已合并)
    const cfg = page.waitForResponse(r => r.url().includes('/api/v1/public/config'))
    await gotoApp(page, '/login')
    await cfg
    await expect(page.locator('[data-testid="login-submit"]')).toBeVisible()

    // 走真实 SPA 导航进 `/`(popstate = vue-router 官方寻址通道之一):
    // 守卫此刻必须读到 `landing_enabled=false` ⇒ redirect /login
    await page.evaluate(() => {
      history.pushState({}, '', '/')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })
    await expect(page).toHaveURL(/\/login$/, { timeout: 8_000 })
    // 门户零闪现:当前路由渲染的就是登录面
    await expect(page.locator('[data-testid="login-submit"]')).toBeVisible()
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('态③ · 开 + 已登录:恒门户 + 「进入控制台」→ `/usage`(登录/注册 CTA 退役)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.user, env.users.password, '/')
    await expect(page).toHaveURL(env.base + '/')
    // 已登录仍见门户(hero 在场),CTA 换成「进入控制台」
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
    const cta = page.getByRole('link', { name: LANDING_TEXT.zh.ctaConsole })
    await expect(cta).toBeVisible()
    await expect(page.getByRole('link', { name: LANDING_TEXT.zh.ctaLogin })).toHaveCount(0)
    await expect(page.getByRole('link', { name: LANDING_TEXT.zh.ctaRegister })).toHaveCount(0)
    await cta.click()
    await expect(page).toHaveURL(/\/usage$/, { timeout: 8_000 })
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('态④ · 五语键对等:页题/标语/CTA/关于逐语在场', async ({ page }) => {
    // 五语 × (重载 + 懒词典 + 首帧标题 + 整腿重试);并行满载下单语可耗 ~10s,45s 必误杀。
    test.setTimeout(120_000)
    // IC-05 对账臂:期望串表必须**恰好**覆盖语种全集(加第六语而忘登记 = 静默少覆盖)
    expect(Object.keys(LANDING_TEXT).sort()).toEqual([...ALL_LANGS].sort())

    for (const lang of ALL_LANGS) {
      const exp = LANDING_TEXT[lang]!
      const errors = collectConsoleErrors(page)
      await gotoApp(page, '/')
      await switchLang(page, lang)
      // 重载后 SPA 挂载才写 title;全矩阵并行时首帧可超默认 5s,且懒语种词典
      // 落地晚于首帧标题写入时,标题会滞留回退语(实测并行满载 15s 仍不纠正)
      // ⇒ 一次**整腿重试**兜底(第二次 reload 词典 chunk 已缓存,必中)。
      // 判据不变 = 标题语态对等。
      await expect(page)
        .toHaveTitle(new RegExp(exp.pageTitle), { timeout: 15_000 })
        .catch(async () => {
          await switchLang(page, lang)
          await expect(page).toHaveTitle(new RegExp(exp.pageTitle), { timeout: 15_000 })
        })
      await expect(page.getByRole('heading', { level: 1 }), '品牌段五种语态下都必须在场').toBeVisible()
      await expect(page.getByText(exp.heroTagline, { exact: false })).toBeVisible()
      await expect(page.getByRole('main').getByRole('link', { name: exp.ctaLogin })).toBeVisible()
      // 「关于」逐语在场(UNTRISEPTIUM 令⑦:桌面平铺条目;可见名 = 该语种键值)
      const about = page.getByTestId('appbar-flat-nav').getByTestId('appbar-about')
      await expect(about).toBeVisible()
      await expect(about).toHaveText(exp.aboutLink)
      expect(errors, `控制台错误(${lang}): ${errors.join(' | ')}`).toHaveLength(0)
    }
  })
})