import { expect, test, type Page } from '@playwright/test'
import { adminApi, adminToken, collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * J34 模型数据同步器(UNBIOCTIUM_V1 批5 U5-1 = 业主令⑦;前身 = 价格同步管理面)。
 *
 * **UNTRISEPTIUM_V1 令⑪(第一百三十五次业主令)改判**:同步器只在乎数据同步,
 * 元数据与价格**不分轨** ⇒
 *  · 新家 = 模型管理页第三 Tab(`/console/models?view=sync`;原设置页数据分区退役);
 *  · 自动同步 = **单一开关 + 单一间隔**(一次写四键);
 *  · 触发面 = **单一「立即同步全部」**(顺序跑 catalog + 价格三源,失败不中断);
 *  · 任务清单 = 状态呈现(源 / URL / 最近运行),逐任务触发钮退役。
 *
 * 服务端契约不变:统一状态 `GET /admin/model-sync/status`(价格源 + 目录源 +
 * 自动同步四键);触发同步:浏览器真实 POST 由 route 控制 200/502,验证吐司与
 * busy 复位;仅允许受控失败对应的网络诊断,不允许其他 console/pageerror。
 */
test.describe.serial('J34 模型数据同步器(admin;135次令⑪ 合一)', () => {
  /** 打开模型管理页的统一同步卡(令⑩:同步器迁出数据与维护,住本页第三 Tab)。 */
  async function openSyncCard(page: Page): Promise<void> {
    await gotoApp(page, '/console/models?view=sync')
    await expect(page.getByTestId('model-sync-title')).toBeVisible()
  }

  test('统一状态:价格源 + 目录源 + 自动同步四键(源声明化判据随批改判)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const api = adminApi(page, token)

    // 服务端契约:两轨任务清单 + 自动同步四键(令⑦ 统一同步器)
    const res = await api.get('/api/v1/admin/model-sync/status')
    expect(res.status()).toBe(200)
    const status = await res.json() as {
      price: {
        total: number
        synced: number
        locked: number
        sources: Array<{ id: string, url: string, unit: string }>
      }
      catalog: { sources: Array<{ kind: string, url: string | null }> }
      auto_sync: Record<string, unknown>
      recent_runs: unknown[]
    }
    const ids = status.price.sources.map(s => s.id).sort()
    expect(ids, '价格源声明在位').toEqual(['models_dev'])
    const modelsDev = status.price.sources.find(s => s.id === 'models_dev')!
    expect(modelsDev.url, 'models.dev 权威源').toContain('models.dev')
    expect(modelsDev.unit, 'models.dev 单位 = per_token').toBe('per_token')
    for (const s of status.price.sources) {
      expect(['per_token', 'per_million'], `${s.id} 单位须在闭集`).toContain(s.unit)
    }
    expect(status.catalog.sources.some(s => s.kind === 'models_dev'), '目录源 models_dev 在位').toBe(true)
    for (const key of ['price_enabled', 'price_interval_hours', 'catalog_enabled', 'catalog_interval_hours']) {
      expect(key in status.auto_sync, `自动同步四键含 ${key}`).toBe(true)
    }

    // 界面(135次令⑪):单一开关 + 单一间隔 + 单一「立即同步全部」;逐任务钮退役
    await openSyncCard(page)
    await expect(page.getByTestId('model-sync-run-all'), '单一「立即同步全部」在位').toBeVisible()
    await expect(page.getByTestId('model-sync-auto'), '自动同步开关(单一)在位').toBeVisible()
    await expect(page.getByTestId('model-sync-interval'), '同步间隔(单一)在位').toBeVisible()
    // 逐任务触发钮退役(令⑪)—— 以目录任务钮为锚(注意 run-all 是新触发面,不在退役列)
    await expect(page.getByTestId('model-sync-run-catalog'), '逐任务触发钮退役(令⑪)').toHaveCount(0)
    expect(errors, `控制台报错:${errors.join('\n')}`).toEqual([])
  })

  test('平台模型页零旧同步入口(令⑥:旧 pm-price-sync/price-sync-manage 不回潮)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/console/models/platform')
    await expect(page.getByTestId('pm-price-sync')).toHaveCount(0)
    await expect(page.getByTestId('price-sync-manage')).toHaveCount(0)
    expect(errors, `控制台报错:${errors.join('\n')}`).toEqual([])
  })

  for (const scenario of [
    {
      status: 200,
      body: { source: 'models_dev', updated: 7 },
      toast: '全部 4 项同步任务已完成',
      type: 'success',
    },
    {
      status: 502,
      body: { error: { message: 'catalog sync failed: controlled source unavailable', type: 'server_error', param: null, code: 'catalog_sync_failed' } },
      toast: '同步失败',
      type: 'error',
    },
  ]) {
    test(`触发同步(全部):${scenario.status} ${scenario.type} 吐司与 busy 复位(受控响应)`, async ({ page }, testInfo) => {
      const consoleErrors: Array<{ text: string, url: string }> = []
      const exceptions: string[] = []
      page.on('console', message => {
        if (message.type() === 'error') consoleErrors.push({ text: message.text(), url: message.location().url })
      })
      page.on('pageerror', error => exceptions.push(String(error)))
      await openSyncCard(page)
      // 任务清单 = 目录源 + 价格源（当前价格源只有 models_dev）；从 status 取真实任务数，
      // 防止源集合演进后测试硬编码腐烂。
      const syncStatus = await (await adminApi(page, await adminToken(page)).get('/api/v1/admin/model-sync/status')).json() as {
        price: { sources: unknown[] }
      }
      const taskCount = 1 + syncStatus.price.sources.length
      // 令⑪:run-all 顺序跑全部任务;全部经 route 受控应答(逐任务如实吐司)
      const endpointPattern = /\/admin\/model-sync\/[a-z_]+\/run$/
      let release!: () => void
      const pending = new Promise<void>(resolve => { release = resolve })
      let posts = 0
      await page.route(url => endpointPattern.test(url.href), async route => {
        expect(route.request().method()).toBe('POST')
        posts++
        await pending
        await route.fulfill({ status: scenario.status, json: scenario.body })
      })
      const runAll = page.getByTestId('model-sync-run-all')
      const clickPromise = runAll.click()
      // busy 期:按钮禁用(首请求挂起即证)
      await expect(runAll).toBeDisabled()
      release()
      await clickPromise
      const expectedToast = scenario.status === 200 ? `全部 ${taskCount} 项同步任务已完成` : scenario.toast
      await expect(page.locator('[data-sonner-toast]').filter({ hasText: expectedToast }).first()).toBeVisible({ timeout: 10_000 })
      expect(posts, `一次点击恰 ${taskCount} 请求(catalog + 价格源)`).toBe(taskCount)
      await expect(runAll, 'busy 复位').toBeEnabled()
      await expect(page.getByTestId('model-sync-title')).toBeVisible()
      expect(exceptions, '不得出现 JavaScript 异常').toEqual([])
      if (scenario.status === 502) {
        // Chromium 为受控 HTTP 失败打印网络诊断;全部任务失败 = 恰 taskCount 条,URL 均为同步触发端点
        await expect.poll(() => consoleErrors.length).toBe(taskCount)
        for (const entry of consoleErrors) {
          expect(entry.text).toContain('502')
          expect(entry.url).toMatch(endpointPattern)
        }
      }
      else {
        expect(consoleErrors, '全绿路径零网络诊断').toEqual([])
      }
      await testInfo.attach('controlled-model-sync-response', {
        body: JSON.stringify({ posts, status: scenario.status, consoleErrors, exceptions }, null, 2),
        contentType: 'application/json',
      })
    })
  }
})
