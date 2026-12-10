import { expect, test, type ElementHandle, type Page } from '@playwright/test'
import { gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * STRATUM_V1 D1 / 业主要求①:「调出对话框再关闭后,界面会自己纵向滑动」。
 *
 * 根因(源码级):reka `DialogContentModal` 关闭时以**裸 `focus()`** 把焦点还给
 * 打开前元素(无 `preventScroll`,而其自身 `FocusScope` 的既定约定是防滚)⇒ 目标元素
 * 在视口外时文档被滚过去。修复位 = `lib/utils.ts::useNoScrollFocusRestore`,
 * 由 `ui/dialog`、`ui/alert-dialog`、`ui/sheet` 三枚模态 wrapper 接线。
 *
 * 判据 = 业主可见结果:对话框开→关,滚动位置**逐字不变**,且焦点回到触发元素
 * (a11y 不降级)。Dialog(/keys 创建密钥弹层;RHODIUM D6 后「回看弹层」整链退役)
 * 与 useConfirm 的 AlertDialog(删除确认)两条面各一例 —— 后者无 `DialogTrigger`,
 * 归还目标是「最后聚焦元素」,旧形态跳移最明显。滚动前置条件本身用断言钉住:
 * 页面不够高 = 用例失败(禁伪绿)。
 *
 * ⚠ **CAESIUM_V1 D8(业主要求⑧ · 不变量 V50)载体改判**:框架化后文档本身不再滚
 * (AppShell 持 `h-svh overflow-hidden`,`main` 不再滚)⇒ 滚动宿主 = `#app-scroll`。
 * 本用例若仍读 `window.scrollY`,该值恒 0 ⇒ 前置条件红(症状 = 「页面不够高」,
 * 实质 = 门禁还指着已经不存在的那条腿)。**判据跟着载体走,不跟着改**是本站纪律:
 * 反控(撤掉防滚补丁)在 `#app-scroll` 上同样跳移,已实测。
 */

const VIEWPORT = { width: 1280, height: 240 }

/** 造出可滚动的长列表(密钥数越多页越高;配额上限 10 枚足够撑过 600px 视口)。 */
async function seedKeys(page: import('@playwright/test').Page, n: number) {
  for (let i = 0; i < n; i++) {
    await page.getByTestId('keys-create').click()
    await page.locator('#key-name').fill(`f01-key-${i}`)
    await page.getByTestId('keys-create-submit').click()
    // IRIDIUM D13:创建态弹层标题自 `密钥详情` 拆出为 `密钥已创建`(一键两义消除)
    const reveal = page.getByRole('dialog').filter({ hasText: '密钥已创建' })
    await expect(reveal).toBeVisible()
    await reveal.getByRole('button', { name: '确认' }).click()
    await expect(reveal).toBeHidden()
  }
}

/** 滚动位 = 框架内唯一滚动宿主的偏移(V50 起 `window.scrollY` 恒 0,不可用作判据)。 */
const scrollPos = (page: import('@playwright/test').Page) =>
  page.evaluate(() => document.getElementById('app-scroll')?.scrollTop ?? -1)

/**
 * 滚动前置条件 = **滚到宿主量程上界**,不写固定像素。
 *
 * CAESIUM D13 把 `/keys` 的「接入方式」卡收敛成一行 Base URL(旧形态有逐线路行 +
 * Tabs + curl 样例,高约 400px)⇒ 页面净高缩水,原先写死的 `scrollTo(320)` 不再可达,
 * 前置条件报「宿主不够高 = 判据不可证(伪绿)」(实测本轮即此)。固定值把「页面内容多少」
 * 冒充成「产品能不能滚」是错的形态;改为动态求 max,并**把量程本身作为断言**(量不到
 * 就红,不静默降级)。视口同时压到 480 高,让少数几行密钥也确有可滚量程。
 */
const scrollToMax = (page: import('@playwright/test').Page) =>
  page.evaluate(() => {
    const el = document.getElementById('app-scroll')
    if (!el) return -1
    el.scrollTop = el.scrollHeight
    return Math.round(el.scrollTop)
  })

test.describe('f01 模态关闭不得滚页 (STRATUM D1)', () => {
  test.use({ viewport: VIEWPORT })

  /**
   * 基准点必须取在**弹层已可见之后**:Playwright 在 `click()` 前会把目标滚进视口,
   * 把它当「开框前」位置 = 拿测试驱动器的动作冒充产品缺陷。判据口径 = 业主所见
   * 「开框→关框,页面自己动了没有」。
   *
   * ⚠ **本域负控逼出的两条判据缺陷(旧写法在新载体上空转)**
   *  ① V50 之前滚动宿主 = 文档,撤掉防滚补丁实测 `127 → 0` 当场红;载体迁到 `#app-scroll`
   *     后,首版迁移写法是「先滚到 max → 再点触发行 → 开框 → 关框 → 比位」,而 Playwright 的
   *     `click()` 会把触发行**滚回视口内** ⇒ 关框时归位本来就不需要滚动 ⇒ 把防滚补丁撤掉后
   *     两条例程**仍然全绿**(实测 2 passed = 假绿门禁)。现补一道必要前置:**开框之后**再把
   *     宿主滚走,并显式自证「此刻触发元素确实在视口外」;自证不成立即红,不静默降级。
   *  ② 自证必须**两端都试**(先试滚到底再试滚到顶):猜方向会把「元素已贴近滚动边界」
   *     判成永远不可证(实测末行滚到底位移 0 ⇒ 仍在窗内)。
   *  ③ 弹层开着时背景被 `aria-hidden` ⇒ **`getByRole` 采不到触发元素**(实测超时),
   *     故归位目标必须在**开框前**取成 `ElementHandle`,之后只用量这个句柄。
   */
  const scrollAwayFrom = async (page: Page, handle: ElementHandle) => {
    const moved = await handle.evaluate((el: HTMLElement) => {
      const host = document.getElementById('app-scroll')
      if (!host) return { ok: false, reason: '宿主缺失' }
      const isOut = (rect: DOMRect, box: DOMRect) => rect.bottom < box.top || rect.top > box.bottom
      const h0 = host.getBoundingClientRect()
      let off = false
      for (const target of [host.scrollHeight, 0]) {
        host.scrollTop = target
        if (isOut(el.getBoundingClientRect(), host.getBoundingClientRect())) { off = true; break }
      }
      const r2 = el.getBoundingClientRect()
      const h2 = host.getBoundingClientRect()
      return {
        ok: off,
        reason: off
          ? ''
          : `两端都试过仍在视口内(${Math.round(r2.top)}..${Math.round(r2.bottom)} vs 窗 ${Math.round(h2.top)}..${Math.round(h2.bottom)},原窗高 ${Math.round(h0.height)})`,
      }
    })
    expect(moved.ok, `前置不成立:${moved.reason} ⇒ 判据不可证(伪绿)`).toBe(true)
    return scrollPos(page)
  }

  test('Dialog:创建密钥弹层开→Esc 关,滚动位置不变', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/keys')
    await seedKeys(page, 8)

    expect(await scrollToMax(page), '宿主可滚量程不足 = 判据不可证(伪绿)')
      .toBeGreaterThan(100)

    // 触发点在页首:滚到底后它必然被推出上边界 ⇒ 「归位要不要滚」这一判据可证
    // (RHODIUM D6 后 /keys 不再有「回看弹层」⇒ 换成本页仍在册的另一枚模态宿主)
    const trigger = page.getByTestId('keys-create')
    const triggerHandle = await trigger.elementHandle()
    expect(triggerHandle, '触发元素句柄缺失(弹层开后就再也采不到它)').not.toBeNull()
    await trigger.click()
    const dialog = page.getByRole('dialog')
    await expect(dialog).toBeVisible()
    const before = await scrollAwayFrom(page, triggerHandle!)
    await page.keyboard.press('Escape')
    await expect(dialog).toBeHidden()

    expect(await scrollPos(page), '关闭 Dialog 后宿主被滚走').toBe(before)
    // 焦点仍归还到触发元素(reka 的归还语义不得因防滚修复而丢失)
    expect(await triggerHandle!.evaluate((el) => document.activeElement === el),
      '关闭后焦点未归还触发元素').toBe(true)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('AlertDialog:删除确认开→取消,滚动位置不变', async ({ page }) => {
    await gotoApp(page, '/keys')
    const row = page.locator('tr', { hasText: 'f01-key-' }).first()
    // WO-120 令⑤:密钥行动作收进「更多」图标菜单(触发器锚 row-more)
    await row.locator('[data-testid^="row-more"]').waitFor()
    // 滚动参照必须是宿主内元素：菜单项/确认按钮 teleport 到 body，滚 #app-scroll 不会移动它。
    const rowHandle = await row.elementHandle()
    expect(rowHandle, '行句柄缺失').not.toBeNull()

    expect(await scrollToMax(page), '宿主可滚量程不足 = 判据不可证(伪绿)')
      .toBeGreaterThan(100)

    await row.locator('[data-testid^="row-more"]').click()
    const del = page.locator('[data-action="delete"]')
    // 句柄必须在**开框前**取:确认框一开,背景内容即 `aria-hidden` ⇒ 按角色再也采不到它
    const delHandle = await del.elementHandle()
    expect(delHandle, '触发元素句柄缺失').not.toBeNull()
    await del.click()
    const confirm = page.getByRole('alertdialog')
    await expect(confirm).toBeVisible()
    const before = await scrollAwayFrom(page, rowHandle!)
    await confirm.getByRole('button', { name: '取消' }).click()
    await expect(confirm).toBeHidden()

    expect(await scrollPos(page), '关闭确认框后宿主被滚走').toBe(before)
    // 菜单项卸载后焦点归还其触发器(「更多」按钮),而不是消失到 body；还原可能跨动画帧。
    await expect.poll(
      () => page.evaluate(() => document.activeElement?.getAttribute('data-testid') ?? ''),
      { message: '关闭确认框后焦点未归还 row-more', timeout: 2_000 },
    ).toContain('row-more')
  })
})
