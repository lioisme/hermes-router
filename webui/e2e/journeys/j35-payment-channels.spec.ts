import { expect, test, type Page } from '@playwright/test'
import { adminApi, adminToken, collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * J35 支付通道 CRUD + 始终可删(YTTERBIUM_V1 D7 = AC-14/AC-15)。
 *
 * 判据(任务书 §D7):
 *  · 令⑦「通道列表的功能收进菜单按钮」= 通道行操作与订单行操作均为
 *    **DropdownMenu**(旧形态 4 枚并列 ghost 图标钮退役);
 *  · 令⑦「支付通道始终支持被删除」= DELETE 恒 200(**无历史单 → 物理删,
 *    `archived:false`**;有历史单 → 软删归档,`archived:true`,行仍在但列表
 *    不可见)。历史单分支的库级断言在 Rust 集成测试
 *    (`delete_provider_always_succeeds_with_soft_delete_fallback`)已锁死,
 *    本 journey 验**界面链路 + 无历史单物理删**的端到端形态。
 *  · 弹层删除项为 destructive;删除后行从列表消失。
 */
test.describe.serial('J35 支付通道 CRUD + 始终可删(admin;AC-14/AC-15)', () => {
  /** 打开支付治理台「通道」Tab(路由 query 直落)。 */
  async function openProviders(page: Page): Promise<void> {
    await gotoApp(page, '/console/payments')
    await page.getByTestId('payment-tab-providers').click()
  }

  test('令⑦ 菜单化:通道行操作 = DropdownMenu(无并列图标钮)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const api = adminApi(page, token)

    // 先经 API 建一枚通道(形态确定性;UI 建单链路在 j27 已覆盖)
    const created = await api.post('/api/v1/admin/payment-providers', {
      kind: 'epay',
      name: `j35-chan-${Date.now()}`,
      api_base_url: 'https://psp.example',
      pid: '1001',
      secret: 'j35-secret-value',
    })
    expect([200, 201], `建通道: ${created.status()}`).toContain(created.status())
    const provider = (await created.json() as { provider: { id: number, name: string } }).provider

    await openProviders(page)
    const row = page.getByTestId('payment-provider-row').filter({ hasText: provider.name })
    await expect(row, '新建通道须在列表').toBeVisible()
    // 行操作 = 菜单按钮(aria-label = 通用「操作」),不是 4 枚并列图标钮
    const menuTrigger = row.getByRole('button', { name: '操作' })
    await expect(menuTrigger, '通道行操作须为菜单按钮(令⑦)').toBeVisible()
    await menuTrigger.click()
    // 菜单四项:编辑 / 查看 / 探测 / 删除(删除为 destructive 项)
    await expect(page.getByRole('menuitem', { name: '编辑' })).toBeVisible()
    await expect(page.getByRole('menuitem', { name: '删除' })).toBeVisible()
    // ASTATINE_V1 D4（令④）：编辑态 secret 打开即回填原文，不再「留空 = 保留」。
    await page.getByRole('menuitem', { name: '编辑' }).click()
    const editDialog = page.getByRole('dialog')
    await expect(editDialog.locator('#payment-secret')).toHaveValue('j35-secret-value')
    await page.keyboard.press('Escape')

    // 收尾:清掉本轮通道(不污染后续跑;DELETE 恒可用 = 令⑦ 本体)
    const del = await api.delete(`/api/v1/admin/payment-providers/${provider.id}`)
    expect(del.status(), '无历史单通道删除恒 200(令⑦)').toBe(200)
    const body = await del.json() as { ok: boolean, archived: boolean }
    expect(body.ok).toBe(true)
    expect(body.archived, '无历史单 ⇒ 物理删').toBe(false)
    expect(errors, `控制台报错:${errors.join('\n')}`).toEqual([])
  })

  test('令⑦ 始终可删:DELETE 恒 200 且行从列表消失(无历史单物理删)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const api = adminApi(page, token)

    const created = await api.post('/api/v1/admin/payment-providers', {
      kind: 'epay',
      name: `j35-del-${Date.now()}`,
      api_base_url: 'https://psp.example',
      pid: '1002',
      secret: 'j35-secret-value',
    })
    const provider = (await created.json() as { provider: { id: number, name: string } }).provider

    await openProviders(page)
    await expect(page.getByTestId('payment-provider-row').filter({ hasText: provider.name })).toBeVisible()

    // 经 UI 删除(菜单 → 删除 → 确认弹窗)
    const row = page.getByTestId('payment-provider-row').filter({ hasText: provider.name })
    await row.getByRole('button', { name: '操作' }).click()
    await page.getByRole('menuitem', { name: '删除' }).click()
    // 确认弹窗:确认按钮 = 「确认」(页面 ask() 未传 confirmText ⇒ 回落 common.confirm)
    const dialog = page.getByRole('alertdialog')
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: '确认' }).click()

    // 行从列表消失(软删/物理删在列表口径上一致:归档行默认过滤)
    await expect(page.getByTestId('payment-provider-row').filter({ hasText: provider.name }))
      .toHaveCount(0, { timeout: 10_000 })
    // 服务端确认:行已不在管理列表
    const list = await api.get('/api/v1/admin/payment-providers')
    const providers = (await list.json() as { providers: Array<{ id: number }> }).providers
    expect(providers.some(p => p.id === provider.id), '删除后通道不得在管理列表').toBe(false)
    expect(errors, `控制台报错:${errors.join('\n')}`).toEqual([])
  })

  test('令⑦ 订单台账行操作同为菜单(风格不分叉)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/console/payments')
    await page.getByTestId('payment-tab-orders').click()
    // 订单台账存在行操作菜单触发器(无订单时空态;有订单时逐行菜单)
    const rows = page.getByTestId('payment-order-row')
    const n = await rows.count()
    if (n > 0) {
      await expect(rows.first().getByRole('button', { name: '操作' })).toBeVisible()
    }
    expect(errors, `控制台报错:${errors.join('\n')}`).toEqual([])
  })
})
