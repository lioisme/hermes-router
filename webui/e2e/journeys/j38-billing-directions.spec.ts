import { expect, test } from '@playwright/test'
import { adminApi, adminToken, apiLogin, collectConsoleErrors, env, loginAs } from '../fixtures/helpers'

/**
 * j38 账单**两向**(消费模型 / 生产模型)— MENDELEVIUM_V1 D8(MD-G2)恢复。
 *
 * 判据:一份账单两向同屏 ——
 *  · 消费行 = bob 调平台模型(`user_id = bob`;费用 = 平台模型销售价口径);
 *  · 生产行 = 平台模型路由到 alice 提交凭证的上游模型
 *    (`producer_user_id = alice`;收入 = 平台模型**收购价**口径 > 0)。
 *
 * 口径(MENDELEVIUM_V1 令⑧⑨):生产者 = **凭证提交者**;生产收入 = 平台模型
 * `purchase_*` 费率 × 用量(上游模型零可设价格,`cost_*` 族已随迁移 130 退役)。
 * 旧夹具 `/api/v1/producer/connections` + 上游 `cost_input_per_mtok` 已随 RADON/
 * FERMIUM/MENDELEVIUM 退役 —— 本件改用现行 API:admin 建实例/上游模型/平台模型
 * (销售价 + 收购价)+ 路由对接;alice 提交凭证(生产者身份);bob 调用。
 *
 * 造数全走 API(三方身份各持真 token);界面判据住 `/billing`:
 *  ① 生产行出现且 `data-direction="produced"`;② 方向筛选两档各自收窄
 *  (筛选真在后端 `direction` 维生效,不是前端藏行)。
 *  · 金额一律以「在场 + > 0」判,不写死绝对数(并行旅程会同时改账单)。
 *  · 实体唯一命名 + 收尾自删(workers 并行,零跨旅程污染)。
 */
test.describe('j38 账单两向(消费模型 / 生产模型)· MENDELEVIUM D8', () => {
  test('alice 凭证供腿 ⇒ 生产收入按平台模型收购价入账;两向筛选生效', async ({ page }) => {
    test.setTimeout(120_000)
    const errors = collectConsoleErrors(page)
    const stamp = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`
    const vmName = `j38-vm-${stamp}`

    const admin = adminApi(page, await adminToken(page))
    const alice = adminApi(page, (await apiLogin(page, env.users.user, env.users.password)).access_token)
    const bob = adminApi(page, (await apiLogin(page, 'bobby', 'User#12345')).access_token)

    let instanceId: number | undefined
    let vmId: number | undefined
    try {
      // ── 1. admin:提供商实例(执行腿 = e2e mock upstream;custom = 手贴 api_key) ──
      const instRes = await admin.post('/api/v1/admin/provider-instances', {
        display_name: `j38-inst-${stamp}`,
        driver_name: 'custom',
        protocols: ['openai-completions'],
        base_url: env.mockBase,
      })
      expect(instRes.status(), `建实例: ${instRes.status()} ${await instRes.text()}`).toBe(201)
      const instance = (await instRes.json()).provider_instance
      instanceId = instance.id

      // ── 2. admin:上游模型(零价格;平台模型才有价) ──────────────────────────
      const pmRes = await admin.post(`/api/v1/admin/provider-instances/${instanceId}/models`, {
        vendor_model_id: `j38-up-${stamp}`,
      })
      expect(pmRes.status(), `建上游模型: ${pmRes.status()} ${await pmRes.text()}`).toBe(201)
      const pmId = (await pmRes.json()).instance_model.id

      // ── 3. alice:提交凭证(生产者 = 凭证提交者,令⑧⑨) ─────────────────────
      const credRes = await alice.post(`/api/v1/provider-instances/${instanceId}/credentials`, {
        label: `j38-cred-${stamp}`,
        api_key: 'j38-key',
        auth_method: 'api_key',
      })
      expect(credRes.status(), `提交凭证: ${credRes.status()} ${await credRes.text()}`).toBe(201)

      // ── 4. admin:平台模型(销售价 $1/$3;收购价 $0.2/$0.6 ⇒ 生产收入 > 0) ──
      const vmRes = await admin.post('/api/v1/admin/virtual-models', {
        name: vmName,
        input_price: 1,
        output_price: 3,
        cache_price: 0,
        // LAWRENCIUM D5(令⑧):价格书 = 基准价 × 双倍率 —— 收购侧由倍率表达。
        purchase_multiplier: 0.2,
      })
      expect(vmRes.status(), `建平台模型: ${vmRes.status()} ${await vmRes.text()}`).toBe(201)
      vmId = (await vmRes.json()).virtual_model.id

      // ── 5. admin:对接路由(平台模型 → alice 供腿的上游模型) ─────────────────
      const bindRes = await admin.post(`/api/v1/admin/virtual-models/${vmId}/routes`, {
        physical_model_uid: pmId,
        weight: 1,
        priority: 1,
        is_active: true,
      })
      expect(bindRes.status(), `对接: ${bindRes.status()} ${await bindRes.text()}`).toBe(201)
      // 收购价确已落库(生产腿 cost 的唯一来源)
      const vmDetail = await (await admin.get(`/api/v1/admin/virtual-models/${vmId}`)).json()
      expect(Number(vmDetail.virtual_model.purchase_input_price), '收购价落库').toBeCloseTo(0.2, 6)

      // ── 6. bob:调用平台模型(消费腿) ────────────────────────────────────────
      const call = await bob.post('/v1/chat/completions', {
        model: vmName,
        messages: [{ role: 'user', content: 'j38 hello from bob' }],
      })
      expect(call.status(), `对端调用: ${call.status()} ${await call.text()}`).toBe(200)

      // ── 7. API 判据:两型记录各在其位(alice 生产 / bob 消费;FLEROVIUM 同表两行) ──
      // 落账为异步上报(UsageSink)⇒ 有界轮询,不在首个 tick 上判死。
      type Row = Record<string, unknown> & { virtual_model_name?: string, direction?: string, record_type?: string }
      const pollRows = async (who: ReturnType<typeof adminApi>, direction: 'produced' | 'consumed') => {
        const resp = await who.get(`/api/v1/usage/logs?direction=${direction}&page_size=100`)
        const text = await resp.text()
        expect(resp.status(), `usage/logs ${direction}: ${text.slice(0, 300)}`).toBe(200)
        const body = JSON.parse(text)
        return (body.data ?? []) as Row[]
      }
      await expect.poll(async () => (await pollRows(alice, 'produced')).some(r => r.virtual_model_name === vmName), {
        message: `alice 生产行未出现(凭证提交者归因);alice全部=${JSON.stringify(await pollRows(alice, 'consumed')).slice(0, 300)};bob全部=${JSON.stringify(await pollRows(bob, 'consumed')).slice(0, 300)}`,
        timeout: 10_000,
      }).toBe(true)
      const producedRow = (await pollRows(alice, 'produced')).find(r => r.virtual_model_name === vmName)!
      expect(producedRow.direction, '生产行方向属性').toBe('produced')
      expect(producedRow.record_type, '生产行记录类型(行事实)').toBe('production')
      // 生产行:原价应收 > 0(令②);实收来自钱包投影(非 null)。结算异步 ⇒ 有界轮询。
      expect(Number(producedRow.list), '应收 = 原价(倍率无关) > 0').toBeGreaterThan(0)
      await expect.poll(async () => {
        const row = (await pollRows(alice, 'produced')).find(r => r.virtual_model_name === vmName)
        return row?.received ?? null
      }, { message: '实收 = 钱包 producer_income 投影(已结算)', timeout: 15_000 }).not.toBeNull()
      const settledProduced = (await pollRows(alice, 'produced')).find(r => r.virtual_model_name === vmName)!
      expect(Number(settledProduced.quote), '折后应收 = 原价 × 收购倍率 > 0').toBeGreaterThan(0)
      // 消费行 = bob 支出 > 0(销售价口径)
      await expect.poll(async () => (await pollRows(bob, 'consumed')).some(r => r.virtual_model_name === vmName), {
        message: 'bob 消费行未出现',
        timeout: 10_000,
      }).toBe(true)
      const consumedRow = (await pollRows(bob, 'consumed')).find(r => r.virtual_model_name === vmName)!
      expect(consumedRow.record_type, '消费行记录类型(行事实)').toBe('consumption')
      expect(Number(consumedRow.list), '应付 = 原价(倍率无关) > 0').toBeGreaterThan(0)
      await expect.poll(async () => {
        const row = (await pollRows(bob, 'consumed')).find(r => r.virtual_model_name === vmName)
        return row?.paid ?? null
      }, { message: '实付 = 钱包 usage 投影(已结算)', timeout: 15_000 }).not.toBeNull()
      expect(consumedRow.counterparty, '对手方 = 平台(令③)').toBe('platform')

      // ── 8. 界面判据:一份账单两向 + 方向筛选真在后端生效 ──────────────────────
      await loginAs(page, env.users.user, env.users.password, '/billing')
      const rows = page.getByTestId('model-call-row')
      await expect(rows.first(), '账单明细零行').toBeVisible({ timeout: 10_000 })
      const producedUi = rows.filter({ hasText: vmName }).first()
      await expect(producedUi, '生产行未出现(方向维未落屏)').toBeVisible()
      await expect(producedUi, '生产行 record_type 属性').toHaveAttribute('data-record-type', 'production')
      await expect(producedUi, '生产行 direction 属性').toHaveAttribute('data-direction', 'produced')

      const filter = page.getByTestId('billing-direction-filter')
      await expect(filter, '方向筛选缺位').toBeVisible()
      const producedResp = page.waitForResponse(
        r => r.url().includes('/api/v1/usage/logs') && r.url().includes('direction=produced'),
      )
      await filter.click()
      await page.getByRole('option', { name: '生产模型' }).click()
      expect((await producedResp).status(), 'direction=produced 请求').toBe(200)
      await expect(producedUi, '生产筛选下本模型生产行必须仍在').toBeVisible()
      await expect(
        page.locator('[data-testid="model-call-row"][data-direction="consumed"]'),
        '生产筛选下不得残留消费行',
      ).toHaveCount(0)

      // 令⑥:划线原价在悬停浮层与详情 kv(格内 = 应结额+实付;share 门禁 INV-ZN-01);
      // 类型徽标住状态列(有界档)。格内断言 = 类型徽标 + 生产者档金额对在位。
      await expect(producedUi.getByTestId('call-record-type'), '类型徽标').toBeVisible()
      await expect(
        producedUi.getByTestId('amount-pair-tooltip-producer'),
        '生产者档金额对(应收/实收)在位',
      ).toBeVisible()

      expect(errors, `控制台错误:\n${errors.join('\n')}`).toEqual([])
    }
    finally {
      if (vmId) await admin.delete(`/api/v1/admin/virtual-models/${vmId}`).catch(() => {})
      if (instanceId) await admin.delete(`/api/v1/admin/provider-instances/${instanceId}`).catch(() => {})
    }
  })
})
