import { test, expect } from '@playwright/test'
import { env, gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J13 用户信息页(admin)。
 * 断言:管理员视图四分区(身份 / 第三方登录 / 近 30 天用量 /
 * 登录与安全事件)全渲染 + UUID 复制钮存在 + **钱包分区零残留**。
 * 只读页零写操作,全程零控制台错误。
 */
test.describe('J13 用户信息页', () => {
  test('管理员视图四分区(钱包分区移除) + 用户 UUID 复制钮', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, `/user/${env.ids.alice}`)

    await expect(page.getByText('身份信息', { exact: true })).toBeVisible()
    // FERRUM_V1 D5 建;**UNTRITRIUM 批2(令⑧)改判**:个人资料页钱包卡整卡移除
    // —— 余额/流水唯一住址 = 钱包页。判据面收窄到**内容区**(断的是分区,非侧栏导航)。
    await expect(page.locator('#main-content').getByText('钱包', { exact: true })).toHaveCount(0)
    // 业主令③:余额以身份卡参数行呈现(不新开板块)。
    await expect(page.locator('#main-content').getByText('余额', { exact: true })).toBeVisible()
    // CLARITY_V1 D6(业主要求④):该段自「第三方与密钥」更名为「第三方登录」
    // (标题单源 `oauth.thirdPartyTitle`,四语同词),且不再与密钥计数共用一卡。
    // LANTHANUM D13 判据收窄:SEABORGIUM D2 表格化后 StackTable 携 sr-only caption
    // 同词副本 ⇒ getByText 命中双元素(strict violation,存量漂移非本批回归);
    // 判据落卡题载体(data-slot="card-title"),与上方钱包行同款内容域收窄。
    await expect(page.locator('#main-content [data-slot="card-title"]').filter({ hasText: '第三方登录' })).toBeVisible()
    await expect(page.getByText('近 30 天用量', { exact: true })).toBeVisible()
    await expect(page.getByText('登录与安全事件', { exact: true })).toBeVisible()
    // HORIZON_V1 D4(V-4/NM-15):业主点名「有 ID 的地方必须是 UUID」——
    // 标签由旧「唯一 ID」正名为 UUID;**IRIDIUM D7(要求⑦)**再去掉冗余限定词
    // (宿主 = 用户信息页 / 身份信息分区,「用户」二字由页面本身供给)。
    await expect(page.getByRole('button', { name: 'UUID' })).toBeVisible()

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
