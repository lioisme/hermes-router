import { expect, test, type Page } from '@playwright/test'
import { POOL_KEYS } from '../../src/lib/poolKeys.gen'
import { existsSync, readdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { dirname, join } from 'node:path'
import { adminApi, adminToken, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * HORIZON D13 立面 → YTTRIUM_V1 D4.3/V238(第三十八次业主后令④):品牌图标 =
 * 内联 SVG(`<use>` 引用构建期 sprite 单文件);站点图标 = 唯一合法位图面(D6)。
 * XENON_V1 D6/V253(第四十次业主后令⑤)改判:**全档位底衬恒透明** —— 见下。
 *
 * 取证纪律(§0.9,ICO-02 教训):本 spec 运行在引导器拉起的真实网关上,页面来自
 * rust-embed 嵌入的**生产构建 dist** —— dev server 核验无效。
 *
 * 断言面(每处页面**全量图标**,不抽样):
 * 1. 各处落点的品牌图标 = `svg[data-brand-icon] > use[href="#{key}"]`(V238 内联
 *    sprite 范式;旧 `<img>` + `naturalWidth` 判据随范式退役);
 * 2. href 必须是 **sprite 锚**(`#key`),禁 `<img>`/data URI/远程 URL 回潮(V-5);
 * 3. 形状实测:图墨像素占比 coverage > 0.03(0 = 未渲染/破图);**单色实心方块**
 *    拒绝 = ICO-01 失败形态的正身判定(FOUNDRY_V1 D6/K-6 语义修正:旧判据
 *    `coverage > 0.97` 误伤「满铺底色的 App 图标」—— 部分品牌图标（如 cline/nvidia）
 *    实测 coverage=1.000 但含 logo 细节;真失败形态 = **高覆盖 ∧ 单色平铺**);
 * 4. 可辨实测:图墨**主体像素**(alpha ≥ 200;用均值会被抗锯齿边缘拉向底衬而虚报)
 *    相对亮度中位数与**实际合成底衬**(挂载点 → body 背景链逐层 source-over;
 *    oklch + alpha 交给浏览器求值 —— 手写通道算式会把 `oklab(...)` 串误当
 *    0..255 RGB 读)的 WCAG 比值 ≥ 3:1;亮暗双档各一组,暗档**必须核验 `.dark`
 *    类真的挂上**(`@custom-variant dark (&:is(.dark *))` 走类名而非媒体查询 ——
 *    只 emulateMedia 会测到亮档数字却自称暗档 = §0.9 禁止的伪证据)。
 *
 * 底衬判据(XENON_V1 D6/V253 改判,取代 MOLYBDENUM D23「mono 档 = 白底衬 chip」):
 *  · **全档位零底衬** —— 业主第四十次后令⑤「徽标/图标不要二次加工,不要有背景
 *    卡片/圆形底衬」。旧形态给 mono 档加 `bg-white` chip 是 `<img>` 时代遗产
 *    (彼时 mono 资产经 `<img>` 恒渲染黑墨、不随主题,故需浅底衬保对比);V238 转
 *    内联 `<use>` 后 mono 资产 `fill="currentColor"` **随主题文字色**,对比由主题
 *    系统承担,底衬只剩视觉噪音(暗档 = 白卡,即业主所见形态)。
 *  · 可辨性因此**不再由底衬保证**:mono 档的墨色 = 主题文字色,与页面底色的对比
 *    由主题色板承担;品牌色档由素材自身配色承担。本 spec 只判「画得出来 + 形状
 *    不是实心块 + 底衬确实为零 + 档位事实在位」,**禁**用「加底衬」凑绿。
 *  · **兜底**(D22):未命中 ⇒ 站点图标 `img[data-brand-fallback]`(禁中性字形、
 *    禁他牌顶替);芯片内图形节点恒恰一枚。
 *
 * 另核构建产物:`webui/dist/brand-sprite.svg` 在位(构建期注入 index.html 的
 * 单一 sprite 源),且 `dist/assets/` **不得残留品牌 svg**(V238:逐枚资产 URL 表
 * 退役 ⇒ 品牌图标不再以独立文件形态出现;`assetsInlineLimit` 对 `assets/lobe/**`
 * 恒 false 只是防止被误内联为 data URI)。
 */

const here = dirname(fileURLToPath(import.meta.url))

/** 断言页面内全部品牌图标(YTTRIUM V238:`<use>` 内联 sprite 范式)。
 *  sprite 经外链 SVG 加载,`<use>` 渲染事实 = getBBox 有几何(0 几何 = 未渲染)。
 *  mono 档底衬与出口唯一性仍逐项判;像素级对比度判据(旧 <img> 位图采样)随
 *  图片形态退役 —— sprite 是矢量内联,「画得出来」由 getBBox 直接判定。 */
/** **YTTERBIUM_V1 D1(业主令①,2026-10-14)改判**:color 档键集(Node 侧派生,
 *  判「彩色优先回潮」—— 旧 THULIUM_V1 令⑥ 判「图鉴零彩色引用」) */
const COLOR_STEMS = Object.entries(POOL_KEYS).filter(([, v]) => v === 'color').map(([k]) => k)

async function assertBrandIcons(page: Page, where: string, minCount = 1, theme: 'light' | 'dark' = 'light') {
  // 档位核验:声明哪档就必须是哪档(否则下面的数字全是伪证据)
  const isDark = await page.evaluate(() => document.documentElement.classList.contains('dark'))
  expect(isDark, `${where}: 声明 ${theme} 档,实测 .dark=${isDark}`).toBe(theme === 'dark')

  const icons = page.locator('svg[data-brand-icon]')
  await expect(icons.first(), `${where}: 页面应渲染品牌图标(sprite <use>)`).toBeVisible({ timeout: 10_000 })
  // sprite 资产真加载完成(<use> 才会展开):轮询首枚 getBBox
  await expect
    .poll(
      async () =>
        icons.first().evaluate((n) => {
          const b = (n as SVGElement).querySelector('use')?.getBoundingClientRect()
          return Boolean(b && b.width > 0 && b.height > 0)
        }),
      { message: `${where}: sprite 未加载(use 无几何)` },
    )
    .toBe(true)
  const count = await icons.count()
  expect(count, `${where}: 品牌图标数量`).toBeGreaterThanOrEqual(minCount)
  const uses = await icons.evaluateAll((els) =>
    els.map((el) => ({
      href: el.querySelector('use')?.getAttribute('href') ?? '(none)',
      mono: el.getAttribute('data-brand-mono') === 'true',
      chipBg: el.parentElement ? getComputedStyle(el.parentElement).backgroundColor : '',
      w: el.getBoundingClientRect().width,
      cw: el.parentElement ? el.parentElement.getBoundingClientRect().width : 0,
    })),
  )
  for (const { href, mono, chipBg, w, cw } of uses) {
    // V238:出口 = sprite 锚(禁 img / data URI 回潮)
    expect(href, `${where}: use href ${href} 非 sprite 锚`).toMatch(/^#[a-z0-9-]+$/)
    // V253(XENON_V1 D6;反转 MOLYBDENUM D23「mono 档 = 白底衬 chip」):
    // **全档位底衬恒透明** —— 禁背景卡片、禁圆形底衬(业主第四十次后令⑤
    // 「徽标/图标不要二次加工」)。旧判据「单色档必须非透明底」是 `<img>` 时代的
    // 遗产:彼时 mono 资产恒渲染黑墨、不随主题,故需浅底衬保对比;V238 转内联
    // `<use>` 后 mono 资产 `fill="currentColor"` 随主题文字色,对比由主题承担。
    // `data-brand-mono` 仍逐枚核验(档位事实保留,供诊断与上色判定)。
    expect(typeof mono, `${where}: ${href} 缺 data-brand-mono 档位事实`).toBe('boolean')
    const tintless = chipBg === 'rgba(0, 0, 0, 0)' || chipBg === 'transparent'
    expect(tintless, `${where}: ${href} 被加了底衬 = 二次加工回潮(V253 底衬恒透明)`).toBe(true)
    // V92 全出血(icon 与 chip 同宽)
    expect(cw > 0 ? w / cw : 0, `${where}: ${href} 墨占比 < 0.95`).toBeGreaterThanOrEqual(0.95)
  }
}

/** 切暗档:emulateMedia 只改 prefers-color-scheme,必须等 ui store 挂上 .dark。 */
async function toDarkMode(page: Page) {
  await page.emulateMedia({ colorScheme: 'dark' })
  await expect
    .poll(() => page.evaluate(() => document.documentElement.classList.contains('dark')), {
      message: '暗档未生效:ui.theme 缺省 system 时应随 prefers-color-scheme 挂 .dark',
    })
    .toBe(true)
}

test.describe('v03 品牌图标渲染(生产构建)', () => {
  test('dist 产出品牌 sprite 与站点图标(YTTRIUM D4.3/V238:sprite 单文件,D6 favicon 全套)', () => {
    const dist = join(here, '..', '..', 'dist')
    const sprite = join(dist, 'brand-sprite.svg')
    expect(existsSync(sprite), 'dist/brand-sprite.svg 缺失:先重产 sprite 并 npm run build').toBeTruthy()
    // V238:逐枚资产 URL 表退役 ⇒ assets 里不再有品牌 svg 文件(站点图标除外)
    const distAssets = join(dist, 'assets')
    const files = existsSync(distAssets) ? readdirSync(distAssets) : []
    const svgs = files.filter(f => /\.svg$/.test(f))
    expect(svgs, `dist/assets 残留品牌 svg: ${svgs.join(', ')}`).toEqual([])
    // D6:站点图标全套(sprite 范式下 dist 根 = 唯一合法位图面)
    for (const f of ['favicon.ico', 'icon-192.png', 'icon-512-maskable.png', 'icon-touch.png', 'icon.svg']) {
      expect(existsSync(join(dist, f)), `dist/${f} 缺失`).toBeTruthy()
    }
  })

  test('登录页 OAuth 图标(github 启用后)', async ({ page }) => {
    // 启用 github(填齐凭据使 is_enabled 前置校验通过),登录页按钮组随 /public/config 浮现
    const token = await adminToken(page)
    const put = await adminApi(page, token).patch('/api/v1/admin/oauth-providers/github', {
      client_id: 'e2e-icon-check',
      client_secret: 'e2e-icon-check-secret',
    })
    expect(put.status(), `启用 github: ${put.status()} ${await put.text()}`).toBe(200)

    await gotoApp(page, '/login')
    await assertBrandIcons(page, '登录页', 1, 'light')
    await toDarkMode(page)
    await assertBrandIcons(page, '登录页', 1, 'dark')
  })

  // CLARITY_V1 D6(要求④):用户绑定面已从 `/connections` 专属页并入本人资料页
  // 的「第三方登录」段 ⇒ 图标断言随之改指 `/user/:id`(同一段渲染,零能力损失)
  test('/user/:id 第三方登录段图标', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', `/user/${env.ids.alice}`)
    await assertBrandIcons(page, '/user/:id', 1)
  })

  test('/console/oauth 管理页图标(声明面全量)', async ({ page }) => {
    await loginAs(page, 'valadm', 'Admin#12345', '/console/oauth')
    // ZIRCONIUM D5 / D22:声明面 = inventory 全量,**Lobe 无资产的平台**(在册缺口,
    // 见 assets/lobe/NOTICE.md 的 `ASSET_GAPS:` 标记)按契约走**站点图标兜底**
    // (禁伪造品牌)⇒ 品牌 `<img>` 枚数 = 有资产的声明平台数,下限 1(当前 = github)。
    await assertBrandIcons(page, '/console/oauth', 1)
    // V238 兜底政策:OAuth 平台维未命中 = 不渲染(站点图标兜底只归模型厂商维)。
    // 在册缺口平台的真值断言 = 该行芯片内零图形节点(不渲染 = 缺口可见,禁他牌顶替)。
    const fb = page.locator('img[data-brand-fallback]')
    expect(await fb.count(), 'V238:渠道/OAuth 维不得出现站点图标兜底').toBe(0)
  })

  // FERRUM_V1 D3/D4(ADR-FR-03/11;令⑦):「上游模型」独立面(`/console/models/upstream`)
  // 与提供商创建画廊(`/console/providers/gallery`)两页随域退役 ⇒ 两条页面级图标用例
  // 同步退役(管理端上游只读视图住「平台模型详情 → 上游」,其图标面由该页用例覆盖;
  // 驱动画廊无在役落点 —— 单驱动一元化后不再有「厂商清单」界面)。

  // ── OPAL_V1 D3 五面扩展(第四十三次业主后令;AC-03 判据「v03 扩展绿」)──
  // 五个新增/改判门户面进 v03 生产构建取证,与 j28/j31 的深覆盖互补:
  // 门户首页 = 品牌段(站点图标 + brand_name 零字面量)且**零**品牌图标;计划门户 =
  // ModelIcon→BrandIcon 挂靠链(assertBrandIcons 全判据);生态流动墙 = 原生
  // `<use :href="#key">` sprite 锚(装饰面无 data-brand-icon 锚 ⇒ 走结构断言);
  // 关于页 = 致谢台账单源(credits.ts 真渲染);市场观测 = 三榜结构在场
  // (图表/悬停/数据深判据属 j28,此面只判「生产构建下渲染行为正确」)。
  test('/ 门户首页(匿名 · 品牌段 = 站点图标 + brand_name,零品牌图标)', async ({ page }) => {
    // V22:品牌名零字面量兜底(名 = /public/config 下发)⇒ 判「非空文本」而非写死字面量
    await gotoApp(page, '/')
    // 匿名门户壳 = Appbar 站点图标(小,size-6)+ 门户 Hero 站点图标(大,size-14)
    // 两枚同源(/icon.svg)且同锚(OPAL D4)⇒ 计数断言,不写死单元素
    const logos = page.locator('img[data-app-logo]')
    await expect(logos.first(), '/: 站点图标(img[data-app-logo])未渲染').toBeVisible({ timeout: 10_000 })
    const nLogos = await logos.count()
    expect(nLogos, '/: 站点图标枚数(门户壳 Appbar + Hero 两枚,期望 ≥2)').toBeGreaterThanOrEqual(2)
    const brandText = (await page.locator('section:has(img[data-app-logo]) h1').first().innerText()).trim()
    expect(brandText.length, '/: 品牌段文本为空(public/config 品牌名未送达)').toBeGreaterThan(0)
    // 门户壳零品牌图标 = 事实断言(V-5 出口唯一性:首页不渲染模型/厂商维图标)
    await expect(
      page.locator('svg[data-brand-icon]'),
      '/: 门户首页不应出现品牌图标(sprite <use>)',
    ).toHaveCount(0)
  })

  // FERRUM_V1 D11:旧「计划」门户随订阅域物理退役 ⇒ ModelIcon 挂靠链改锚**模型目录页**
  // (`/models` = 在役「含模型徽标」列表;旧页的 ≥10 徽标面在此由目录行承接)。
  test('/models 模型目录模型图标(alice · ModelIcon 挂靠链)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/models')
    // V248 挂靠链:含模型徽标必渲染图标 —— 命中资产 = sprite <use>(data-brand-icon);
    // 未命中 = **站点图标兜底** `img[data-brand-fallback]`(V238 仅模型厂商维合法,
    // 种子模型名 vm-* 归属 other ⇒ 本面实测全兜底形态)⇒ 二者必居其一
    const rows = page.locator('[data-testid="models-row"]')
    await expect(rows.first(), '/models: 目录行未渲染(ModelIcon 挂靠链无载体)').toBeVisible({ timeout: 10_000 })
    const n = await rows.count()
    expect(n, `/models: 目录行数 = ${n}(种子可服务模型 ≥8)`).toBeGreaterThanOrEqual(8)
    const iconCells = page.locator('svg[data-brand-icon], img[data-brand-fallback]')
    const icons = await iconCells.count()
    expect(icons, `/models: 模型图标枚数 = ${icons} < 行数 ${n}(ModelIcon 挂靠链断)`).toBeGreaterThanOrEqual(n)
  })

  test('/ecosystem 图鉴页全量池素材(亮暗双档 · 原生 use sprite 锚)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/ecosystem')
    // 图鉴页 = lobe 全池 355 个 AI 项目目录(vendor-catalog 卡行),行图标 = 原生
    // `<use :href="#key">`(装饰/素材面无 data-brand-icon 锚 ⇒ 结构断言:
    // 出口仍是 sprite 锚 ∧ 有几何 ∧ 全量在位;图墨比例/底衬判据不适用)
    const tiles = page.locator('svg[data-vendor-icon] use')
    await expect(tiles.first(), '/ecosystem: 图鉴卡行图标未渲染').toBeVisible({ timeout: 10_000 })
    const n = await tiles.count()
    expect(n, `/ecosystem: 图鉴卡行图标数 = ${n}(全量池 355 项,期望 ≥ 48)`).toBeGreaterThanOrEqual(48)
    const hrefs = await tiles.evaluateAll(els => els.map(el => el.getAttribute('href') ?? ''))
    for (const h of hrefs) {
      expect(h, `/ecosystem: use href ${h} 非 sprite 锚(禁 img/data URI 回潮)`).toMatch(/^#[a-z0-9-]+$/)
    }
    // YTTERBIUM_V1 D1(业主令①,2026-10-14):图标**彩色优先** ——
    // ① 全量引用须为主干形态 `#{k}`;**禁 `#{k}-mono` 平行符号回潮**
    //   (旧 THULIUM_V1 令⑥ 黑白化链路,随令① 整体退役);
    // ② color 键须直引主干 `#{k}`(补集判据:一个 color 键都不引 = 回潮面空转)。
    const monoRegression = hrefs.filter(h => h.endsWith('-mono'))
    expect(monoRegression, `/ecosystem: -mono 平行符号回潮: ${monoRegression.join(',')}`).toEqual([])
    expect(COLOR_STEMS.length, 'POOL_KEYS color 键集过小(彩色判据空转)').toBeGreaterThan(100)
    const directColor = hrefs.filter(h => COLOR_STEMS.some(k => h === `#${k}`))
    expect(directColor.length, `/ecosystem: color 键直引主干数 = ${directColor.length}(彩色优先须 >0)`).toBeGreaterThan(0)
    await toDarkMode(page)
    const nDark = await page.locator('svg[data-vendor-icon] use').count()
    expect(nDark, '/ecosystem(暗档): 图鉴卡行图标数丢失').toBeGreaterThanOrEqual(48)
  })

  test('/about 关于页(匿名 · 致谢台账单源在场)', async ({ page }) => {
    await gotoApp(page, '/about')
    // URANIUM D12:a11y 文案随语种演化,锚点改吃稳定 testid
    const credits = page.getByTestId('about-credits')
    await expect(credits, '/about: 致谢段(aria-label="credits")未渲染').toBeVisible({ timeout: 10_000 })
    // CREDITS 卡片逐张外链(homepage + license);判「至少一条外链在场」=
    // 数据单源(lib/credits.ts)真在渲染而非空壳
    expect(
      await credits.locator('a[rel="noopener"]').count(),
      '/about: 致谢清单为空(credits.ts 未渲染)',
    ).toBeGreaterThanOrEqual(1)
  })

  test('/rankings 市场观测三榜结构(alice · 与 j28 深覆盖互补)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/rankings')
    await expect(page.locator('[data-testid="ranking-boards"]'), '/rankings: 三榜容器未渲染')
      .toBeVisible({ timeout: 10_000 })
    const boards = await page.locator('[data-ranking-dim]').count()
    expect(boards, '/rankings: 三维榜卡数(模型/模型厂商/客户端)').toBeGreaterThanOrEqual(3)
    // 生态流动墙(EcosystemMarquee 挂本页页尾,XENON D5/THALLIUM 产物)—— 亮暗双档
    // 两轨原生 `<use :href="#key">` sprite 锚(装饰面无 data-brand-icon 锚 ⇒ 结构断言)
    const tiles = page.locator('[data-marquee-tile] svg use')
    await expect(tiles.first(), '/rankings: 流动墙 tile 未渲染').toBeVisible({ timeout: 10_000 })
    const n = await tiles.count()
    expect(n, `/rankings: 流动墙 tile 数 = ${n}(两轨 24×2 副本 = 96,期望 ≥ 48)`).toBeGreaterThanOrEqual(48)
    const hrefs = await tiles.evaluateAll(els => els.map(el => el.getAttribute('href') ?? ''))
    for (const h of hrefs) {
      expect(h, `/rankings: use href ${h} 非 sprite 锚(禁 img/data URI 回潮)`).toMatch(/^#[a-z0-9-]+$/)
    }
    // YTTERBIUM_V1 D1(令①):彩色墙 —— color 键直引主干;**禁 `#{k}-mono` 回潮**
    const wallMono = hrefs.filter(h => h.endsWith('-mono'))
    expect(wallMono, `/rankings: 流动墙 -mono 平行符号回潮: ${wallMono.join(',')}`).toEqual([])
    const wallColor = hrefs.filter(h => COLOR_STEMS.some(k => h === `#${k}`))
    expect(wallColor.length, `/rankings: 流动墙彩色主干数 = ${wallColor.length}(彩色优先须 >0)`).toBeGreaterThan(0)
    for (const h of hrefs) {
      expect(h, `/rankings: 非主干形态引用: ${h}`).toMatch(/^#[a-z0-9]+$/)
    }
    await toDarkMode(page)
    const nDark = await page.locator('[data-marquee-tile] svg use').count()
    expect(nDark, '/rankings(暗档): 流动墙 tile 数丢失').toBeGreaterThanOrEqual(48)
  })

  // THALLIUM_V1 D3(R-01/V242):内联 sprite 根 svg **零几何收口**回归判据。
  // 病灶 = 裸根 `<svg>` 在同文档内是参与布局的行内替换元素(缺省 300×150),
  // 把 `#app` 连同 Appbar 整体下推;dev 无此插件 ⇒ 生产构建页是唯一取证面。
  // 三断言:① 根 svg 已收口(计算高度 0);② Appbar 钉在 inset 顶(y=0 附近,
  // 允许 1px 底边框浮点容差);③ #app 首元素不因 sprite 产生顶部偏移。
  test('内联 sprite 零几何收口(Appbar 布局回归,R-01)', async ({ page }) => {
    await loginAs(page, 'valadm', 'Admin#12345', '/usage')
    const root = page.locator('body > svg[aria-hidden="true"]').first()
    expect(await root.count(), '内联 sprite 根 svg 不在 body 首位或缺 aria-hidden').toBeGreaterThan(0)
    const geo = await root.evaluate((el) => {
      const r = el.getBoundingClientRect()
      return { h: r.height, w: r.width, top: r.top }
    })
    expect(geo.h, `sprite 根高度 = ${geo.h}(应 0;>0 即参与布局 = Appbar 错位回潮)`).toBe(0)
    const header = page.locator('header[data-slot], header').first()
    const hb = await header.boundingBox()
    expect(hb, 'Appbar header 无几何(页面未挂载?)').toBeTruthy()
    // 收口生效 ⇒ header 顶 ≈ 0(旧病灶 = 被 300×150 sprite 下推至 ~150px)
    expect(hb!.y, `Appbar y = ${hb!.y}(应 ≈0)`).toBeLessThan(8)
  })
})
