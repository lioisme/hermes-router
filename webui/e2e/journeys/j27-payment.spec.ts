import { createHash } from 'node:crypto'
import { expect, test } from '@playwright/test'
import { adminApi, adminToken, apiLogin, collectConsoleErrors, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * J27 支付网关端到端(BISMUTH_V1 批次三,V-018 / V183 / V185)。
 *
 * 离线沙箱里没有真 PSP,但**结算判据是我方状态机**,不是 PSP 行为:
 * 引导器已种一枚密钥已知的 EPay 通道(`seed.mjs` 11.5),本旅程自行按协议
 * 规范签出 md5(`wiki/API.md:462-469` 同式),于是「创建 → 收银台跳转 →
 * 异步通知 → 入账 → 结果页」整条腿可以真跑。签名计算独立于 Rust 实现,
 * 金向量对账住在 `rust/interface/api/src/payment/epay.rs` 的单测里(两层各管一段)。
 *
 * 收银台用 `page.route` 拦截(跳转型导航,不依赖外网 DNS),判据 = 浏览器**确实**
 * 带着合法签名到访了该地址,且 `out_trade_no` 就是我方单号。
 */

/** EPay 规范化串:剔 `sign`/`sign_type` 与空值,对整枚 `k=v` 串升序排序后 `&` 连接。 */
function epayCanonical(params: Record<string, string>): string {
  return Object.entries(params)
    .filter(([k, v]) => k !== 'sign' && k !== 'sign_type' && v !== '')
    .map(([k, v]) => `${k}=${v}`)
    .sort()
    .join('&')
}

function epaySign(params: Record<string, string>, secret: string): string {
  return createHash('md5').update(epayCanonical(params) + secret, 'utf8').digest('hex')
}

test.describe('J27 支付网关端到端', () => {
  test('钱包充值:创建 → 签名收银台 → 异步通知 → 一次入账 → 结果页终态', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const admin = adminApi(page, await adminToken(page))
    // UNTRIHEXIUM_V1 令②(2026-11-19):充/提出厂 = 停用(164 播种 'false')——
    // 负断言:停用态钱包页无充值钮(令②「停用时钱包界面不展示充值和提现的按钮」)
    await loginAs(page, env.users.user, env.users.password, '/wallet')
    await expect(page.getByTestId('wallet-topup-open')).toHaveCount(0)
    // 用例主流程 = 支付通路行为判据 ⇒ 显式开闸(等价生产管理员动作;闸默认值
    // 判据住 settings_seed_parity + 上面的负断言)
    const put = await admin.patch('/api/v1/admin/settings', { topup_enabled: true })
    expect(put.status(), 'admin PUT settings 必须 2xx').toBeGreaterThanOrEqual(200)
    const { access_token } = await apiLogin(page, env.users.user, env.users.password)
    const auth = { Authorization: `Bearer ${access_token}` }
    const before = await (await page.request.get('/api/v1/wallet', { headers: auth })).json()
    expect(typeof before.balance, `钱包基线: ${JSON.stringify(before)}`).toBe('number')

    // 收银台拦截:不可路由域,只证「去了该去的地方」
    await page.route('**/payments/epay/v1/order/create-transaction/submit.php**', (route) => {
      route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: '<h1>EPay 收银台(拦截)</h1>' })
    })

    // URANIUM D3(令⑤):充值入口 = 余额卡按钮 → /checkout(金额在收银台填)
    await loginAs(page, env.users.user, env.users.password, '/wallet')
    await page.getByTestId('wallet-topup-open').click()
    await page.waitForURL(/\/checkout/, { timeout: 15_000 })
    await page.locator('#checkout-amount').fill('10')
    await page.getByTestId('checkout-provider').click()
    await page.getByRole('option', { name: 'e2e-epay' }).click()
    const orderResp = page.waitForResponse((r) => r.url().includes('/api/v1/payment/orders') && r.request().method() === 'POST')
    await page.getByTestId('checkout-submit').click()
    const resp = await orderResp
    if (resp.status() !== 201) {
      throw new Error(`checkout create: ${resp.status()} ${await resp.text()}`)
    }

    await page.waitForURL(/submit\.php/, { timeout: 15_000 })
    const checkout = new URL(page.url())
    const orderNo = checkout.searchParams.get('out_trade_no') ?? ''
    expect(orderNo, `收银台未带我方单号: ${page.url()}`).toHaveLength(32)
    expect(checkout.searchParams.get('pid')).toBe(env.payment.pid)
    // 创建腿的 `money` = 最短往返小数(协议金向量 `money=100`);`%.4f` 是**通知腿**的形状
    // (见测试 2 的 7.0000)。两腿各按各的协议事实,不得混为一谈。
    expect(Math.round(Number(checkout.searchParams.get('money')) * 100)).toBe(1000)
    // 签名可被独立重算(客户端拿不到密钥 ⇒ 只能由服务端签出;此处用种子密钥复算 = 同一把尺)
    const signed = Object.fromEntries([...checkout.searchParams.entries()])
    expect(signed.sign, '收银台签名与协议规范化串不自洽').toBe(epaySign(signed, env.payment.secret))

    // 异步通知腿(GET query,协议字段集)
    const notify: Record<string, string> = {
      pid: env.payment.pid,
      trade_no: `psp-${Date.now()}`,
      out_trade_no: orderNo,
      money: '10.0000',
      trade_status: 'TRADE_SUCCESS',
      sign_type: 'MD5',
    }
    notify.sign = epaySign(notify, env.payment.secret)
    const qs = new URLSearchParams(notify).toString()
    const res = await page.request.get(`/payments/notify/${env.payment.providerId}?${qs}`)
    expect(res.status(), `通知应 200: ${await res.text()}`).toBe(200)
    // 应答体单源:面板生态要求纯文本成功哨兵(非 JSON,非 SPA HTML)
    expect(['ok', 'success']).toContain((await res.text()).trim())

    const after = await (await page.request.get('/api/v1/wallet', { headers: auth })).json()
    expect(after.balance - before.balance, '入账必须恰一笔').toBeCloseTo(10, 6)
    const order = await (await page.request.get(`/api/v1/payment/orders/${orderNo}`, { headers: auth })).json()
    expect(order.topup.status, JSON.stringify(order)).toBe('settled')

    // 重放同一通知:不得二次入账(幂等由状态机守卫,协议无 nonce)
    const replay = await page.request.get(`/payments/notify/${env.payment.providerId}?${qs}`)
    expect(replay.status()).toBe(200)
    const afterReplay = await (await page.request.get('/api/v1/wallet', { headers: auth })).json()
    expect(afterReplay.balance, '重复通知二次入账').toBeCloseTo(after.balance, 6)

    // UNHEXTRIUM W4:独立结果页退役;PSP 回跳旧链 redirect 到收银台支付单面板
    await gotoApp(page, `/payments/${orderNo}`)
    await expect(page).toHaveURL(/\/checkout\?topup=/)
    await expect(page.getByTestId('payment-order-status')).toHaveText('已到账')
    await expect(page.getByTestId('payment-order-refresh')).toHaveCount(0)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('管理台账:充值单行与回调尝试行随结算可见', async ({ page }) => {
    // 本用例自带一笔完整结算 ⇒ 不依赖上一条的产物(顺序无关)。
    // 结算腿走 HTTP(创建 + 通知),**页面只以管理员态出现** ——
    // 若先用 loginAs 换成本人会话再进 `/console/...`,守卫会弹回,
    // 台账自然零行(那测的是守卫,不是台账)。
    const { access_token } = await apiLogin(page, env.users.user, env.users.password)
    const created = await page.request.post('/api/v1/payment/orders', {
      headers: { Authorization: `Bearer ${access_token}`, 'Idempotency-Key': `e2e-mgr-${Date.now()}` },
      data: { provider_id: env.payment.providerId, purpose: 'topup', amount_usd: 7 },
    })
    expect(created.status(), await created.text()).toBe(201)
    const orderNo = String((await created.json()).topup?.topup_no ?? '')
    expect(orderNo).toHaveLength(32)
    const notify: Record<string, string> = {
      pid: env.payment.pid,
      trade_no: `psp-mgr-${Date.now()}`,
      out_trade_no: orderNo,
      money: '7.0000',
      trade_status: 'TRADE_SUCCESS',
      sign_type: 'MD5',
    }
    notify.sign = epaySign(notify, env.payment.secret)
    const res = await page.request.get(`/payments/notify/${env.payment.providerId}?${new URLSearchParams(notify)}`)
    expect(res.status(), await res.text()).toBe(200)

    await gotoApp(page, '/console/payments/orders')
    const row = page.getByTestId('payment-order-row').filter({ hasText: orderNo })
    await expect(row).toBeVisible()
    await expect(row).toContainText('已到账')

    await gotoApp(page, '/console/payments/attempts')
    await expect(page.getByTestId('payment-attempt-row').first()).toBeVisible()
  })

  test('伪造签名的通知不得入账(V-018 的入站半区)', async ({ page }) => {
    const { access_token } = await apiLogin(page, env.users.user, env.users.password)
    const auth = { Authorization: `Bearer ${access_token}` }
    await loginAs(page, env.users.user, env.users.password, '/wallet')
    await page.route('**/payments/epay/v1/order/create-transaction/submit.php**', (route) => {
      route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: 'x' })
    })
    await page.getByTestId('wallet-topup-open').click()
    await page.waitForURL(/\/checkout/, { timeout: 15_000 })
    await page.locator('#checkout-amount').fill('9')
    await page.getByTestId('checkout-provider').click()
    await page.getByRole('option', { name: 'e2e-epay' }).click()
    await page.getByTestId('checkout-submit').click()
    await page.waitForURL(/submit\.php/, { timeout: 15_000 })
    const orderNo = new URL(page.url()).searchParams.get('out_trade_no') ?? ''

    const before = await (await page.request.get('/api/v1/wallet', { headers: auth })).json()
    // 金额改成 0.01 而签名仍是原值的 ⇒ 验签必败
    const tampered: Record<string, string> = {
      pid: env.payment.pid,
      trade_no: `psp-tamper-${Date.now()}`,
      out_trade_no: orderNo,
      money: '9.0000',
      trade_status: 'TRADE_SUCCESS',
      sign_type: 'MD5',
    }
    tampered.sign = 'deadbeefdeadbeefdeadbeefdeadbeef'
    const bad = await page.request.get(`/payments/notify/${env.payment.providerId}?${new URLSearchParams(tampered)}`)
    expect(bad.status(), '无有效签名的通知不得被接受').toBe(403)

    // 签名正确但金额与订单不符 ⇒ 验签过、结算谓词拒(409,入账零变化)
    const wrongAmount = { ...tampered, sign: '' }
    wrongAmount.money = '0.0100'
    wrongAmount.sign = epaySign(wrongAmount, env.payment.secret)
    const conflict = await page.request.get(`/payments/notify/${env.payment.providerId}?${new URLSearchParams(wrongAmount)}`)
    expect(conflict.status(), await conflict.text()).toBe(409)

    const after = await (await page.request.get('/api/v1/wallet', { headers: auth })).json()
    expect(after.balance, '两枚非法通知都不得动账').toBeCloseTo(before.balance, 6)
    const order = await (await page.request.get(`/api/v1/payment/orders/${orderNo}`, { headers: auth })).json()
    expect(order.topup.status, JSON.stringify(order)).toBe('pending')
  })
})
