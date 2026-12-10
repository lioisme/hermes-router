import { test, expect } from '@playwright/test'
import { adminToken, adminApi, gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * 历史任务书 D3(CADMIUM R9 放行通路的真链路)——
 * 判据是**行为**不是文案:停用平台模型的最后一条可服务腿时,先出确认框(纯后果说明),
 * 确认后同一次调用带 force=true 成功;取消则保持原状态不改数据。
 *
 * 种子在本 spec 内自建(不复用全局 seed 的 vm-chat:停用其腿会污染 j16/j18 等既有旅程),
 * 收尾自删;守卫谓词 = 后端 `offers_losing_last_leg` 的「该 Offer 别无其他活跃腿」。
 */
test.describe('RS-D3 最后一条可服务腿的知情放行', () => {
  test('停最后一条腿 ⇒ 确认框 ⇒ 确认后放行成功;取消则不改数据', async ({ page }) => {
    test.skip(true, 'FRANCIUM/O-52: `/v1/producer/connections` 已随 RADON 实例三面退役；本用例夹具仍走旧 API，待改用 providers + upstream models 后恢复')
        const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const slug = `rs-d3-leg-${Date.now()}`

    // FERRUM_V1 D3(INV-FR-03):`POST /admin/channels` 物理拆除 ⇒ 连接由用户面
    // `/v1/producer/connections` 创建(管理员本身也是用户);响应键 = `connection`。
    const ch = await api.post('/api/v1/producer/connections', {
      name: slug,
      protocols: ['openai-completions'],
      base_url: 'http://127.0.0.1:9/rs-d3',
      api_key: 'rs-d3-key',
    })
    const chText = await ch.text()
    expect(ch.status(), `建连接: ${ch.status()} body=${chText.slice(0, 300)}`).toBe(201)
    const chId = (await ch.json()).connection.id

    const pm = await api.post('/api/v1/admin/physical-models', {
      channel_id: chId,
      vendor_model_id: 'rs-d3-model',
    })
    expect(pm.status(), `建上游模型: ${pm.status()}`).toBe(201)
    const pmId = (await pm.json()).physical_model.id

    const vm = await api.post('/api/v1/admin/virtual-models', {
      name: `rs-d3-vm-${Date.now()}`,
      input_price: 0,
      output_price: 0,
      cache_price: 0,
    })
    expect(vm.status(), `建平台模型: ${vm.status()}`).toBe(201)
    const vmId = (await vm.json()).virtual_model.id

    const rt = await api.post(`/admin/virtual-models/${vmId}/routes`, { physical_model_uid: pmId })
    expect(rt.status(), `建路由: ${rt.status()}`).toBe(201)
    const rtId = (await rt.json()).route.id

    await gotoApp(page, `/console/models/platform/${vmId}`)

    // HOLMIUM_V1 D9(令⑨):「腿」→「通路」(词表改判;「线路」为本仓退役历史词,禁用)
    const legDialog = page.getByRole('alertdialog').filter({ hasText: '最后一条可服务通路' })
    const sw = page.getByRole('switch', { name: String(rtId) })
    const putRoutes = () => page.waitForResponse(
      r => r.request().method() === 'PATCH' && r.url().includes(`/routes/${rtId}`),
    )

    // ① 取消腿:后端先给因(409 last_routable_leg)⇒ 确认框 ⇒ 取消 ⇒ 不改数据
    const [resp1] = await Promise.all([putRoutes(), sw.click()])
    const body1 = await resp1.text().catch(() => '')
    expect(resp1.status(), `首试须被后端拦下: ${resp1.status()} body=${body1.slice(0, 300)}`).toBe(409)
    expect(body1, `409 稳定码须为 last_routable_leg: ${body1.slice(0, 300)}`).toContain('last_routable_leg')
    // 现场取证优先于「element not found」:确认框没出现时带全三方现场(吐司/弹层/控制台)
    if (!(await legDialog.isVisible().catch(() => false))) {
      await page.waitForTimeout(800) // 吐司与弹层都是延迟渲染
      throw new Error(`确认框未出现(409 已到位) | toasts=${JSON.stringify(await page.locator('[data-sonner-toast]').allInnerTexts().catch(() => []))} | dialogs=${JSON.stringify(await page.locator('[role="alertdialog"],[role="dialog"]').allInnerTexts().catch(() => []))} | console=${JSON.stringify(errors)}`)
    }
    await expect(legDialog).toBeVisible()
    await legDialog.getByRole('button', { name: '取消' }).click()
    await expect(legDialog).toBeHidden()

    const stillActive = await (await api.get(`/admin/virtual-models/${vmId}/routes`)).json()
    expect(stillActive.routes.find((r: { id: number }) => r.id === rtId).is_active).toBeTruthy()

    // ② 放行腿:确认 ⇒ 同一次调用带 force=true 重试成功(此前唯一绕行 = 直连 API)
    await Promise.all([putRoutes(), sw.click()])
    await expect(legDialog).toBeVisible()
    // 先武装 waitForResponse 再点确认(后点再等会错过重试窗口)
    const forcedP = page.waitForResponse(
      r => r.request().method() === 'PATCH'
        && r.url().includes(`/routes/${rtId}`)
        && (r.request().postDataJSON() ?? {}).force === true,
    )
    await legDialog.getByRole('button', { name: '确认' }).click()
    await expect(legDialog).toBeHidden()
    const forced = await forcedP
    const bodyF = await forced.text().catch(() => '')
    expect(forced.status(), `force 重试须成功: ${forced.status()} body=${bodyF.slice(0, 300)}`).toBe(200)

    await expect(page.getByText('已保存')).toBeVisible()
    const after = await (await api.get(`/admin/virtual-models/${vmId}/routes`)).json()
    expect(after.routes.find((r: { id: number }) => r.id === rtId).is_active).toBeFalsy()

    // 预期 409(last_routable_leg 拦截:取消径与放行径各一次)会被浏览器记为资源
    // 加载失败 ⇒ 白名单过滤(j28 步骤⑥对 403 同法);其余任何 console 错误必须为零。
    const unexpected = errors.filter((e) => !e.includes('status of 409'))
    expect(unexpected, `控制台错误: ${unexpected.join(' | ')}`).toHaveLength(0)

    // 收尾自删(不污染其它旅程);模型级联删路由腿
    await api.delete(`/admin/virtual-models/${vmId}`)
    await api.delete(`/admin/physical-models/${pmId}`)
    await api.delete(`/admin/channels/${chId}`)
  })
})
