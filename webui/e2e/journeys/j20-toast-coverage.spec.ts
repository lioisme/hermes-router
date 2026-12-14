import { expect, test, type Page } from '@playwright/test'
import { env, loginAs } from '../fixtures/helpers'

/**
 * HORIZON D13 / REQ-05:REST 交互吐司覆盖抽检。
 *
 * 全量覆盖由 D7 的单测/审计断言(HZ-06)保证;此处以真实浏览器取证
 * 「写操作成功与失败各至少一条吐司浮现」—— 断言的是用户可见结果
 * (vue-sonner `[data-sonner-toast]`),非代码代理指标。
 * 选择器一律 data-testid(按钮文案随语言变化,正则匹配文案是本 spec 首版超时根因)。
 */

const TOAST = '[data-sonner-toast]'

/**
 * `timeoutMs` 按该用例**服务端最慢路径**定档:6s 覆盖普通读写,
 * 而校验当前密码的自助改密/改名走 argon2(64MiB / t=3 / p=4)+ 并行 worker
 * 争抢下 403 可越过 6s(实测偶发红灯),故那类用例放宽等待 ——
 * 放宽的是等待预算,断言(必须浮现 error 吐司)一寸未松。
 */
const SLOW_VERIFY_TIMEOUT_MS = 20_000

async function expectToast(
  page: Page,
  kind: 'success' | 'error',
  label: string,
  timeoutMs = 6_000,
) {
  const selector = kind === 'success' ? `${TOAST}[data-type=success]` : `${TOAST}[data-type=error]`
  await expect(page.locator(selector).first(), `${label}: 应浮现 ${kind} 吐司`).toBeVisible({
    timeout: timeoutMs,
  })
}

/**
 * CAESIUM_V1 D1(业主要求①「吐司以文本方式挤占界面,须用规范提示件」)· 浮层几何臂。
 *
 * 组件链本就是 shadcn-vue 官方 Sonner(`ui/sonner` + App.vue 唯一 `<Toaster>`),
 * 缺陷在**样式腿**:`vue-sonner` 的 JS 产物零样式注入,`./style.css` 不手工 import
 * 就没有 `[data-sonner-toaster]{position:fixed}` ⇒ toast 以普通块级列表排在
 * `#app` 之后。旧断言只查 `[data-sonner-toast]` 存在与否 —— 那种形态下它**照样存在
 * 且可见**,所以本臂测的是「浮层」这一件事(三条结果判据):
 *  ① 宿主定位 = fixed(落进文档流的同形症状必为 static/relative);
 *  ② **命中测试**:吐司几何中心的实际顶层元素必须属于吐司宿主 —— 若它在流内,
 *     位置会落到页面末尾(视口外),命中的是普通内容;
 *  ③ 宿主整盒在视口内(窄屏零横滚;vue-sonner 2.0.9 的 mobile `width:100%` +
 *     `left:var(--mobile-offset-left)` 上游算术错正是被这条抓出:16 + 375 = 391 > 375,
 *     修在 `assets/index.css` 的**无层**覆写 —— Tailwind 分层里「无层作者样式 > 任何层」,
 *     放进 `@layer base` 会被库的无层规则直接压掉)。
 *
 * 独立 describe 的理由 = 判据③只在 ≤600px 档成立(库自身 mobile 媒体查询的边界),
 * 375 视口是**必要条件**而非顺带;其余覆盖用例保持项目缺省视口。
 *
 * ⚠ 选择器 = `[data-sonner-toaster]`(样式钩子所在属性),不是 `.sonner-toaster`
 *    —— 后者在本版 vue-sonner 里根本不存在,拿它做判据会退化成「元素找不到」。
 * ⚠ 创建密钥后 IRIDIUM D13 的「密钥已创建」回看弹层**不会自动关**,必须先点确认
 *    再量浮层 —— 遮罩在场时命中测试量到的是 DialogOverlay(与吐司无关)。
 */
test.describe('j20 吐司浮层几何(375)', () => {
  test.use({ viewport: { width: 375, height: 667 } })

  test('吐司是浮层不是文本:fixed 定位 + 命中测试 + 宿主不越视口', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/keys')
    await page.getByTestId('keys-create').click()
    const dialog = page.getByRole('dialog')
    await expect(dialog).toBeVisible()
    await dialog.locator('#key-name').fill('j20-float-key')
    await page.getByTestId('keys-create-submit').click()
    const toast = page.locator(TOAST).first()
    await expect(toast, '创建密钥后无吐司').toBeVisible()
    // 关回看弹层(其确认钮文案 = common.confirm)
    await dialog.getByRole('button', { name: '确认' }).click()
    await expect(dialog).toBeHidden()

    const box = await page.locator('[data-sonner-toaster]').first().evaluate((el) => {
      const cs = getComputedStyle(el)
      const r = el.getBoundingClientRect()
      const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)
      return {
        position: cs.position,
        zIndex: Number(cs.zIndex),
        left: Math.round(r.left),
        right: Math.round(r.right),
        top: Math.round(r.top),
        bottom: Math.round(r.bottom),
        vw: window.innerWidth,
        vh: window.innerHeight,
        hitsToaster: !!hit?.closest('[data-sonner-toaster]'),
      }
    })
    expect(box.position, `吐司容器落在文档流(${box.position})= 挤占界面`).toBe('fixed')
    expect(box.zIndex, '浮层必须有叠序(否则被内容盖住)').toBeGreaterThanOrEqual(1)
    expect(box.hitsToaster, '吐司中心点被别的东西盖住 = 不是浮在内容之上').toBe(true)
    expect(box.left, `浮层左缘 ${box.left} 出视口`).toBeGreaterThanOrEqual(0)
    expect(box.right, `浮层右缘 ${box.right} 越视口 ${box.vw}`).toBeLessThanOrEqual(box.vw + 1)
    expect(box.top, `浮层顶边 ${box.top} 出视口`).toBeGreaterThanOrEqual(0)
    expect(box.bottom, `浮层底边 ${box.bottom} 越视口 ${box.vh}`).toBeLessThanOrEqual(box.vh + 1)
    // 浮层不得成为横滚源(页级判据在 m01,这条量的是「吐司自己把页面撑宽」)
    // STACK_V1 HS-06:调色板覆写变量必须**真的生效**。上游 Sonner.vue 那行写的是
    // `hsl(var(--popover) / 0.9)`,而本站令牌是 oklch 完整色 ⇒ 整条声明非法、被丢弃,
    // `--gray2` 静默回落到 vue-sonner 自带缺省(不报错、不红,只"次级色不太对")。
    // 断「计算值里有色空间混色函数」而非断具体色:前者是"我们的覆写到了"的判据,
    // 后者会把断言绑死在某个 oklch 字面量上。缺省支永不含 color-mix ⇒ 反向也判得动。
    const gray2 = await page.locator('[data-sonner-toaster]').first()
      .evaluate(el => getComputedStyle(el).getPropertyValue('--gray2').trim())
    expect(gray2, '--gray2 未落地(疑色彩空间错配,见 EXCEPTIONS R-34)').toContain('color-mix')
    const hOverflow = await page.evaluate(() =>
      document.documentElement.scrollWidth - document.documentElement.clientWidth)
    expect(hOverflow, `吐司出现后文档横向溢出 ${hOverflow}px`).toBeLessThanOrEqual(1)
  })
})

test.describe('j20 吐司覆盖', () => {
  test('写成功:创建 API 密钥浮出成功吐司', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/keys')
    await page.getByTestId('keys-create').click()
    const dialog = page.locator('[role=dialog]')
    await expect(dialog).toBeVisible()
    await dialog.locator('input').first().fill('j20-toast-key')
    await page.getByTestId('keys-create-submit').click()
    await expectToast(page, 'success', '创建密钥')
  })

  test('写失败:兑换无效码浮出错误吐司(非静默)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/wallet')
    // 无效兑换码 → 后端 404 redeem_invalid → 必须吐错误吐司(核销面在钱包,T4 迁移)
    await page.getByTestId('wallet-redeem-input').fill('ZZZZ-ZZZZ-ZZZZ-ZZZZ')
    await page.getByTestId('wallet-redeem-submit').click()
    await expectToast(page, 'error', '兑换码无效')
  })

  test('写失败:自助改名密码错误浮出错误吐司(非静默)', async ({ page }) => {
    // CLARITY_V1 D6(要求⑤):改名入口自「设置 → 账户 Tab」迁入本人资料页,
    // 故不再切 Tab(旧形态两步 → 现一步),弹层标识保持 settings-*(历史契约锚)
    await loginAs(page, 'alice', 'User#12345', `/user/${env.ids.alice}`)
    await page.getByTestId('profile-edit-username').click()
    const dialog = page.locator('[role=dialog]')
    await expect(dialog).toBeVisible()
    await dialog.locator('#set-username').fill('j20u1')
    // 密码输入为 defaultVisible(text 型,ZENITH D6),禁用 type=password 选择器
    await dialog.locator('input').nth(1).fill('Wrong#00000')
    await page.getByTestId('settings-username-submit').click()
    // 服务端先 argon2 验当前密码再回 403 = 本 spec 最慢路径,等待预算单独定档
    await expectToast(page, 'error', '改名密码错误', SLOW_VERIFY_TIMEOUT_MS)
  })
})
