import { expect, test, type Page } from '@playwright/test'
import http from 'node:http'
import { randomUUID } from 'node:crypto'
import { adminToken, apiLogin, collectConsoleErrors, env, gotoApp, loginAs } from '../fixtures/helpers'

/** S05/G6:GUI 配置与真实网关 SSE 占槽;mock 仅本地独有 gate,零 route.fulfill/全局 reset。 */
async function holdStream(token: string, model: string) {
  const request = http.request(new URL('/v1/chat/completions', env.base), {
    method: 'POST', headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
  })
  request.setTimeout(15_000, () => request.destroy(new Error('SSE socket idle timeout')))
  const response = new Promise<http.IncomingMessage>((resolve, reject) => {
    request.once('error', reject)
    request.once('response', (incoming) => {
      if (incoming.statusCode !== 200) {
        incoming.resume()
        reject(new Error(`SSE gateway status ${incoming.statusCode}`))
        return
      }
      let text = ''
      const timer = setTimeout(() => { incoming.destroy(); reject(new Error('SSE first content frame timed out')) }, 15_000)
      incoming.once('error', error => { clearTimeout(timer); reject(error) })
      const onData = (chunk: Buffer) => {
        text += chunk.toString('utf8')
        if (!text.includes('isolated capacity first frame')) return
        clearTimeout(timer)
        request.setTimeout(0)
        incoming.off('data', onData)
        incoming.pause()
        resolve(incoming)
      }
      incoming.on('data', onData)
    })
  })
  request.end(JSON.stringify({ model, stream: true, messages: [{ role: 'user', content: 'hold capacity' }] }))
  return response
}

async function setCapacity(page: Page, instanceId: string, values: readonly number[]) {
  await gotoApp(page, `/console/providers/${instanceId}/config`)
  for (const [index, id] of ['provider-max-concurrency', 'provider-max-concurrency-per-credential', 'provider-credential-cooldown-secs'].entries()) {
    await page.locator(`#${id}`).fill(String(values[index]))
    await page.locator(`#${id}`).press('Tab')
  }
  const saved = page.waitForResponse(response => response.request().method() === 'PATCH'
    && new URL(response.url()).pathname === `/api/v1/admin/provider-instances/${instanceId}`)
  await page.getByTestId('provider-config-submit').click()
  expect((await saved).status()).toBe(200)
  // 保存成功回提供商列表是产品导航;重新进入配置页核对服务端回填值。
  await gotoApp(page, `/console/providers/${instanceId}/config`)
  for (const [index, id] of ['provider-max-concurrency', 'provider-max-concurrency-per-credential', 'provider-credential-cooldown-secs'].entries()) {
    await expect(page.locator(`#${id}`)).toHaveValue(String(values[index]))
  }
}

test('j43 S05:容量GUI保存/在途SSE总闸/本人凭证快照/释放恢复', async ({ page, browser }) => {
  test.setTimeout(120_000)
  const errors = collectConsoleErrors(page)
  // UNTRIENNIUM T7 能力位探针取证:409 必须全部 = 本人余额端点(见断言处)
  const conflict409: string[] = []
  page.on('response', r => { if (r.status() === 409) conflict409.push(r.url()) })
  const stamp = randomUUID().replaceAll('-', '').slice(0, 20)
  const gateToken = `s05-${stamp}`
  const gateUrl = `${env.mockBase}/__gates/${gateToken}`
  const admin = await adminToken(page)
  const user = (await apiLogin(page, env.users.user, env.users.password)).access_token
  const adminHeaders = { Authorization: `Bearer ${admin}` }
  const userHeaders = { Authorization: `Bearer ${user}` }
  const modelName = `j43-${stamp}`
  let instanceId: string | undefined
  let vmId: number | undefined
  let incoming: http.IncomingMessage | undefined
  let queueWaitMs: number | undefined
  const userContext = await browser.newContext({ baseURL: env.base, locale: 'zh-CN' })
  const userPage = await userContext.newPage()
  const userErrors = collectConsoleErrors(userPage)
  const userConflict409: string[] = []
  userPage.on('response', r => { if (r.status() === 409) userConflict409.push(r.url()) })
  try {
    expect(new URL(env.mockBase).hostname).toMatch(/^(127\.0\.0\.1|localhost|\[::1\])$/)
    const gate = await page.request.post(gateUrl)
    expect(gate.status(), await gate.text()).toBe(201)
    const created = await page.request.post('/api/v1/admin/provider-instances', { headers: adminHeaders, data: {
      id: `s05-${stamp}`, display_name: `S05 capacity ${stamp}`, driver_name: 'custom',
      protocols: ['openai-completions'], endpoints: [{ base_url: `${env.mockBase}/gate-${gateToken}` }],
      config: { website: 'https://capacity-config.example' },
    } })
    expect(created.status(), await created.text()).toBe(201)
    instanceId = (await created.json()).provider_instance.id as string
    await loginAs(page, env.users.admin, env.users.adminPassword, `/console/providers/${instanceId}/config`)
    await setCapacity(page, instanceId, [2, 1, 2])
    const detail = await page.request.get(`/api/v1/admin/provider-instances/${instanceId}`, { headers: adminHeaders })
    expect(detail.status()).toBe(200)
    expect((await detail.json()).provider_instance.config).toEqual({
      website: 'https://capacity-config.example', max_concurrency: 2,
      max_concurrency_per_credential: 1, credential_cooldown_secs: 2,
    })
    await expect(page.getByTestId('capacity-status')).toContainText('提供商在途')
    await expect(page.getByTestId('capacity-status')).toContainText('0 / 2')
    await expect(page.getByTestId('capacity-status')).toContainText('本网关进程')

    const submitted = await page.request.post(`/api/v1/provider-instances/${instanceId}/credentials`, {
      headers: userHeaders, data: { label: `j43-owned-${stamp}`, api_key: `sk-j43-${stamp}` },
    })
    expect(submitted.status(), await submitted.text()).toBe(201)
    const credentialId = (await submitted.json()).provider_credential.id as string
    const physical = await page.request.post(`/api/v1/admin/provider-instances/${instanceId}/models`, {
      headers: adminHeaders, data: { vendor_model_id: 'mock-chat' },
    })
    expect(physical.status(), await physical.text()).toBe(201)
    const physicalId = (await physical.json()).instance_model.id as string
    const virtual = await page.request.post('/api/v1/admin/virtual-models', { headers: adminHeaders, data: {
      name: modelName, pricing_mode: 'per_request', price_per_request: 1.25,
    } })
    expect(virtual.status(), await virtual.text()).toBe(201)
    vmId = (await virtual.json()).virtual_model.id as number
    const bound = await page.request.post(`/api/v1/admin/virtual-models/${vmId}/routes`, {
      headers: adminHeaders, data: { physical_model_uid: physicalId, weight: 1, priority: 0 },
    })
    expect(bound.status(), await bound.text()).toBe(201)
    const modelDetail = await page.request.get(`/api/v1/admin/virtual-models/${vmId}`, { headers: adminHeaders })
    expect(modelDetail.status()).toBe(200)
    expect((await modelDetail.json()).virtual_model.capacity_limit).toBe(1)
    await gotoApp(page, `/console/models/platform/${vmId}`)
    await expect(page.getByText('聚合并发容量', { exact: true })).toBeVisible()
    await expect(page.getByTestId('model-capacity-limit')).toBeVisible()
    await expect(page.getByTestId('model-capacity-limit')).toHaveText('1')
    await gotoApp(page, `/console/providers/${instanceId}/config`)
    await expect(page.getByTestId('capacity-status')).toContainText('0 / 2')

    incoming = await holdStream(user, modelName)
    const stats = await page.request.get(gateUrl)
    expect(await stats.json()).toMatchObject({ hits: 1, active: 1, released: false })
    await expect(page.getByTestId('capacity-status')).toContainText('1 / 2', { timeout: 12_000 })
    // 官方运行态轮询不得覆盖正在编辑的 config 草稿。
    await page.locator('#provider-max-concurrency').fill('7')
    await page.locator('#provider-max-concurrency').press('Tab')
    await expect(page.locator('#provider-max-concurrency')).toHaveValue('7')

    await loginAs(userPage, env.users.user, env.users.password, '/credentials')
    // S10/G14 改判留痕:列表行内零容量渲染(S05 G6 T3 设计钉「状态列只留开关」,
    // capacity-status.spec 钉版)—— 容量读数住凭证详情页(下行断言),DTO 仍随行下发。
    const ownRow = userPage.locator('tbody tr').filter({ hasText: `j43-owned-${stamp}` })
    await expect(ownRow).toBeVisible()
    await expect(ownRow.getByTestId('capacity-status')).toHaveCount(0)
    await ownRow.locator(`a[href="/credentials/${credentialId}"]`).click()
    await expect(userPage).toHaveURL(new RegExp(`/credentials/${credentialId}$`))
    await expect(userPage.getByTestId('capacity-status')).toContainText('凭证在途')
    await expect(userPage.getByTestId('capacity-status')).toContainText('1 / 1')
    const owned = await page.request.get(`/api/v1/provider-credentials/${credentialId}`, { headers: userHeaders })
    expect(owned.status()).toBe(200)
    const ownedRow = (await owned.json()).provider_credential
    expect(ownedRow.capacity).toMatchObject({ credential_inflight: 1, inflight: 1 })
    expect(ownedRow.config).toBeUndefined()
    expect(ownedRow.base_url).toBeUndefined()
    // WO127:缺省排队；保留立即拒绝的断言时显式关闭等待，并马上恢复共享设置。
    const settings = await page.request.get('/api/v1/admin/settings', { headers: adminHeaders })
    expect(settings.status()).toBe(200)
    queueWaitMs = (await settings.json()).settings.capacity_queue_wait_ms as number
    const noWait = await page.request.patch('/api/v1/admin/settings', {
      headers: adminHeaders, data: { capacity_queue_wait_ms: 0 },
    })
    expect(noWait.status(), await noWait.text()).toBe(200)
    try {
      const blocked = await page.request.post('/v1/chat/completions', { headers: userHeaders, data: {
        model: modelName, messages: [{ role: 'user', content: 'second must not leave gateway' }],
      } })
      expect(blocked.status(), await blocked.text()).toBe(503)
      expect((await blocked.json()).error.code).toBe('provider_capacity_exhausted')
      expect((await (await page.request.get(gateUrl)).json()).hits).toBe(1)
    } finally {
      const restored = await page.request.patch('/api/v1/admin/settings', {
        headers: adminHeaders, data: { capacity_queue_wait_ms: queueWaitMs },
      })
      expect(restored.status(), await restored.text()).toBe(200)
      queueWaitMs = undefined
    }

    const released = await page.request.post(`${gateUrl}/release`)
    expect(released.status()).toBe(200)
    const active = incoming
    const ended = new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => { active.destroy(); reject(new Error('released SSE did not finish')) }, 10_000)
      active.once('end', () => { clearTimeout(timer); resolve() })
      active.once('error', error => { clearTimeout(timer); reject(error) })
    })
    incoming.resume()
    await ended
    incoming = undefined
    await expect(userPage.getByTestId('capacity-status')).toContainText('0 / 1', { timeout: 12_000 })
    await expect(page.getByTestId('capacity-status')).toContainText('0 / 2', { timeout: 12_000 })
    await expect(page.locator('#provider-max-concurrency')).toHaveValue('7')
    const restored = await page.request.post('/v1/chat/completions', { headers: userHeaders, data: {
      model: modelName, messages: [{ role: 'user', content: 'released slot' }],
    } })
    expect(restored.status(), await restored.text()).toBe(200)
    expect((await (await page.request.get(gateUrl)).json()).hits).toBe(2)
    // error_code 是管理端归因字段,用户日志白名单不下发;按模型/调用者/消费失败缩小页窗。
    await expect.poll(async () => {
      const logs = await page.request.get('/api/v1/admin/usage/logs', {
        headers: adminHeaders,
        params: { virtual_model: modelName, user_id: env.ids.alice, direction: 'consumed', status: 'error', page_size: 100 },
      })
      expect(logs.status()).toBe(200)
      const rows = (await logs.json()).data as Array<{ virtual_model_name: string, error_code?: string, error_source?: string, http_status: number, billing_mode: string, quote: number }>
      return rows.filter(row => row.virtual_model_name === modelName && row.error_code === 'provider_capacity_exhausted')
        .map(row => ({ quote: row.quote, source: row.error_source, status: row.http_status, mode: row.billing_mode }))
    }, { timeout: 10_000 }).toEqual([{ quote: 0, source: 'platform', status: 503, mode: 'per_request' }])
    // UNTRIENNIUM T7 能力位探针:本人余额端点对无额度腿驱动(本例 custom)=
    // 409 balance_unsupported,UI 契约 = 安静隐藏;浏览器会为该 409 记一条
    // 资源错误日志(消息体不含 URL)—— 属预期业务响应,非应用缺陷。判据 =
    // 过滤该通用 409 资源消息后零控制台错误,且全部 409 响应 URL = /balance。
    const balanceProbe409 = (e: string) => e.includes('409 (Conflict)')
    expect(errors.filter(e => !balanceProbe409(e))).toEqual([])
    expect(userErrors.filter(e => !balanceProbe409(e))).toEqual([])
    for (const url of [...conflict409, ...userConflict409]) {
      expect(url, '409 仅允许本人余额能力位探针').toMatch(/\/balance$/)
    }
  } finally {
    incoming?.destroy()
    await page.request.post(`${gateUrl}/release`).catch(() => undefined)
    if (queueWaitMs !== undefined) {
      const restored = await page.request.patch('/api/v1/admin/settings', {
        headers: adminHeaders, data: { capacity_queue_wait_ms: queueWaitMs },
      })
      expect(restored.status(), await restored.text()).toBe(200)
    }
    await userContext.close()
    if (vmId) await page.request.delete(`/api/v1/admin/virtual-models/${vmId}`, { headers: adminHeaders })
    if (instanceId) await page.request.delete(`/api/v1/admin/provider-instances/${instanceId}`, { headers: adminHeaders })
    await page.request.delete(gateUrl).catch(() => undefined)
  }
})
