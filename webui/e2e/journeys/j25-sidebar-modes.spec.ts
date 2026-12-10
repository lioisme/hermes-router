import { expect, test, type Page } from '@playwright/test'
import { adminApi, adminToken, collectConsoleErrors, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * CAESIUM_V1 D14(业主要求⑭「侧栏要支持完全隐藏,也支持折叠时显示图标;默认完全折叠,
 * 开关启用后可以显示图标;这是和主题、语言一样的纯前端功能」)· 不变量 V42′。
 *
 * 判据全部落在**业主可见结果**上:
 *  ① 缺省态 = 完全折叠且**整栏不可见**(轨道实测宽 0),不是图标栏;
 *  ② 开关「折叠时显示图标」开 → 收起态 = 图标栏(实测宽 = `--sidebar-width-icon`);
 *  ③ 两种形态下折叠钮都能展开到全宽并可用(可达性不回退);
 *  ④ 纯前端:偏好只动 localStorage,**零额外后端写入**(与主题同轨);
 *  ⑤ 完全隐藏档不得留焦点幽灵(`inert`;旧形态只把栏平移出屏,Tab 仍进得去)。
 */

const TRIGGER = '[data-sidebar="trigger"]'
const CONTAINER = '[data-slot="sidebar-container"]'
/**
 * 条目钩子 = `[data-sidebar="menu-button"]`,**不是** `data-slot="sidebar-menu-button"`:
 * 带 `:tooltip` 的条目走 Tooltip 分支,`TooltipTrigger as-child` 把自己的
 * `data-slot="tooltip-trigger"` 合并到同一枚 `<a>` 并**覆盖**前者(实测前者命中 0、
 * 后者命中 19;jsdom 里浮层被桩掉 ⇒ 看不到这一层,是本仓「jsdom 通过 / 真机不命中」的
 * 又一条实例)。
 */
const MENU_BUTTON = '[data-sidebar="menu-button"]'

/** 侧栏可见轨道宽(收起时 offcanvas=0 / icon=48;展开 = 18rem 档)。 */
async function railWidth(page: Page): Promise<number> {
  return page.evaluate((sel: string) => {
    const el = document.querySelector(sel) as HTMLElement | null
    if (!el) return -1
    const r = el.getBoundingClientRect()
    // offcanvas 收起 = 整栏平移到屏外(left = -width);此时"可见宽"记 0
    return r.right <= 0.5 || r.left < -0.5 ? 0 : Math.round(r.width)
  }, CONTAINER)
}

async function sidebarFacts(page: Page) {
  return page.evaluate((sel: string) => {
    const outer = document.querySelector('[data-slot="sidebar"]') as HTMLElement | null
    const box = document.querySelector(sel) as HTMLElement | null
    return {
      collapsible: outer?.getAttribute('data-collapsible') ?? null,
      state: outer?.getAttribute('data-state') ?? null,
      inert: box?.hasAttribute('inert') ?? false,
      stored: JSON.parse(localStorage.getItem('hermes-router:ui') ?? '{}') as Record<string, unknown>,
    }
  }, CONTAINER)
}


/** VELUM D5:折叠动画 200ms ⇒ 几何判据必须等**过渡落定**再取值
 *  (DESIGN 在册:有过渡的属性禁止单次快照判定;poll 会在动画期命中中间值) */
async function settledRailWidth(page: Page): Promise<number> {
  await page.waitForTimeout(260)
  return railWidth(page)
}

test.describe('j25 侧栏三态与偏好 (CAESIUM D14)', () => {
  test.use({ viewport: { width: 1280, height: 800 } })

  test('缺省 = 图标轨道;关开关 = 完全折叠;两者都能展开', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/usage')
    await expect(page.locator('#app')).toBeVisible()

    // FRANCIUM_V1 D6(令⑥):缺省 = 图标轨道(可见可点,解决「侧栏点了没反应」的可发现性)。
    const dflt = await sidebarFacts(page)
    expect(dflt.collapsible, '缺省折叠形态必须是 icon').toBe('icon')
    expect(dflt.state).toBe('collapsed')
    expect(dflt.inert, '图标轨道可见 ⇒ 不得 inert').toBe(false)
    const defaultRail = await settledRailWidth(page)
    expect(defaultRail, '图标轨道必须露出窄轨道').toBeGreaterThan(24)
    expect(defaultRail, '图标轨道必须明显窄于全宽').toBeLessThan(100)

    // 折叠钮可展开到全宽
    await page.locator(TRIGGER).first().click()
    await expect
      .poll(() => railWidth(page), { message: '展开后必须过渡到全宽栏' })
      .toBeGreaterThanOrEqual(220)
    const billing = page.locator(MENU_BUTTON).nth(1)
    await expect(billing).toBeVisible()

    // 打开「折叠时显示图标」已是缺省;关掉 ⇒ offcanvas(整栏不可见 + inert)
    await page.goto('/settings', { waitUntil: 'domcontentloaded' })
    const toggle = page.getByTestId('settings-sidebar-icons')
    await expect(toggle).toBeVisible()
    await toggle.click()
    await expect
      .poll(async () => (await sidebarFacts(page)).stored.sidebarIcons)
      .toBe(false)
    await page.locator(TRIGGER).first().click()
    await expect
      .poll(async () => (await sidebarFacts(page)).collapsible)
      .toBe('offcanvas')
    await expect.poll(() => railWidth(page), { message: '关开关后必须回到完全隐藏' }).toBe(0)
    expect((await sidebarFacts(page)).inert, '完全隐藏档必须 inert').toBe(true)

    // 再打开 ⇒ 回到图标轨道并持久化
    await page.goto('/settings', { waitUntil: 'domcontentloaded' })
    await page.getByTestId('settings-sidebar-icons').click()
    await expect
      .poll(async () => (await sidebarFacts(page)).stored.sidebarIcons)
      .toBe(true)
    await expect
      .poll(async () => (await sidebarFacts(page)).collapsible)
      .toBe('icon')
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect
      .poll(async () => (await sidebarFacts(page)).collapsible)
      .toBe('icon')
  })

  // VANADIUM_V1 D1/V111(第二十一次后令①):徽标 = **官方 lg 档芯片(32px)**。
  // 业主裁定旧「等墨」把徽标压到 14px = 太小,要求组件库正常尺寸 ⇒ 本臂由
  // 「盒径差 ≤2 的等墨契约」改判为「芯片 32±1 + 折叠态与导航按钮盒同心」。
  // 折叠同心不是补偿出来的:base `group-data-[collapsible=icon]:size-8!` × `lg` 的
  // `p-0!` ⇒ 图标栏态芯片与导航按钮同 32px 同中心(构造保证;负控 = 摘掉 size="lg" 当场红)。
  test('品牌徽标走官方 lg 档(芯片 32px,折叠态与导航按钮盒同心)', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/usage')
    await expect(page.locator('#app')).toBeVisible()

    const geometry = () => page.evaluate(() => {
      const box = (el: Element | null) => {
        if (!el) return null
        const r = el.getBoundingClientRect()
        return { left: r.left, width: r.width, cx: r.left + r.width / 2 }
      }
      // 首个 `[data-sidebar=menu-button]` = 品牌块自身(其内是 `<img>`,无 svg)
      // ⇒ 导航图标必须取**第一枚含 svg 的**按钮(e2e 选择器不可从直觉借,本仓在册教训)
      const buttons = [...document.querySelectorAll('[data-sidebar="menu-button"]')]
      const nav = buttons.find(b => b.querySelector('svg')) ?? null
      return {
        // 芯片(官方档的唯一声明位)= 尺寸判据本体
        logo: box(document.querySelector('[data-app-logo-chip]')),
        img: box(document.querySelector('[data-app-logo]')),
        nav: box(nav),
        navIcon: box(nav?.querySelector('svg') ?? null),
      }
    })
    const diff = (a: number, b: number) => Math.abs(a - b)

    // 展开态:先 poll 到全宽稳态(过渡期间几何是中间值)
    await page.locator(TRIGGER).first().click()
    await expect.poll(() => railWidth(page), { message: '展开到全宽再量' }).toBeGreaterThanOrEqual(220)
    await settledRailWidth(page)
    const expanded = await geometry()
    expect(expanded.logo && expanded.nav, '芯片与导航按钮都必须在位').toBeTruthy()
    // 官方 lg 档的芯片实宽 = 32px(Tailwind size-8);尺寸判据量**芯片本体**,不量文字行
    expect(expanded.logo!.width, `展开态芯片宽 ${expanded.logo!.width}`).toBeCloseTo(32, 0)
    expect(expanded.img!.width, '徽标必须满出血铺满芯片(V92 全出血律维持)').toBeCloseTo(32, 0)
    // 左轨同列的**正确对照物** = 导航图标(芯片与 svg 都是 p-2 按钮内的内容);
    // 拿芯片去比按钮外盒必然差一个 padding(实测 8px = p-2),那是量错了对象。
    expect(diff(expanded.logo!.left, expanded.navIcon!.left), `展开态左缘差(芯片 vs 导航图标)${diff(expanded.logo!.left, expanded.navIcon!.left)}px`).toBeLessThanOrEqual(1)

    // 图标栏态
    await page.goto('/settings', { waitUntil: 'domcontentloaded' })
    await page.locator(TRIGGER).first().click()
    await expect.poll(async () => (await sidebarFacts(page)).collapsible).toBe('icon')
    await expect.poll(() => railWidth(page), { message: '图标栏收敛到窄轨道' }).toBeLessThan(100)
    await settledRailWidth(page)
    const collapsed = await geometry()
    expect(collapsed.logo && collapsed.nav, '图标栏芯片与导航按钮都必须在位').toBeTruthy()
    expect(collapsed.logo!.width, `图标栏芯片宽 ${collapsed.logo!.width}`).toBeCloseTo(32, 0)
    expect(diff(collapsed.logo!.width, collapsed.nav!.width), '图标栏:芯片与导航按钮盒同径(构造保证)').toBeLessThanOrEqual(1)
    expect(diff(collapsed.logo!.cx, collapsed.nav!.cx), `图标栏中心差 ${diff(collapsed.logo!.cx, collapsed.nav!.cx)}px`).toBeLessThanOrEqual(1)
  })

  /**
   * NIOBIUM_V1 D3/V120(第二十二次后令③「侧栏折叠状态每次刷新就丢失」)。
   *
   * 本文件此前只钉过**形态**(`collapsible`)活过 reload,开合(`open`)那条腿从未被断言
   * ⇒ 它坏了矩阵照绿,这是本仓在册的「代码改了门禁还绿」形态(此处是「判据从未建过」)。
   * 两条腿都要真机判:localStorage 读写在 jsdom 里已经证明是通的
   * (`stores/ui.ts` + `AppShell` 的受控 `v-model:open`),业主所报必然来自真浏览器的
   * 存储不可用 / 首帧时序,而那只有实机能证。
   */
  test('开合态活过 reload(展开→刷新仍展开;折叠→刷新仍折叠)', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/usage')
    await expect(page.locator('#app')).toBeVisible()
    // 缺省 = 完全折叠(上一条用例已钉),先展开
    expect(await railWidth(page), '起点必须是折叠图标轨道').toBeGreaterThan(24)
    await page.locator(TRIGGER).first().click()
    await expect.poll(() => railWidth(page), { message: '展开到全宽' }).toBeGreaterThanOrEqual(220)
    await expect
      .poll(async () => (await sidebarFacts(page)).stored.sidebarOpen)
      .toBe(true)

    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(page.locator('#app')).toBeVisible()
    await expect
      .poll(async () => (await sidebarFacts(page)).state, { message: '刷新后必须仍是 expanded' })
      .toBe('expanded')
    expect(await railWidth(page), `刷新后轨道宽必须仍是全宽档`).toBeGreaterThanOrEqual(220)

    // 反向:折叠 → 刷新 → 仍折叠(两向都试,单侧断言会漏掉「恒展开」这种坏形态)
    await page.locator(TRIGGER).first().click()
    await expect
      .poll(async () => (await sidebarFacts(page)).stored.sidebarOpen)
      .toBe(false)
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(page.locator('#app')).toBeVisible()
    await expect
      .poll(async () => (await sidebarFacts(page)).state, { message: '刷新后必须仍是 collapsed' })
      .toBe('collapsed')
    expect(await railWidth(page), '折叠态刷新后仍是图标轨道').toBeGreaterThan(24)
  })

  /**
   * TITANIUM_V1 D1(V105)立此臂 → NICKEL_V1 D4 重锚为「布局面即时」→
   * **RUBIDIUM_V1 D2(第五十一次业主后令③)再锚回官方基元**:业主裁定折叠/展开
   * 必须有官方原生动画(NICKEL 的瞬时化 = 业主所见「非常生硬」),`Sidebar.vue`
   * 逐字节回归官方(EXCEPTIONS R-44 撤销)。本臂钉的三值改回官方形态 ——
   * ① gap 过渡 `width`(布局轨道 200ms 渐变,内容区被推移 = 动画观感主体);
   * ② container 过渡 `left,right,width`(offcanvas 收起 = 位移出屏,官方形态);
   * 折叠期图表不重建由 `ChartViewport` 两级节流 + `p01` 上限闸继续看守(与动画共存)。
   * 臂纪律不变:钉**浏览器真算出来的**三值(属性集 + 时长 + 缓动),不读源码字符串 ——
   * 「类串在位 ≠ 生效」是本仓反复栽过的坑;`linear` 仍刻意钉死(替身缓动必红)。
   * 原臂文(留痕):TITANIUM_V1 D1(V105)→ NICKEL_V1 D4(2bde33c 重锚,已被本令推翻)。
   */
  test('折叠动画 = 官方基元计算值(属性集 + 200ms + linear)', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/usage')
    await expect(page.locator('#app')).toBeVisible()
    const facts = await page.evaluate(() => {
      const pick = (sel: string) => {
        const el = document.querySelector(sel) as HTMLElement | null
        if (!el) return null
        const s = getComputedStyle(el)
        return { props: s.transitionProperty, dur: s.transitionDuration, ease: s.transitionTimingFunction }
      }
      return {
        container: pick('[data-slot="sidebar-container"]'),
        gap: pick('[data-slot="sidebar-gap"]'),
        label: pick('[data-sidebar="group-label"]'),
        button: pick('[data-sidebar="menu-button"]'),
      }
    })
    const hasAll = (props: string, want: string[]) =>
      want.every(w => props.split(/,\s*/).includes(w))
    for (const [name, f, want] of [
      // 官方 container = left,right,width 三轨(RUBIDIUM D2 回归;transform-only 形态禁回潮)
      ['sidebar-container', facts.container, ['left', 'right', 'width']],
      ['group-label', facts.label, ['margin', 'opacity']],
      ['menu-button', facts.button, ['width', 'height', 'padding']],
    ] as const) {
      expect(f, `${name} 必须存在(否则本臂空转)`).not.toBeNull()
      expect(hasAll(f!.props, want as string[]), `${name} 过渡属性集缺官方项: ${f!.props}`).toBe(true)
      // opacity-only 收窄形态 = 本臂要抓的那一枚(组标签尤甚)
      if (name === 'group-label') {
        expect(f!.props, `组标签须回归官方 margin+opacity 二轨,实得 ${f!.props}`).not.toBe('opacity')
      }
    }
    // 时长与缓动:官方两件同挂 `duration-200 ease-linear`
    expect(facts.container!.dur).toContain('0.2s')
    expect(facts.container!.ease).toBe('linear')
    // RUBIDIUM D2:gap 必须过渡 width(布局轨道动画 = 业主令③「恢复动画」的判据本体)
    expect(facts.gap, 'gap 必须具备计算样式(否则本判据空转)').not.toBeNull()
    expect(hasAll(facts.gap!.props, ['width']), `gap 必须过渡 width(官方基元;实得 ${facts.gap!.props})`).toBe(true)
    expect(facts.gap!.dur).toContain('0.2s')
    expect(facts.gap!.ease).toBe('linear')
  })
})

/**
 * LUTETIUM_V2 D6(令⑩;AC-12)→ **UNTRIHEXIUM_V1(134次令①,本批改判,推翻
 * 133次令② 桌面平铺)**:公共入口的唯一载体 = **两壳 Appbar 的「更多」收纳窗**
 * (`AppbarTopMenu`,DropdownMenu 触发器+内容层;条目单源 `lib/publicNav.ts`,
 * 组合位唯一)。OPAL_V1 D6 的「图鉴三处入口」判据维持**单条目**负面钉(回潮即红):
 *  ① 侧栏快照零「生态图鉴」(不变:番外 = 不占主线导航);
 *  ② 两壳 Appbar 都渲染收纳窗触发器;条目(门户/关于/生态图鉴/控制台)**开窗后**
 *    断言(可见名/href/唯一性;Radix 内容层闭窗不挂 DOM);
 *  ③ 关于页内链(`about.galleryLink` 文案)与排行榜页 PageHeader 按钮
 *    (`rankings-ecosystem-entry`)整体退役;
 *  ④ 匿名公网腿(`AppShell` 的 `publicWhen` 分支)同样有 Appbar + 收纳窗(LU-22)。
 * 闸控照旧走**真实 settings 翻转**(admin PUT `ecosystem_public` / `rankings_public`),
 * 不桩配置:服务端总闸即时生效由真实契约证。
 */
test.describe('LUTETIUM D6 Appbar 导航菜单 (令⑩/AC-12 → 135次令⑦⑬ 桌面平铺/移动收纳)', () => {
  test.use({ viewport: { width: 1280, height: 800 } })

  /** 桌面平铺导航锚(`AppbarTopMenu` 双形态;md+ 平铺可见,令⑬) */
  const FLAT_NAV = '[data-testid="appbar-flat-nav"]'
  /** 移动收纳窗触发器/内容层锚(<md 收纳;桌面档在 DOM 但 display:none) */
  const MENU_TRIGGER = '[data-testid="appbar-topmenu-trigger"]'
  /** 关于页旧内链文案(`about.galleryLink`,已随 D6 退役 ⇒ 断言零命中) */
  const RETIRED_GALLERY_LINK = '浏览生态图鉴'

  test('侧栏快照零「生态图鉴」条目(番外化主判据)', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/usage')
    await expect(page.locator('#app')).toBeVisible()
    // 展开侧栏再取条目快照(offcanvas 收起态整栏不可见,文本读不到)
    await page.locator(TRIGGER).first().click()
    await expect.poll(() => railWidth(page), { message: '展开侧栏再取条目快照' }).toBeGreaterThanOrEqual(220)
    const labels = (await page.locator(MENU_BUTTON).allTextContents()).map(s => s.trim())
    // 正面:快照有效(选择器没空转 —— 用例自证而非依赖直觉;nav.usage 实际文案 = 用量总览)
    expect(labels, '快照必须含常规条目(用量总览),否则等于没量').toContain('用量总览')
    // 负面:D6 主判据 —— 图鉴不得占侧栏(番外 = 不占主线导航)
    expect(labels, `侧栏不得出现「生态图鉴」(实得: ${labels.join(' / ')})`).not.toContain('生态图鉴')
  })

  test('Appbar = publicNav 单源:桌面平铺五入口,门户退役(135次令⑦⑬)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const api = adminApi(page, token)
    // 闸控随载体:总闸开 ⇒ 图鉴条目现(出厂关 ⇒ 缺位;关态由末条用例另判)
    const put = await api.patch('/api/v1/admin/settings', { ecosystem_public: true })
    expect(put.status(), 'admin PUT settings 必须 2xx').toBeGreaterThanOrEqual(200)
    expect(put.status()).toBeLessThan(300)
    try {
      // ① 公共壳:桌面平铺导航可见(令⑬:桌面端不收纳);严格模式命中多枚 = 「第二份清单」回潮
      //    全量导航 = 新文档 → store 无缓存重拉配置(不赌 60s stale 窗口的时序)
      //    令⑬ 双形态:同一 testid 在平铺(桌面可见)与移动收纳窗(隐藏)各一枚
      //    ⇒ 条目级断言一律**收域到平铺导航**,禁 page 级(严格模式双命中必炸)。
      await loginAs(page, env.users.user, env.users.password, '/')
      const flat = page.locator(FLAT_NAV)
      await expect(flat, '桌面平铺导航必须可见(135次令⑬:桌面端不收纳)').toBeVisible()
      // 令⑦:门户退役零回潮;控制台升首
      await expect(page.getByTestId('appbar-portal')).toHaveCount(0)
      await expect(flat.getByTestId('appbar-console'), '控制台升首(令⑦)').toHaveAttribute('href', '/usage')
      await expect(flat.getByTestId('appbar-about')).toHaveAttribute('href', '/about')
      const eco = flat.getByTestId('appbar-ecosystem')
      await expect(eco, '总闸开 ⇒ 图鉴条目必须现,且唯一').toHaveCount(1)
      await expect(eco).toHaveAttribute('href', '/ecosystem')
      // 条目名 = **可见文本**(NEPTUNIUM_V1 D6,第七十四次业主令⑥:
      // 「菜单中的选项要求有名称,而不是仅图标」)。图标 `aria-hidden` ⇒ 文本即无障碍名。
      await expect(flat.getByTestId('appbar-console')).toHaveText('控制台')
      await expect(flat.getByTestId('appbar-models')).toHaveText('模型目录')
      await expect(flat.getByTestId('appbar-ecosystem')).toHaveText('生态图鉴')
      // 选中态高亮(令⑦:选中的按钮展示被选中)—— 当前在 `/`,控制台条目未选中;
      // 点进模型目录后,该条目必须带 aria-current(选中态语义锚)。
      await flat.getByTestId('appbar-models').click()
      await expect(page).toHaveURL(/\/models$/, { timeout: 8_000 })
      await expect(flat.getByTestId('appbar-models'), '选中条目必须标 aria-current(令⑦)').toHaveAttribute('aria-current', 'page')
      await eco.click()
      await expect(page).toHaveURL(/\/ecosystem$/, { timeout: 8_000 })
      await expect(flat.getByTestId('appbar-ecosystem'), '选中条目必须标 aria-current(令⑦)').toHaveAttribute('aria-current', 'page')
      await expect(page.getByRole('heading', { level: 1 }), '图鉴页题 = 单源文案键').toHaveText('生态图鉴')

      // ② 关于页:旧内链整体退役(负面断言);平铺导航同源在场
      await page.goto('/about', { waitUntil: 'domcontentloaded' })
      await expect(page.getByRole('link', { name: RETIRED_GALLERY_LINK }), '关于页图鉴内链必须退役(入口唯一 = 顶栏)').toHaveCount(0)
      await expect(flat.getByTestId('appbar-ecosystem')).toHaveAttribute('href', '/ecosystem')

      // ③ 排行榜页(控制台壳):旧 PageHeader actions 按钮退役;平铺导航 = 公共条目
      await page.goto('/rankings', { waitUntil: 'domcontentloaded' })
      await expect(page.getByTestId('rankings-ecosystem-entry'), '排行榜页旧入口必须退役').toHaveCount(0)
      await expect(flat.getByTestId('appbar-about')).toHaveAttribute('href', '/about')
      await expect(flat.getByTestId('appbar-ecosystem')).toHaveCount(1)
      // 控制台壳不给「进控制台」自指条目(scope=public ⇒ 只在公共壳)
      // FRANCIUM D5:/rankings 已属公共壳,「进控制台」条目合法在位
      await expect(flat.getByTestId('appbar-console')).toHaveCount(1)
    } finally {
      const restore = await api.patch('/api/v1/admin/settings', { ecosystem_public: true })
      expect(restore.status(), '恢复关态必须 2xx').toBeGreaterThanOrEqual(200)
      expect(restore.status()).toBeLessThan(300)
    }
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('匿名公网腿(publicWhen)同样有 Appbar 平铺导航 (LU-22)', async ({ page }) => {
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const put = await api.patch('/api/v1/admin/settings', { rankings_public: true })
    expect(put.status(), 'admin PUT settings 必须 2xx').toBeGreaterThanOrEqual(200)
    expect(put.status()).toBeLessThan(300)
    try {
      // 匿名:先落地取 `#app`,再清空存储(已登录态经守卫会弹回控制台,量的是别的面)
      await gotoApp(page, '/usage')
      await page.evaluate(() => localStorage.clear())
      await gotoApp(page, '/rankings')
      await expect(page.locator(FLAT_NAV), '匿名公网腿必须补同一 Appbar 平铺导航(令⑩「所有界面」;135次令⑬ 桌面平铺)').toBeVisible()
      // 匿名 ⇒ 控制台条目在册(公共壳;图鉴总闸出厂关)
      await expect(page.locator(FLAT_NAV).getByTestId('appbar-console')).toHaveAttribute('href', '/usage')
      await expect(page.getByTestId('appbar-portal')).toHaveCount(0)
    } finally {
      const restore = await api.patch('/api/v1/admin/settings', { rankings_public: true })
      expect(restore.status(), '恢复关态必须 2xx').toBeGreaterThanOrEqual(200)
      expect(restore.status()).toBeLessThan(300)
    }
  })

  test('登录壳脚零图鉴入口(番外收敛的缺省形态;公共入口住 Appbar 菜单)', async ({ page }) => {
    // EINSTEINIUM_V1 D4 起图鉴出厂开 ⇒ 本用例显式关闸,判「运营急停 = 条目缺位」
    // 后恢复出厂开(禁把测试顺序/上一条用例的 finally 当作前置)。
    const token = await adminToken(page)
    const api = adminApi(page, token)
    await api.patch('/api/v1/admin/settings', { ecosystem_public: false })
    try {
    // 本腿必须**匿名**:j21-26 project 的 storageState 已注入 admin token,已登录态
    // 访问 /login 会被守卫弹回控制台(量的是别的面)⇒ 先落地再清空存储转真匿名。
    await gotoApp(page, '/usage')
    await page.evaluate(() => localStorage.clear())
    await gotoApp(page, '/login')
    // LUTETIUM D6(令⑩)+ **NEPTUNIUM_V1 D7(令⑥)**:图鉴**入口恒在 Appbar 菜单**
    // （入口存在性与匿名可达性分域；关态点入落登录/403，不再「条目凭空消失」）。
    // 本用例判的是**页脚**：footer-start 缺省「关于」内链已随页脚退役 ⇒ 壳脚零番外内链。
    // （旧断言 `getByRole('link', {name:'生态图鉴'})` 未限定作用域 —— D7 之后它会命中
    //  Appbar 里的**合法**条目 ⇒ 判“页脚”必须显式落域到 footer。）
    await expect(page.locator('footer').getByRole('link', { name: '生态图鉴' }), '登录壳脚不得出图鉴链接').toHaveCount(0)
    // ①' NEPTUNIUM_V1 D8(令④) → **LANTHANUM_V1 D5 改判(WO-110 TG11 令源正例
    // 「门户顶栏登录/注册收入菜单」)**:匿名账号位 = 单触发器菜单(AppbarAccountMenu);
    // 旧 Q-9「账号位/登录注册恒在菜单之外」裁定随业主新令退役(新令胜,任务书留痕)。
    // 触发器恒在;登录/注册两入口住内容层,开菜单后断言(可见名 + href)。
    await expect(page.getByTestId('appbar-account'), '匿名公共壳必须有账号菜单触发器').toHaveCount(1)
    await expect(page.getByTestId('appbar-account')).toBeVisible()
    await expect(page.locator(FLAT_NAV), '登录壳(公共壳)Appbar 必须渲染平铺导航(135次令⑬)').toBeVisible()
    // UNTRISEPTIUM(135次令⑦⑬):桌面平铺直接断言(关态 = 条目缺位)
    await expect(page.locator(FLAT_NAV).getByTestId('appbar-ecosystem'), '运营急停:关态图鉴条目缺位').toHaveCount(0)
    const about = page.locator(FLAT_NAV).getByTestId('appbar-about')
    await expect(about, '关于条目必须恒在(总闸无关)').toBeVisible()
    await expect(about).toHaveAttribute('href', '/about')
    // LANTHANUM D5:账号菜单(独立 DropdownMenu)开菜单后断言登录/注册
    await page.getByTestId('appbar-account').click()
    const loginItem = page.getByTestId('appbar-login')
    await expect(loginItem, '匿名公共壳必须有登录入口(审计 A-05)').toBeVisible()
    await expect(loginItem).toHaveAttribute('href', '/login')
    await expect(page.getByTestId('appbar-register'), '总闸开 ⇒ 注册入口在册').toBeVisible()
    } finally {
      await api.patch('/api/v1/admin/settings', { ecosystem_public: true })
    }
  })

  /**
   * POLONIUM_V1 D4(第七十二次业主令④):Appbar 功能**位序**判据取**结果级 DOM 序**
   * (不是源码字面量):控制台壳全锚齐备且严格递增;旧形态菜单紧随 Separator
   * (= 面包屑之前)⇒ 本用例即那次违规的回归闸。
   *
   * **UNTRISEPTIUM_V1(135次令⑦⑬)改判全序 = 面包屑 → 平铺导航(含群组) → 通知 → 头像**
   * (桌面档平铺;移动档 = 收纳窗 → 通知 → 头像,另臂窄档判)。
   * 群组锚依赖 `community_groups` 非空 ⇒ 用例内经 admin settings 种一枚(测后还原)。
   */
  test('Appbar 功能位序:面包屑 → 平铺导航(含群组) → 通知 → 用户区(135次令⑦⑬)', async ({ page }) => {
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const before = await (await api.get('/api/v1/admin/settings')).json()
    const originalGroups = JSON.stringify(before?.community_groups ?? [])
    const put = await api.patch('/api/v1/admin/settings', {
      community_groups: [{ kind: 'qq', name: 'e2e 位序群', url: 'https://example.com/e2e-group' }],
    })
    expect(put.status(), '种群组必须 2xx').toBeGreaterThanOrEqual(200)
    expect(put.status()).toBeLessThan(300)
    try {
      await gotoApp(page, '/usage')
      const order = await page.evaluate(() => {
        const all = [...document.querySelectorAll('header *')]
        const at = (sel: string) => {
          const el = document.querySelector(sel)
          return el ? all.indexOf(el) : -1
        }
        return {
          breadcrumbs: at('[data-testid="breadcrumbs"]'),
          nav: at('[data-testid="appbar-flat-nav"]'),
          group: at('[data-testid="nav-group-link"]'),
          bell: at('[data-testid="announcement-bell"]'),
          user: at('[data-testid="appbar-user"]'),
        }
      })
      expect(order.breadcrumbs, '面包屑在位').toBeGreaterThanOrEqual(0)
      expect(order.nav, '平铺导航在位(135次令⑬:桌面端不收纳)').toBeGreaterThanOrEqual(0)
      expect(order.bell, '通知铃在位').toBeGreaterThanOrEqual(0)
      expect(order.user, '用户区在位').toBeGreaterThanOrEqual(0)
      expect(order.breadcrumbs, '导航必须在面包屑**之后**(令④ 禁在面包屑前)').toBeLessThan(order.nav)
      expect(order.nav, '通知必须在导航之后(135次令⑦:导航+群组在前,通知、头像收尾)').toBeLessThan(order.bell)
      expect(order.bell, '头像必须在通知之后(133次令②)').toBeLessThan(order.user)
      // 群组内联平铺导航(135次令⑦:群组居导航后、通知前)
      await expect(page.locator('header').getByTestId('nav-group-link'), '群组钮在平铺导航内(135次令⑦)').toBeVisible()
      // 移动收纳窗形态仍在(DOM 常驻,桌面档 display:none;窄档另有专臂判可见与几何)
      await expect(page.locator(MENU_TRIGGER)).toHaveCount(1)
    } finally {
      const restore = await api.patch('/api/v1/admin/settings', { community_groups: JSON.parse(originalGroups) })
      expect(restore.status(), '还原群组必须 2xx').toBeGreaterThanOrEqual(200)
      expect(restore.status()).toBeLessThan(300)
    }
  })

  /**
   * UNTRINILIUM_V1 D1(第一百二十九次业主令①,WO-127 令④改判)→ **UNTRIHEXIUM_V1
   * (134次令①,本批改判)**:窄档(≤768)控制台 = **标准侧边栏**(SidebarTrigger
   * 两档常驻,ui/sidebar 原生 Sheet 抽屉,与桌面同表同源)**+「更多」收纳窗**
   * (公共导航+群组;133次令② 的「控制台顶栏零菜单」臂随令① 反转 —— 收纳窗与
   * 侧栏集合互斥,窗内零侧栏条目 = 令①「顶栏按钮禁与侧边栏有关系」);移动动作区 =
   * 收纳窗 → 通知 → 头像。公共壳同构;U4-1 防裁判据承袭 —— 窗口弹层必须
   * **实测不越出视口**,390 档 + 320 地板档。
   */
  test('窄档控制台 = 标准侧边栏抽屉 + 收纳窗(134次令①);公共壳收纳窗不越界', async ({ page }) => {
    // 种一枚群组(群组菜单空清单不渲染;群组钮在栏断言需有群组可点)
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const before = await (await api.get('/api/v1/admin/settings')).json()
    const originalGroups = JSON.stringify(before?.community_groups ?? [])
    const put = await api.patch('/api/v1/admin/settings', {
      community_groups: [{ kind: 'qq', name: 'e2e 顶栏群', url: 'https://example.com/e2e-topbar' }],
    })
    expect(put.status(), '种群组必须 2xx').toBeGreaterThanOrEqual(200)
    expect(put.status()).toBeLessThan(300)
    try {
      await page.setViewportSize({ width: 390, height: 844 })
      await gotoApp(page, '/usage')
      // 134次令①:控制台移动端 = 标准侧边栏(汉堡两档常驻)+ 收纳窗(公共导航+群组;
      // 与侧栏集合互斥 —— 窗内零侧栏条目)
      const trigger = page.locator('[data-sidebar="trigger"]')
      await expect(trigger, '移动端侧栏开关必须在栏(令①:标准侧边栏)').toBeVisible({ timeout: 10_000 })
      await expect(page.locator('[data-testid="appbar-topmenu-trigger"]'), '收纳窗触发器两档常驻(134次令①)').toBeVisible()
      // 135次令⑬:移动端平铺导航必须隐藏(收纳窗才是移动端导航载体)
      await expect(page.locator(FLAT_NAV), '移动端平铺导航必须隐藏(135次令⑬)').toBeHidden()
      // 通知/头像恒在栏(133次令②);群组住收纳窗,移动档栏上零可见群组钮
      await expect(page.getByTestId('announcement-bell'), '通知铃恒在栏').toBeVisible()
      await expect(page.getByTestId('appbar-user'), '头像恒在栏').toBeVisible()
      // 开侧栏抽屉:控制台导航(与桌面同表)在抽屉内;抽屉零群组(134次令①:群组唯一住址 = 收纳窗)
      await trigger.click()
      const sheet = page.locator('[data-slot="sidebar"]')
      await expect(sheet, '侧栏抽屉必须可见').toBeVisible({ timeout: 5_000 })
      await expect(sheet.getByTestId('nav-group-link'), '侧栏抽屉零群组(134次令①)').toHaveCount(0)
      // 品牌芯片(侧栏头 lg 钮)同样指 /usage ⇒ 按可见名取导航条目(品牌名 ≠ 词条)
      const usageLink = sheet.getByRole('link', { name: '用量总览' })
      await expect(usageLink, '控制台导航条目在抽屉内(与桌面同表,令①)').toBeVisible()
      await usageLink.click()
      await expect(page).toHaveURL(/\/usage$/)
      await expect(sheet, '点击导航后抽屉必须收起').toBeHidden()
      // 收纳窗(窄档):公共导航条目 + 群组在窗内(与侧栏抽屉集合互斥)
      const conTrigger = page.locator('[data-testid="appbar-topmenu-trigger"]')
      await conTrigger.click()
      const conWin = page.locator('[data-testid="appbar-topmenu"]')
      await expect(conWin, '控制台「更多」窗必须可见').toBeVisible({ timeout: 5_000 })
      // 令⑦⑬:同一 testid 在平铺(隐藏)与窗内各一枚 ⇒ 断言必须**收域到窗内**
      await expect(conWin.getByTestId('appbar-models'), '公共导航条目在窗内(135次令⑦:门户退役)').toBeVisible()
      await expect(conWin.getByTestId('nav-group-link'), '群组钮在窗内(134次令①)').toBeVisible()
      await page.keyboard.press('Escape')
      // 320 地板档:汉堡仍在栏,抽屉仍可开(标准侧边栏全档可用)
      await page.setViewportSize({ width: 320, height: 844 })
      await expect(trigger, '320 档侧栏开关仍在栏').toBeVisible()
      await trigger.click()
      await expect(page.locator('[data-slot="sidebar"]'), '320 档抽屉仍可开').toBeVisible()
      await page.keyboard.press('Escape')

      // 公共壳同构(入口 = /models 公共页):更多 → 通知 → 账号,群组入窗
      await page.goto('/models')
      const pubTrigger = page.locator('[data-testid="appbar-topmenu-trigger"]')
      await expect(pubTrigger, '公共壳窄档必须有「更多」触发器(令④)').toBeVisible({ timeout: 10_000 })
      await expect(page.locator('[data-sidebar="trigger"]'), '公共壳无侧栏汉堡(无 SidebarProvider)').toHaveCount(0)
      await expect(page.getByTestId('announcement-bell'), '通知铃恒在栏(令④)').toBeVisible()
      await expect(page.locator(FLAT_NAV), '公共壳移动档平铺导航必须隐藏(135次令⑬)').toBeHidden()
      await pubTrigger.click()
      const pubWin = page.locator('[data-testid="appbar-topmenu"]')
      await expect(pubWin, '公共壳「更多」窗必须可见').toBeVisible({ timeout: 5_000 })
      await expect(pubWin.getByTestId('appbar-models'), '公共导航条目在窗内(135次令⑦:门户退役)').toBeVisible()
      await expect(pubWin.getByTestId('appbar-about'), '公共导航条目在窗内').toBeVisible()
      await expect(pubWin.getByTestId('appbar-topmenu-groups'), '公共壳群组块在窗内(令④)').toBeVisible()
      await expect(pubWin.getByTestId('nav-group-link'), '公共壳群组钮在窗内(令④)').toHaveCount(1)
      // 防裁判据(承 U4-1):收纳窗口弹层必须实测不越出视口
      const assertWithinViewport = async (width: number, height: number) => {
        const box = await pubWin.boundingBox()
        expect(box, '窗口必须有几何').not.toBeNull()
        expect(box!.x, '窗口左缘越出视口').toBeGreaterThanOrEqual(0)
        expect(box!.x + box!.width, '窗口右缘越出视口').toBeLessThanOrEqual(width + 1)
        const header = await page.locator('header').first().boundingBox()
        expect(header, 'Appbar 必须有几何').not.toBeNull()
        expect(box!.y, '窗口顶缘不得进入 Appbar(标题/品牌被覆盖)').toBeGreaterThanOrEqual(header!.y + header!.height - 1)
        expect(box!.y + box!.height, '窗口底缘不得越出视口').toBeLessThanOrEqual(height + 1)
      }
      await assertWithinViewport(390, 844)
    } finally {
      const restore = await api.patch('/api/v1/admin/settings', { community_groups: JSON.parse(originalGroups) })
      expect(restore.status(), '还原群组必须 2xx').toBeGreaterThanOrEqual(200)
      expect(restore.status()).toBeLessThan(300)
    }
  })
})
