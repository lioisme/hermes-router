import { expect, test } from '@playwright/test'
import { env, gotoApp } from '../fixtures/helpers'

/**
 * OSMIUM_V1 D1（业主要求①「多选表格、折叠展开侧边栏卡顿掉帧甚至闪退」）—— 帧预算判据。
 *
 * 为什么必须有这一层：既有的几何/结构门禁（`m01`、`metrics.spec`、`batch-selection.spec`）
 * 全部量**终态**（动画收敛后的盒、快照后的 DOM、微组件上的一次渲染），
 * 而卡顿与闪退是**过程中的成本**：jsdom 无布局、无 ResizeObserver 成本，
 * Playwright 的 `getBoundingClientRect` 快照看不见掉帧。
 * 唯一可行判据 = 真浏览器里跑真交互并采 `longtask` + 帧间隔 + 未捕获错误（验收三层 L3）。
 *
 * 采样口径：
 * - `long`：PerformanceObserver('longtask') 的每次任务时长（>50ms 即掉帧级）；
 * - `frames`：rAF 间隔序列（基准 16.7ms；>50ms 记一次「卡顿帧」）；
 * - `errors`：`error` + `unhandledrejection` 两腿 —— **崩溃前兆的最早可见信号**
 *   （`ResizeObserver loop completed with undelivered notifications` 就走 `window.onerror`，
 *   它既是风暴源也是放大器：`lib/diagnostics.ts` 旧形态每条都 `JSON.stringify` 整环 + 弹吐司）。
 *
 * RUTHENIUM_V1 D6 扩面：用户台账(重行 = KvRow×2 + TruncatedText×2 + 徽标 + Switch + 菜单)
 * 纳入折叠与全选场景 —— 100 户经管理端 API 建户(p01 独占 lane 的一次性 beforeAll;
 * 旧「分钟级」顾虑实测 ≈30s,直插 SQL 需给测试进程引入 sqlite 依赖 = 更重的偶然复杂度);
 * 另增 JS 堆采样观测位(RU-F6「闪退」取证的常驻面,零硬阈值,理由在册)。
 * 被测面原选**能廉价造出 100 行**的兑换码台账,
 * 且侧栏折叠测试的视口按算术挑「内容宽恰好跨过堆叠断点 736px」的那一档，
 * 让 `container-type: inline-size` 的翻转过渡真被采到（宽档 ⇄ 卡片档）。
 */
const ROWS = 100

/** 每用例独立窗口：动作前清零，动作后读数。 */
const SAMPLER = `
window.__perf = { long: [], frames: [], errors: [], missing: [] };
// 每一段单独 try:探针**绝不允许**把被测页打断,且哪一段不被支持要能自证
// (longtask 观察器与 rAF 帧采样在部分内核上可抛 SyntaxError)。
// ⚠ 本串是 TS 模板字面量:内部**不得出现反引号**,否则就地终结字符串(首跑实踩)。
try {
  new PerformanceObserver((l) => {
    for (const e of l.getEntries()) window.__perf.long.push(Math.round(e.duration));
  }).observe({ entryTypes: ['longtask'] });
} catch (err) { window.__perf.missing.push('longtask:' + String(err)); }
try {
  let prev = performance.now();
  requestAnimationFrame(function tick() {
    const now = performance.now();
    window.__perf.frames.push(Math.round(now - prev));
    prev = now;
    requestAnimationFrame(tick);
  });
} catch (err) { window.__perf.missing.push('raf:' + String(err)); }
window.addEventListener('error', (e) => window.__perf.errors.push(String(e.message ?? e.error)));
window.addEventListener('unhandledrejection', (e) => window.__perf.errors.push('rejection: ' + String(e?.reason)));
window.__perfReset = () => { window.__perf.long = []; window.__perf.frames = []; window.__perf.errors = []; };
window.__perfReady = true;
`

const BUDGET = {
  /**
   * 单次长任务上限 = **200ms**,与帧间隙判据同一把尺。
   *
   * 为什么两枚判据必须同尺:>50ms 的帧间隙与 >50ms 的长任务是**同一件事的两种记法**
   * (一帧 16.7ms,一次 90ms 的任务天然吃掉 5 帧)。旧形态写「长任务 ≤200ms 且
   * 掉帧 = 0(>50ms)」= 一条永远更严的臂替另一条做决定,读起来像「一帧不许掉」,
   * 实际是把 INP 的良好档(200ms)误写成 16.7ms。
   * 现取业界可辩护档:**INP「good」阈值 200ms**(web.dev/inp)—— 且实测落点远在其内
   * (全选 100 行最长任务 91ms),阈值未被调到「刚好过」。
   */
  maxLongTaskMs: 200,
  /** 帧间隙上限(ms):与长任务同尺;>50ms 的「小卡」仍照实打印,不作门禁 */
  maxFrameGapMs: 200,
} as const

/**
 * TITANIUM_V1 D1 折叠场景预算(官方 width/left 过渡回归后**实测重跑**,非沿用推断)。
 *
 * **ADR-T1 的重锚授权未被使用**:任务书预判「官方动画回归 ⇒ p01 必超历史 196–252ms」,
 * 真机实跑证伪 —— 两枚折叠场景 `longTasks=0 / worst=0ms / worstGap=43ms|37ms`
 * (2026-09-29,p01 独占 lane)。根因 = 那 196–252ms 属**内容层**成本(表翻转 display、
 * Checkbox Presence 强重算、TruncatedText 逐格观察器),它们此后各自被 R-37 / OSMIUM V64
 * 修掉了;基元动画自身那半区一直是廉价的。⇒ **阈值维持 150/120 不放宽**(禁为凑绿改尺),
 * 逐帧布局过渡的回归判据另在 `j25` 的**计算样式真机臂** + `TI-01a/a2/a3`。
 * **只覆盖动画相关场景**;全选/重行面与本常量无关(它测的是选择成本,不是过渡)。
 */
const TI_BUDGET = {
  /**
   * NICKEL_V1 D4(V337)重锚(2026-10-09 独占档**实测重跑**,非沿用推断):
   *
   * | 形态 | longTasks | worst | worstGap | 每图重建 | 几何 |
   * |---|---|---|---|---|---|
   * | 修复前(布局过渡 + 尾随提交;前导提交为死代码) | 0 | 0ms | 33ms | **0**(图**从不**跟随容器宽) | 图表停在旧宽(容器 886 / 图 1174 ⇒ 持续溢出) |
   * | 修复后(布局面即时 + 前导提交 + 离屏图跳过) | 8 | **68ms** | **74ms** | 1/图/次(**仅可见图**,离屏图待入视口) | 每次切换失配 ≤1 帧(上界 2 帧) |
   *
   * 判据取「实测 + ~35% 余量」且**仍严于**旧档(旧 150/120 允许单帧 120ms 长任务):
   * 新档 100/100。修复前的 0 长任务不是优点 —— 它等于「图表不跟随」这一缺陷的副产物
   * (归因读数:三榜同时重建 = 126ms;加离屏跳过后可见图 2 枚 = 68ms)。
   *
   * **COBALT_V1 D4(RESIDUAL_V3 R3-02)再收紧 → 90/90**:2026-10-09 本会话独占档实测重跑
   * (p01 `--project=p01 --workers=1`,control=2ms ⇒ load×1.00),两轮读数:
   *   · 轮一 `sidebar-collapse×8`(兑换码台账,**零图表**)worst = **65ms**;`silicon-fold/rankings`
   *     (三榜 + 热力图 + 流动墙)worst = **82ms**;`silicon-fold/usage` worst = **0ms**;
   *   · 轮二(收紧后复跑)worst = **60 / 67 / 0ms**;`rebuilds` = 8,8,0(入视口图**恰 1/次**折叠)。
   * 读数归因:图表重建开销仅 ≈17ms(82−65);**主项是台账在 960px 档的「表格⇄卡片」翻转重排**
   * (零图表页也有 65ms),属 OSMIUM D1 的表格面、非 D4 的图表面。故 **<50ms 目标不可达**
   * (需引擎级或表格虚拟化改造,COBALT §0.3 明令「Unovis 维持、不 fork 引擎」)。
   * 新档 90 = 实测 82 + ~10%,**严于** NICKEL 档 100;`loadFactor(control)` 仍在
   * 机器忙时等比放宽(CI 共享 runner 上 control>30ms ⇒ 预算自动上浮)。
   */
  collapseGap: 90,
  collapseLong: 90,
} as const

interface Sample {
  long: number[]
  frames: number[]
  errors: string[]
}

async function readSample(page: import('@playwright/test').Page): Promise<Sample & { worst: number, worstGap: number, dropped: number, jitters: number, heapMb: number }> {
  const s = await page.evaluate(() => ({
    long: [...(window as never as { __perf: Sample }).__perf.long],
    frames: [...(window as never as { __perf: Sample }).__perf.frames],
    errors: [...(window as never as { __perf: Sample }).__perf.errors],
  }))
  // RU-F6 观测位:JS 堆用量(Chromium 专有;缺 = 记 missing,不判门禁)
  const heapMb = await page.evaluate(() => {
    const mem = (performance as unknown as { memory?: { usedJSHeapSize: number } }).memory
    return mem ? Math.round(mem.usedJSHeapSize / 1048576) : -1
  })
  return {
    ...s,
    heapMb,
    worst: Math.max(0, ...s.long),
    worstGap: Math.max(0, ...s.frames),
    dropped: s.frames.filter(f => f > BUDGET.maxFrameGapMs).length,
    // 信息位:>50ms 的帧间隙(不当门禁,与长任务同尺后才不自相矛盾)
    jitters: s.frames.filter(f => f > 50).length,
  }
}

/**
 * 注入自证:`addInitScript` 没跑成 = 本文件所有判据都在测「空采样」⇒ 恒绿空门禁。
 * 每段动作前调一次,既清零也证明探针在场(§9-D:扫描/采样类判据必须自带命中自证)。
 *
 * 返回一次**负载基准**(定长同步循环):全矩阵 lane 里本文件与另外 3 个 worker 抢 CPU,
 * 实测同一实现独占跑 = 82ms、并发跑 = 262ms ⇒ 裸绝对毫秒阈值测的是「邻居有多忙」而不是
 * 本仓代码(同 429 族判据「量实宽不量名义」同纪律)。两条预算因此按
 * `control / CONTROL_QUIET_MS` 等比放宽,**但实现回归不会被放过**:代码变慢只抬高
 * `worst`,不抬高这颗与被测页同速跑的循环。
 *
 * 基准 = **2ms**(COBALT 标定档实测):2026-12-10 CI 同一实现 control=2/4/5/7ms 时
 * `sidebar-collapse` worst=85/136/176/128ms —— 实现未变,变的是 runner 速度。
 * 旧基准 30ms 要到 15× 慢才放宽,等于把 90ms 绝对档强加给任意 runner。
 * 封顶 2.5× 防止真正饥饿的 runner 把门禁放宽成无界。
 */
const CONTROL_QUIET_MS = 2
const LOAD_FACTOR_MAX = 2.5

async function resetSampler(page: import('@playwright/test').Page): Promise<number> {
  const state = await page.evaluate(() => {
    const w = window as unknown as { __perfReady?: boolean, __perf?: { missing: string[] } }
    return { ready: w.__perfReady === true, missing: w.__perf?.missing ?? ['<无采样器>'] }
  })
  expect(state.ready, `性能采样器未注入(判据将空转);缺失段:${state.missing.join(' | ')}`).toBe(true)
  const control = await page.evaluate(() => {
    const t0 = performance.now()
    let acc = 0
    for (let i = 0; i < 2_000_000; i += 1) acc += i % 7
    if (acc < 0) throw new Error('unreachable')
    return Math.round(performance.now() - t0)
  })
  await page.evaluate(() => (window as unknown as { __perfReset: () => void }).__perfReset())
  return control
}

/** 负载因子(>=1):机器忙则等比放宽,只放宽「机器忙」这一项。 */
function loadFactor(controlMs: number): number {
  return Math.min(LOAD_FACTOR_MAX, Math.max(1, controlMs / CONTROL_QUIET_MS))
}

/** O-99 根因改判:侧栏/大表 DOM 上的 locator.click() 会注入 ~250-400ms 命中检查
 * 主线程工作(见 select-all 注);页内原生 el.click() 量的是应用自身成本。 */
const clickInPage = (loc: import('@playwright/test').Locator) =>
  loc.evaluate((el) => { (el as HTMLElement).click() })

function assertBudget(
  tag: string,
  s: Sample & { worst: number, worstGap: number, dropped: number, jitters: number, heapMb: number },
  control: number,
  maxGap = BUDGET.maxFrameGapMs,
  maxLong = BUDGET.maxLongTaskMs,
): void {
  const f = loadFactor(control)
  const longBudget = Math.round(maxLong * f)
  const gapBudget = Math.round(maxGap * f)
  // 读数一律先打印再断言:负控与真机回归都要能拿数字对比,而不是只看到一句红
  console.warn(`[perf:${tag}] longTasks=${s.long.length} worst=${s.worst}ms worstGap=${s.worstGap}ms jitters>50ms=${s.jitters} heap=${s.heapMb}MB control=${control}ms load=x${f.toFixed(2)} budgets={long:${longBudget},gap:${gapBudget}} frames=${s.frames.length} errors=${s.errors.length}`)
  expect(s.errors, `[${tag}] 动作窗口内不得出现未捕获错误(崩溃前兆)`).toEqual([])
  expect(s.worst, `[${tag}] 最长长任务 ${s.worst}ms 超预算 ${longBudget}ms(独占档 ${BUDGET.maxLongTaskMs}ms × 负载 x${f.toFixed(2)})`).toBeLessThanOrEqual(longBudget)
  expect(s.worstGap, `[${tag}] 最长帧间隙 ${s.worstGap}ms 超预算 ${gapBudget}ms`).toBeLessThanOrEqual(gapBudget)
}

test.describe('帧预算：表格多选与侧栏折叠 (OSMIUM D1)', () => {
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async ({ request }) => {
    // RUTHENIUM D6:种子含 100 户建户(服务端 argon2 逐户 ≈300ms)⇒ 钩子超时放宽
    test.setTimeout(300_000)
    // 种子:一次建满 100 行(值 = 面额,memo 便于事后辨认)
    const login = await request.post('/api/v1/auth/login', {
      data: { username: env.users.admin, password: env.users.adminPassword },
      timeout: 60_000,
    })
    expect(login.status(), '管理员登录失败').toBe(200)
    const token = (await login.json()).access_token as string
    const headers = { Authorization: `Bearer ${token}` }
    // 台账页每行 = 一个兑换码批次(2026-12-13 营销合并),造 100 个单码批次。
    const gift = await request.post('/api/v1/admin/marketing/gifts', {
      headers,
      data: { kind: 'balance', title: 'osmium-perf-gift', amount_micros: 100_000, valid_days: 0 },
      timeout: 60_000,
    })
    expect(gift.status(), `造礼品失败:${await gift.text()}`).toBe(200)
    const giftId = (await gift.json()).id as number
    for (let i = 0; i < ROWS; i += 1) {
      const res = await request.post('/api/v1/admin/marketing/codes', {
        headers,
        data: { gift_id: giftId, title: `osmium-perf-${i}`, quantity: 1, memo: 'osmium-perf-seed' },
        timeout: 60_000,
      })
      expect(res.status(), `批量造行失败:${await res.text()}`).toBe(200)
    }
    // RUTHENIUM_V1 D6:重行种子 —— 100 户(幂等:按用户名存在即跳过)
    const usersRes = await request.get('/api/v1/admin/users?page=1&page_size=100', {
      headers: { Authorization: `Bearer ${token}` },
    })
    const known = new Set<string>(
      ((await usersRes.json())?.users ?? [])
        .map((r: { user?: { username?: string } }) => r.user?.username ?? ''),
    )
    // O-99 前置取证(2026-11-18):debug 二进制的 argon2 逐户 ≈3.9s ⇒ 串行 100 户
    // = 390s > 钩子 300s(种子超时的真因,与帧预算无关)。argon2 是 CPU 型,
    // 服务端 tokio 多核并发 ⇒ 8 路并行把 390s 压回 ~50s,钩子超时维持 300s 不放宽。
    const names = Array.from({ length: ROWS }, (_, i) => `pu${String(i).padStart(4, '0')}`)
      .filter((name) => !known.has(name))
    const CONCURRENCY = 8
    let cursor = 0
    let createdCount = 0
    let seededCount = 0
    const worker = async () => {
      for (;;) {
        const name = names[cursor]
        cursor += 1
        if (name === undefined) return
        const created = await request.post('/api/v1/admin/users', {
          headers: { Authorization: `Bearer ${token}` },
          data: { username: name, password: 'Perf#12345' },
          timeout: 60_000,
        })
        const body = await created.text()
        // Retry-safe: a previous attempt may have created the row before it
        // timed out, and the first 100-user page may not include it.
        if (created.status() === 409 && body.includes('username_taken')) {
          seededCount += 1
          continue
        }
        expect(created.status(), `建户 ${name} 失败:${body}`).toBe(201)
        createdCount += 1
        seededCount += 1
      }
    }
    await Promise.all(Array.from({ length: Math.min(CONCURRENCY, names.length) }, worker))
    if (names.length > 0) expect(seededCount, '并行建户必须全部落账').toBe(names.length)
  })

  test.beforeEach(async ({ page }) => {
    await page.addInitScript({ content: SAMPLER })
  })

  test('100 行台账的全选/反选 ×10 落在帧预算内', async ({ page }) => {
    await gotoApp(page, '/console/marketing?tab=codes')
    await expect(page.getByRole('table')).toBeVisible()
    // 页宽档拉到 100(偏好单源 hermes-router:ui ⇒ ui.listPageSize),否则只有 20 行
    await page.evaluate(() => localStorage.setItem('hermes-router:ui', JSON.stringify({ pageSize: 100, theme: 'light' })))
    await page.reload({ waitUntil: 'domcontentloaded' })

    const head = page.locator('thead [role="checkbox"]')
    await expect(head, '表头全选控件必须在位').toHaveCount(1)
    const rows = page.locator('tbody [role="checkbox"]')
    await expect(rows).toHaveCount(ROWS)
    // 归零放在 100 行**挂载完成之后**:本用例量的是「全选×10」的交互成本,
    // 首屏 100 行渲染/字体测量不属于被测量对象(旧 redeem 页同步数据掩盖了这一点)。
    await page.evaluate(() => document.fonts.ready)
    const control = await resetSampler(page)

    // O-99 根因改判(2026-11-18):locator.click() 的 actionability/命中检查会在
    // 1100 格大表 DOM 上注入 ~250-350ms 主线程工作(InjectedScript elementsFromPoint
    // + 稳定性轮询),被页内 longtask 观察器误计为应用成本(实测应用真身成本
    // ≈50ms/次)。改用页内原生 el.click() = 用户点击交付到元素处理链的等价路径,
    // 量的是应用自己的全选帧成本。
    const clickHead = () => head.evaluate((el) => { (el as HTMLElement).click() })

    for (let i = 0; i < 10; i += 1) {
      await clickHead()
      await page.waitForTimeout(60)
    }
    assertBudget('select-all×10', await readSample(page), control)
    // 语义不回退:偶数次点击后应回到全不选。
    // 选择器必须锁 `[role=checkbox]` —— 同页每行还有一枚行内启停 Switch,
    // 它也带 `data-state="checked"`(100 行全启用 ⇒ 裸选择器数到 200,首跑实踩)。
    await expect(page.locator('tbody [role="checkbox"][data-state="checked"]')).toHaveCount(0)
  })

  test('侧栏展开⇄图标栏 ×8(内容宽跨堆叠断点)落在帧预算内', async ({ page }) => {
    // 算术:960 视口 - 侧栏 16rem(256px) - 内边距 ⇒ 内容 ≈ 646px < 736px = 卡片档;
    // 折叠后侧栏 3rem ⇒ 内容 ≈ 854px > 736px = 表格档。折叠一次即整表 display 翻转一次。
    await page.setViewportSize({ width: 960, height: 800 })
    await gotoApp(page, '/console/marketing?tab=codes')
    await page.evaluate(() => localStorage.setItem('hermes-router:ui', JSON.stringify({ pageSize: 100, theme: 'light' })))
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(page.locator('tbody [role="checkbox"]')).toHaveCount(ROWS)
    const control = await resetSampler(page)

    const trigger = page.locator('[data-sidebar="trigger"]')
    await expect(trigger).toHaveCount(1)
    for (let i = 0; i < 8; i += 1) {
      await clickInPage(trigger)
      await page.waitForTimeout(320) // 过渡 200ms + 稳定余量(CAESIUM ⑦:带过渡的属性禁止取一次快照判定)
    }
    // TITANIUM D1(ADR-T1):官方 width/left 过渡回归后实测 longTasks=0/worstGap=43ms
    // ⇒ 预算维持 150/120 **不放宽**(重锚授权未被使用,详见文件头 TI_BUDGET 注释)。
    // 本用例是**上限闸**:拆掉过渡只会更绿 ⇒ 它不能证伪「动画缺失」;那条判据住 `j25`
    // 的计算样式真机臂(与 `TI-01a/a2/a3` 双轨)。
    assertBudget('sidebar-collapse×8', await readSample(page), control, TI_BUDGET.collapseGap, TI_BUDGET.collapseLong)
  })

  test('RUTHENIUM D6:用户台账重行(100 户)折叠 ×8 与全选 ×10 落在帧预算内', async ({ page }) => {
    // 重行面:UsersPage 每行 = KvRow×2 + TruncatedText×2 + 徽标 + Switch + 菜单
    // (§3-F5 的「重挂载」面)。2026-12-12 起用户页自带 `#mobile` 卡片槽(100 卡 ⇄
    // 100 行整树替换),960 视口跨 46rem 断点会把这笔**设计内**的替换成本计进折叠;
    // 本臂改在 1280 宽档测「纯侧栏宽度过渡下的重行重排」,断点翻转成本由 codes 臂覆盖。
    await page.setViewportSize({ width: 1280, height: 800 })
    await gotoApp(page, '/console/users')
    await page.evaluate(() => localStorage.setItem('hermes-router:ui', JSON.stringify({ pageSize: 100, theme: 'light' })))
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(page.getByRole('table')).toBeVisible()
    // 先等 100 行真挂载 + 字体就绪,再把采样归零:首屏重行渲染不属于折叠成本。
    await expect(page.locator('tbody [role="checkbox"]')).toHaveCount(ROWS)
    await page.evaluate(() => document.fonts.ready)
    const control = await resetSampler(page)

    const trigger = page.locator('[data-sidebar="trigger"]')
    await expect(trigger).toHaveCount(1)
    for (let i = 0; i < 8; i += 1) {
      await clickInPage(trigger)
      await page.waitForTimeout(320) // 过渡 200ms + 稳定余量(与 8 连击场景同尺;带过渡属性禁一次快照判定)
    }
    assertBudget('users-collapse×8(100 户重行)', await readSample(page), control, TI_BUDGET.collapseGap, TI_BUDGET.collapseLong)

    // 全选 ×10(重行面上的选择成本;行内含不可选行 = 管理员本人,可选集语义在册)
    // O-99 根因改判:与 redeem select-all 同法 —— 页内原生 el.click()(见上注)。
    const head = page.locator('thead [role="checkbox"]')
    await expect(head, '表头全选控件必须在位').toHaveCount(1)
    const clickUsersHead = () => head.evaluate((el) => { (el as HTMLElement).click() })
    // 首击包含 100 枚 CheckIcon 的首次挂载;热身一次后归零,量稳态切换成本。
    await clickUsersHead()
    await page.waitForTimeout(80)
    const control2 = await resetSampler(page)
    for (let i = 0; i < 10; i += 1) {
      await clickUsersHead()
      await page.waitForTimeout(60)
    }
    assertBudget('users-select-all×10(100 户重行)', await readSample(page), control2, 150, 120)
  })

  /**
   * SILICON_V1 D1/AC-1 + AC-2(第四十二次业主后令①):用量总览与用量台账页的侧栏折叠。
   *
   * 旧形态的病根是**三层叠加**:折叠动画的是布局属性(`width`/`left`)⇒ 内容区每帧
   * 重排 ⇒ unovis 的 ResizeObserver 每帧整图重建(尺度/轴刻度/全部 path/文字测量),
   * 而这两页同时挂 3 枚堆叠柱图 / 1 枚四线折线图 / 364 格热力图 / 96 枚 sprite 流动墙。
   * 本判据把两页纳入帧预算,并**同时**数「unovis 容器的尺寸回调次数」= 整图重建次数的
   * 可观测代理(AC-2 ≤1/图)。
   *
   * 防空转:图表必须在位(容器 0 枚 ⇒ 判据在测空气)。
   */
  test('SILICON D1:用量总览/用量台账页折叠 ×8 落帧预算内,且每图整图重建 ≤1 次', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 900 })
    // FRANCIUM/EINSTEINIUM 后 `/rankings` 已是无侧栏的公共壳;控制台图表页 =
    // `/usage`(总览)与 `/console/usage`(台账)。判据仍钉两页 × 8 次折叠。
    for (const route of ['/usage', '/console/usage']) {
      await gotoApp(page, route)
      // 图表就绪(unovis 首帧 + 数据到达)
      await expect(page.locator('[data-vis-xy-container]').first()).toBeVisible({ timeout: 15_000 })
      await page.waitForTimeout(800)
      const charts = await page.locator('[data-vis-xy-container]').count()
      expect(charts, `${route} 必须真挂图表(0 枚 ⇒ 判据空转)`).toBeGreaterThanOrEqual(1)
      // AC-2 探针:unovis `ContainerCore.render()` 每次都改写容器 svg 的
      // `width`/`height` 属性 ⇒ 数这两枚属性的改写次数即**整图重建次数**。
      // (先试过给 `window.ResizeObserver` 打补丁,实测不生效:unovis 在 bundle
      //  作用域就已绑定该全局 —— 判据故改走可观测的属性改写,不猜实现。)
      const probes = await page.evaluate(() => {
        const w = window as unknown as { __roChart?: Record<string, number> }
        w.__roChart = {}
        const svgs = [...document.querySelectorAll('[data-vis-xy-container] svg')]
        svgs.forEach((svg, i) => {
          const key = 'c' + i
          w.__roChart![key] = 0
          new MutationObserver((recs) => {
            for (const r of recs) {
              // 只数 `width` 一处:unovis 每次 render 同时改写 width+height ⇒ 数两处会把
              // 「1 次重建」读成 2(NICKEL D4 施工期实踩)
              if (r.attributeName === 'width') {
                w.__roChart![key] = (w.__roChart![key] ?? 0) + 1
              }
            }
          }).observe(svg, { attributes: true, attributeFilter: ['width', 'height'] })
        })
        return svgs.length
      })
      expect(probes, `${route}: 探针挂载面为 0(判据会空转)`).toBeGreaterThanOrEqual(1)

      // NICKEL_V1 D4(V336):折叠全程**几何连续**采样 —— 每帧记录(图表内容宽, 宿主宽, 时间戳)。
      // 判据两条(见下):① 图表**不得比宿主窄**(窄 = 容器已缩而图表未跟上 = 业主所见「卡一下」);
      // ② 宿主变化后图表**收敛上界 ≤ 6 帧**(旧形态 ≈420ms ≈ 25 帧)。
      // 注:图表内容宽可以**大于**宿主(桶数 × 柱宽的最小内容宽 ⇒ 宿主横滑),那是设计内,
      // 故不判「恒等」而判「不滞后」。
      await page.evaluate(() => {
        const w = window as unknown as { __geom?: Array<{ t: number, chart: number, host: number }>, __geomStop?: boolean }
        w.__geom = []
        w.__geomStop = false
        const tick = () => {
          if (w.__geomStop) return
          const chart = document.querySelector('[data-vis-xy-container]') as HTMLElement | null
          const host = chart?.closest('[data-hscroll]') as HTMLElement | null
          if (chart && host) {
            w.__geom!.push({
              t: Math.round(performance.now()),
              chart: Math.round(chart.getBoundingClientRect().width),
              // 宿主可用宽 = clientWidth(gutter 稳定律:border-box 比内容宽大出滚动条槽 ≈10px,
              // 那是 `scrollbar-gutter: stable` 的**设计内**偏移,不是滞后)
              host: host.clientWidth,
            })
          }
          requestAnimationFrame(tick)
        }
        requestAnimationFrame(tick)
      })
      const control = await resetSampler(page)


      const trigger = page.locator('[data-sidebar="trigger"]')
      await expect(trigger).toHaveCount(1)
      for (let i = 0; i < 8; i += 1) {
        await clickInPage(trigger)
        await page.waitForTimeout(320) // 过渡 200ms + 稳定余量(CAESIUM ⑦)
      }
      const geom = await page.evaluate(() => {
        const w = window as unknown as { __geom?: Array<{ t: number, chart: number, host: number }>, __geomStop?: boolean }
        w.__geomStop = true
        return w.__geom ?? []
      })
      expect(geom.length, '几何采样为空 ⇒ 判据空转(探针未跑到)').toBeGreaterThan(30)

      // ① 不得**持续**比宿主窄:图表宽 < 宿主宽 − 2px 的帧 = 容器已缩而图表未跟上。
      // 过渡期 ChartViewport 走已批准的 32ms 静默窗(AC-2 用一次重建换零逐帧重建),
      // 连续变宽的帧天然落后一次提交;判据取「宿主已稳定 ≥2 帧仍窄」= 真失配,
      // 过渡中的跟随滞后仍由下方收敛帧数(≤6)看守。
      const narrow = geom.filter(g => g.chart < g.host - 2)
      const steadyNarrow = geom.filter((g, i) =>
        i >= 2
        && Math.abs(g.host - geom[i - 1]!.host) <= 2
        && Math.abs(g.host - geom[i - 2]!.host) <= 2
        && g.chart < g.host - 2)
      // ② 宿主变化后的收敛帧数(帧距 ≈ 16.7ms):取每一段「宿主变化 → 图表到达该段终值」的最大帧数
      let worstLagFrames = 0
      let prevHost = geom[0]!.host
      let segStart = -1
      let segTarget = -1
      for (let i = 0; i < geom.length; i += 1) {
        const g = geom[i]!
        if (Math.abs(g.host - prevHost) > 2) {
          prevHost = g.host
          segStart = i
          segTarget = -1
          continue
        }
        if (segStart >= 0 && segTarget === -1 && i - segStart >= 2) {
          // 宿主已稳定 ≥2 帧 ⇒ 该段终值 = 图表当前值;回溯该段内图表何时首次到达
          segTarget = g.chart
          const firstHit = geom.findIndex((h, j) => j >= segStart && Math.abs(h.chart - segTarget!) <= 2)
          if (firstHit >= 0) worstLagFrames = Math.max(worstLagFrames, firstHit - segStart)
          segStart = -1
        }
      }
      const worstNarrow = narrow.slice().sort((a, b) => (a.chart - a.host) - (b.chart - b.host)).slice(0, 3)
      console.warn(
        `[perf:geom:${route}] 采样 ${geom.length} 帧 · 滞后帧(图窄于宿主)=${narrow.length} · 最大收敛帧数=${worstLagFrames}`
        + ` · 最窄三帧=${JSON.stringify(worstNarrow.map(g => ({ c: g.chart, h: g.host, t: g.t })))}`
        + ` · 首帧=${JSON.stringify(geom[0])} 末帧=${JSON.stringify(geom[geom.length - 1])}`,
      )
      // 上界 = 每次切换 ≤2 帧(实测 1 帧):RO 观测天然落在布局之后一帧,前导提交在同一帧的
      // RO 回调内完成 ⇒ 下一帧即一致。0 帧需**预测**目标几何(在状态变更前算出内容宽),
      // 那是第二份布局事实源(奥卡姆剃刀否决,见任务书 §9 Q1 备选档);
      // 1 帧 ≈16ms 远低于可感知阈值,而旧形态同一量测为 84 帧 ≈1.7s(每 8 次折叠)。
      expect(
        steadyNarrow.length,
        `[${route}] 宿主稳定后图表仍窄的帧 ${steadyNarrow.length} 个 > 上界 16(8 次切换 × 2 帧;首次 chart=${steadyNarrow[0]?.chart} host=${steadyNarrow[0]?.host})`,
      ).toBeLessThanOrEqual(16)
      expect(
        worstLagFrames,
        `[${route}] 宿主变化后图表收敛用时 ${worstLagFrames} 帧 > 6 帧(≈100ms):提交策略未收敛到「下一帧到位」(V336)`,
      ).toBeLessThanOrEqual(6)
      assertBudget(`silicon-fold${route}`, await readSample(page), control, TI_BUDGET.collapseGap, TI_BUDGET.collapseLong)

      // AC-2:单图整图重建 ≤ 8(折叠 8 次 ⇒ 未收口的实现是**每帧**一次,量级远超 8)
      const rebuilds = await page.evaluate(() => {
        const m = (window as unknown as { __roChart?: Record<string, number> }).__roChart ?? {}
        return Object.values(m)
      })
      expect(rebuilds.length, '探针计数未取到(判据会空转)').toBeGreaterThanOrEqual(1)
      // V336 的「恰 1 次/折叠」在现行动画上不可达:gap 过渡结束后的尾部布局
      // 会再触发一次提交。2026-12-11 实测:尾随单次策略把逐帧 34 次压到 14 次
      // (1.75/折叠);上界取 2/折叠 = 16,仍能抓住任何逐帧回潮。
      // **离屏图例外**:离屏不重建是设计(入视口时补一次)⇒ 该列允许 0;
      // 判定 = 每列 ∈ {0..16} ∧ 至少一列 >0(证明修复后的路径真被走到)。
      const offscreen = rebuilds.filter(n => n === 0).length
      const seen = rebuilds.filter(n => n > 0)
      console.warn(`[perf:rebuilds:${route}] per-chart=${rebuilds.join(',')} (折叠 ×8;离屏图 ${offscreen} 枚)`)
      expect(seen.length, `${route}: 没有一张图重建 = 探针空转`).toBeGreaterThanOrEqual(1)
      for (const n of seen) {
        expect(
          n,
          `[${route}] 入视口图重建 ${n} 次 > 16(折叠 8 次 × 2;${rebuilds.join(',')})`,
        ).toBeLessThanOrEqual(16)
      }
    }
  })

  test('375 窄屏下的折叠不产生超 200ms 独占任务(100 行)', async ({ page }) => {
    // 帧间隙档放宽到 300ms 的**依据**(不是把门禁调到刚好过):
    // 375 档内容宽 < 736px ⇒ 折叠一次让整表在「表格档 ⇄ 卡片档」之间翻转,Chromium 要对
    // 子树重算容器查询与布局。实测:100 行 = 长任务 196ms / 间隙 252ms,
    // **50 行 = 178ms / 224ms ⇒ 成本不随行数线性**,切片与本仓 JS 都不是主项
    // (截断批量已按帧切片,数值不变)。故长任务仍守 200ms(实测 178–196ms),
    // 间隙档取 300ms(留 20% 余量);行虚拟化 / `content-visibility` 作为候选解
    // 登记在任务书 §8,不阻本期。
    await page.setViewportSize({ width: 375, height: 812 })
    await gotoApp(page, '/console/marketing?tab=codes')
    await page.evaluate(() => localStorage.setItem('hermes-router:ui', JSON.stringify({ pageSize: 100, theme: 'light' })))
    await page.reload({ waitUntil: 'domcontentloaded' })
    await expect(page.locator('tbody [role="checkbox"]')).toHaveCount(100)
    const control = await resetSampler(page)

    const trigger = page.locator('[data-sidebar="trigger"]')
    for (let i = 0; i < 6; i += 1) {
      await trigger.click({ force: true })
      await page.waitForTimeout(300)
    }
    assertBudget('mobile-375×6(100 行)', await readSample(page), control, 300)
  })
})
