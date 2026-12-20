import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, gotoApp, loginAs, publicConfig, waitMailCode } from '../fixtures/helpers'

/**
 * Registration may be two-step while j02 holds `email_verification_enabled`
 * true (cross-file parallel settings). Finish the OTP step when it appears so
 * invite journeys do not depend on j02's timing.
 */
async function completeEmailVerification(page: import('@playwright/test').Page, email: string): Promise<void> {
  const otp = page.locator('[data-input-otp]')
  if (!await otp.isVisible({ timeout: 1_500 }).catch(() => false)) return
  const code = await waitMailCode(page, email)
  await otp.fill(code)
  await page.getByTestId('register-verify-submit').click()
}

/**
 * RUTHENIUM_V1 D12(业主要求⑨「专业的邀请机制」)· admin lane(可切匿名)。
 *
 * ① 管理台生成一枚邀请码(明码一次性弹层;总闸默认关 ⇒ 先开闸);
 * ② 清空浏览器态后以**匿名**身份走 ?invite= 链接注册 → 201 成功;
 * ③ 用户面 /v1/invites 个人码惰性铸造(幂等性由 rust 契约测试钉,此处验界面形态);
 * ④ 全程零控制台错误。
 */

test.describe('J26 邀请机制', () => {
  /**
   * VANADIUM_V1 D4 + D5(第二十一次后令③④):
   * 码的唯一来源 = 用户个人码(管理端零铸码权);分享链接 = 纯路径 `/invite/<码>`。
   * 旧形态「管理台生成码 → ?invite= 注册」两条腿都不复存在,本例即其反证:
   * 管理端 `/console/invites` 只可能落到关系台账,页内零邀请码。
   */
  test('个人码 → 纯路径链接 → 匿名注册 → 关系台账可见', async ({ page }) => {
    test.setTimeout(120_000)
    const errors = collectConsoleErrors(page)

    // ① 开总闸(管理台设置面)
    await gotoApp(page, '/console/settings/identity')
    const gate = page.getByRole('switch', { name: '邀请机制', exact: true })
    await expect(gate).toBeVisible()
    if (await gate.getAttribute('aria-checked') !== 'true') await gate.click()
    // 开关写是异步的（点击返回 ≠ PUT 落库）：轮询公开配置，避免全量并行下
    // 「刚点完立刻 GET」读到旧值。判据不变：最终必须为 true。
    await expect.poll(
      async () => (await publicConfig(page)).invite_enabled,
      { message: '开闸后匿名面必须可见(四端对等)', timeout: 10_000 },
    ).toBe(true)

    // ② 管理员本人的个人码 = 唯一码源
    await gotoApp(page, '/invites')
    const link = page.getByTestId('invite-link')
    await expect(link).toBeVisible()
    // 值就坐在那一行 InputGroup 里(V106:值与复制钮同组)⇒ 读行内文本即可,不再猜载体
    const href = (await link.innerText()).trim()
    expect(href, `分享链接必须是纯路径形态: ${href}`).toMatch(/\/invite\/[A-Za-z0-9-]+$/)
    const code = href.match(/\/invite\/([A-Za-z0-9-]+)/)![1]!
    // FULLVALIDATION_V1 D6 改指:邀请码长度由 **5 字符** 为准 —— 权威判据在
    // `rust/foundation/invite/src/lib.rs`(INVITE_CODE_LEN,且该文件单测逐字断言
    // 「新生成邀请码必须 5 字符」);旧判据写 20 是换代前的长度,已陈旧。
    expect(code.replace(/-/g, '').length, '码形 = 5 符 Crockford(权威 = invite::INVITE_CODE_LEN)').toBe(5)

    // ③ 匿名走路径链接注册:预填 = 链接携带值
    await page.evaluate(() => { localStorage.clear(); sessionStorage.clear() })
    await page.context().clearCookies()
    await page.goto(`${env.base}/invite/${encodeURIComponent(code)}`)
    await expect(page.locator('#reg-username')).toBeVisible()
    const tag = Date.now().toString(36).slice(-6)
    const inviteUser = `i${tag}`
    const inviteEmail = `${inviteUser}@example.com`
    await page.locator('#reg-username').fill(inviteUser)
    await page.locator('#reg-email').fill(inviteEmail)
    await page.locator('#reg-password').fill('Passw0rd123')
    await page.locator('#reg-confirm').fill('Passw0rd123')
    await expect(page.locator('#reg-invite')).toHaveValue(code)
    await page.getByRole('button', { name: /创建|注册/ }).first().click()
    await completeEmailVerification(page, inviteEmail)
    // 注册写库 + 自动登录 + 首帧;满载矩阵下 15s 会误杀(实测 28s)。
    await expect(page).toHaveURL(/\/usage$/, { timeout: 30_000 })

    // ④ 管理台只剩**只读台账**(V114):旧路径落台账、零铸码入口、关系行可寻
    // 台账属管理员面:注册完的 j26inv 是普通用户 ⇒ 必须以管理员身份回访旧书签
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/invites')
    // RUBIDIUM D1:邀请关系收编用户管理宿主(/console/users/invites);
    // 旧书签 /console/invites 与 /console/invite-relations 双双 redirect 至该落点。
    // BROMINE_V1 D8：invites 是用户管理宿主内的同界面视图（`?view=invites`）。
    await expect(page).toHaveURL(/\/console\/users\?view=invites$/,
      `旧书签必须落到台账（识别/邀请均为视图镜像）,实到 ${page.url()}`, { timeout: 15_000 })
    expect(await page.getByRole('button', { name: /生成邀请码/ }).count(), '铸码钮必须退役').toBe(0)
    await expect(page.getByText(inviteUser).first(), '受邀行必须在台账出现').toBeVisible()
    await expect(page.getByText(env.users.admin).first(), '邀请人 = 码的主人').toBeVisible()

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

    test('复制链接一击 = 组内钮 ∧ 可访问名 ∧ 剪贴板 ∧ 注册页预填(TITANIUM D2/D3)', async ({ page, context }) => {
    test.setTimeout(90_000)
    const cfg = await publicConfig(page)
    test.skip(!cfg.invite_enabled, '邀请总闸关闭时该例不适用(由首列开闸)')
    const errors = collectConsoleErrors(page)

    await gotoApp(page, '/invites')
    const group = page.getByTestId('invite-link')
    await expect(group).toBeVisible()
    expect(await group.getAttribute('data-slot'), '值与钮必须同组(V106 旁挂形态清零)')
      .toBe('input-group')
    // V107:整条链接行内复制 affordance 恰一枚
    await expect(group.getByRole('button')).toHaveCount(1)
    const copy = page.getByRole('button', { name: '复制邀请链接' })
    await expect(copy, '可访问名必须 = 动词短语键(旧 :aria-label 伪 prop ⇒ 恒为「复制」)')
      .toHaveCount(1)

    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await copy.click()
    const clip = (await page.evaluate(() => navigator.clipboard.readText())).trim()
    expect(clip, '剪贴板 = 组内显示的那条链接(纯路径,V115)').toContain('/invite/')
    await expect(page.getByText('已复制')).toBeVisible({ timeout: 5_000 })

    // 闭环:清场后按剪贴板里的链接直连注册页 ⇒ 码已预填(VELUM AC-11 回归)
    const code = decodeURIComponent(clip.split('/invite/')[1] ?? '')
    expect(code.length, '链接必须带码').toBeGreaterThan(0)
    await page.evaluate(() => {
      localStorage.clear()
      sessionStorage.clear()
    })
    await context.clearCookies()
    await page.goto(clip)
    await expect(page.locator('#reg-invite')).toHaveValue(code)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('坏码注册 → 400 且界面给人话(V11 归域 + V12 反馈)', async ({ page }) => {
    test.setTimeout(90_000)
    // 总闸由上一例打开;同库并发跑时以匿名面为准(关闸则本例无意义 ⇒ 先确认)
    const cfg = await publicConfig(page)
    test.skip(!cfg.invite_enabled, '邀请总闸关闭时该例不适用(由上一例开闸)')

    // 清场前必须先落到本站 origin:新用例起点是 about:blank,
    // 那里 localStorage 读取 = SecurityError(实测首轮即栽在此)
    await page.goto(env.base, { waitUntil: 'domcontentloaded' })
    await page.evaluate(() => {
      localStorage.clear()
      sessionStorage.clear()
    })
    await page.context().clearCookies()
    await page.goto(`${env.base}/register?invite=ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ`)
    const tag = Date.now().toString(36).slice(-6)
    const badUser = `b${tag}`
    const badEmail = `${badUser}@example.com`
    await page.locator('#reg-username').fill(badUser)
    await page.locator('#reg-email').fill(badEmail)
    await page.locator('#reg-password').fill('Passw0rd123')
    await page.locator('#reg-confirm').fill('Passw0rd123')
    await page.getByRole('button', { name: /创建|注册/ }).first().click()
    // 稳定码 `invite_invalid` 的五语人话(禁把英文码直喷界面)
    await expect(page.getByText('邀请码无效')).toBeVisible({ timeout: 15_000 })
    // 同事务零残留的可观测形态:被拒的用户名随后**不带码**可注册成功
    // (若残留半行,这里必然是 409 username_taken)
    // 被拒时不得登录:仍停在注册页
    await expect(page).toHaveURL(/\/invite\//)
    // 同事务零残留的可观测形态:被拒的用户名随后**不带码**可注册成功
    // (若残留半行,这里必然是 409 username_taken)
    await page.locator('#reg-invite').fill('')
    await page.getByRole('button', { name: /创建|注册/ }).first().click()
    await completeEmailVerification(page, badEmail)
    await expect(page).toHaveURL(/\/usage$/, { timeout: 20_000 })
  })
})
