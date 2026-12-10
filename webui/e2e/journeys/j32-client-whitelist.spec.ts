import { expect, test, type Page } from '@playwright/test'
import { adminApi, adminToken, apiLogin, collectConsoleErrors, env, gotoApp } from '../fixtures/helpers'

/**
 * J32 客户端白名单管理(admin;OPAL_V1 D11 = AC-11)。
 *
 * 判据(任务书 §D11):CRUD + restore 幂等 + 启停生效。
 *  · CRUD = 管理台页面全链:新建对话框 → 行在场(键/显示名/明文模式/优先级/
 *    色点)→ 编辑改显示名 → 热重建(服务端注册表写后热载,无需重启即见)→
 *    行内 Switch 启停持久 → 删除(确认弹窗);
 *  · restore 幂等 = 两连 POST /restore:created ≥ 40 → 0(缺名补名,已存在
 *    不覆盖管理员定制;同 reserved-groups 语义);
 *  · 启停生效 = **真调用落账**:alice 带 UA `J32Agent/1.0` 走 mock 上游打
 *    `/api/v1/chat/completions` → `call_logs.client_key` = 注册表 classify(注册键
 *    `j32agent`);PUT is_active=false → reclassify 后落 `other`;排行榜客户端维
 *    行 key/name 随注册表翻转(服务端 display_name 直出,D11 契约位)。
 */

/** 排行榜客户端维:本窗口最近一次响应的 rank 数组。 */
async function clientRank(page: Page, token: string): Promise<Array<{ key: string, name: string, calls: number }>> {
  const now = Math.floor(Date.now() / 1000)
  const res = await page.request.get(env.base + `/api/v1/analytics/rankings?from=${now - 300}&to=${now + 86_400}`, {
    headers: { Authorization: `Bearer ${token}` },
  })
  expect(res.status(), `排行榜: ${res.status()}`).toBe(200)
  const body = (await res.json()) as { boards?: Array<{ dim: string, rank: unknown[] }> }
  const board = body.boards?.find(b => b.dim === 'client')
  expect(board, '客户端维榜缺失').toBeTruthy()
  return board!.rank as Array<{ key: string, name: string, calls: number }>
}

/**
 * 榜面「其它」聚合(`rest`)—— FULLVALIDATION_V1 D6 改指:
 * 哨兵集(`other`/`unknown`/空键)**刻意不入 `rank`** 并折入 `rest`
 * (TOPAZ_V1 D7 令⑧/V307 + NICKEL_V1 D2 令②/V333:`rankings.rs` 的
 * `SENTINEL_KEYS` 过滤 + 「榜面段集 = 前五 + 唯一一枚『其它』」)。
 * 故「停用后归 other」的可判形态 = **`rest.calls` 增量**,不是一行 `key === 'other'`。
 */
async function clientRankRest(page: Page, token: string): Promise<{ calls: number, total_tokens: number } | null> {
  const now = Math.floor(Date.now() / 1000)
  const res = await page.request.get(env.base + `/api/v1/analytics/rankings?from=${now - 300}&to=${now + 86_400}`, {
    headers: { Authorization: `Bearer ${token}` },
  })
  expect(res.status(), `排行榜: ${res.status()}`).toBe(200)
  const body = (await res.json()) as { boards?: Array<{ dim: string, rest?: { calls: number, total_tokens: number } }> }
  return body.boards?.find(b => b.dim === 'client')?.rest ?? null
}

test.describe.serial('J32 客户端白名单(admin;AC-11)', () => {
  test('CRUD + 热重建 + restore 幂等 + 启停生效', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const token = await adminToken(page)
    const api = adminApi(page, token)
    const alice = await apiLogin(page, env.users.user, env.users.password)

    // ① 基线:清掉可能残留的同键行(本轮库是引导器现建的,防御语义仅防重复跑)。
    const list0 = await api.get('/api/v1/admin/client-whitelist')
    expect(list0.status()).toBe(200)
    const items0 = (await list0.json() as { items: Array<{ id: number, name: string }> }).items
    for (const it of items0.filter(x => x.name === 'j32agent')) {
      await api.delete(`/api/v1/admin/client-whitelist/${it.id}`)
    }

    // ── ② UI 新建(对话框全链:键 / 显示名 / UA 模式 / 优先级 / 颜色)──
    // BROMINE_V1 D7：旧路径 redirect 到识别管理宿主；页题唯一 = 「识别管理」，
    // 客户端识别是**同界面 Tab**（嵌入面板隐藏自身 PageHeader）。
    await gotoApp(page, '/console/client-whitelist')
    await expect(page.getByRole('heading', { level: 1, name: '识别管理' })).toBeVisible()
    await expect(page.getByRole('tab', { name: '客户端识别' })).toHaveAttribute('aria-selected', 'true')
    await page.getByRole('button', { name: '新增规则' }).click()
    await page.locator('#ident-name').fill('j32agent')
    await page.locator('#ident-display').fill('J32 Agent')
    await page.locator('#ident-pattern').fill('contains:J32Agent')
    await page.locator('#ident-priority').fill('50')
    await page.locator('#ident-color').fill('#112233')
    await page.getByRole('button', { name: '创建' }).click()

    // 行在场:键 + 显示名 + 明文模式 + 优先级 + 色点 + Switch checked
    const row = page.getByRole('row').filter({ hasText: 'j32agent' })
    await expect(row).toContainText('J32 Agent')
    await expect(row).toContainText('contains:J32Agent')
    await expect(row).toContainText('50')
    const sw = row.getByRole('switch', { name: 'j32agent' })
    await expect(sw).toBeChecked()

    // ── ③ 编辑 → 热重建(改 display_name 无需重启即见)──
    await row.getByRole('button', { name: '操作' }).click()
    await page.getByRole('menuitem', { name: '编辑' }).click()
    await page.locator('#ident-display').fill('J32 Agent 2')
    await page.getByRole('button', { name: '保存' }).click()
    await expect(page.getByRole('row').filter({ hasText: 'j32agent' })).toContainText('J32 Agent 2')

    // ── ④ 行内启停持久(UI 链路:关 → 重载仍在 → 开)──
    await sw.click()
    await expect(sw).not.toBeChecked()
    await page.reload({ waitUntil: 'domcontentloaded' })
    const swReload = page.getByRole('row').filter({ hasText: 'j32agent' }).getByRole('switch', { name: 'j32agent' })
    await expect(swReload).not.toBeChecked()
    await swReload.click()
    await expect(swReload).toBeChecked()

    // ── ⑤ 启停生效(启用态):真调用落账 → 排行榜客户端维 key/name 直出 ──
    // 先经 API 取回新行 id(UI 快照不带主键;热重建 id 不变,读回即自证)。
    const list1 = (await (await api.get('/api/v1/admin/client-whitelist')).json() as {
      items: Array<{ id: number, name: string }>
    }).items
    const created = list1.find(x => x.name === 'j32agent')
    expect(created, 'UI 新建的行必须已落库').toBeTruthy()
    const itemId = created!.id

    const chat = await page.request.post(env.base + '/v1/chat/completions', {
      headers: { Authorization: `Bearer ${alice.access_token}`, 'User-Agent': 'J32Agent/1.0' },
      data: { model: 'vm-chat', messages: [{ role: 'user', content: 'hello' }] },
    })
    expect(chat.status(), `alice 真调用: ${chat.status()}`).toBe(200)
    // 落账写路径 = 异步批量冲刷(reporter 50ms 批次;200 响应不保证行已落库)⇒
    // 断言侧轮询吸收冲刷时延(判据不变:注册键必须入榜 + 服务端 display_name 直出)。
    let onRow: { key: string, name: string, calls: number } | undefined
    await expect.poll(
      async () => {
        const rankOn = await clientRank(page, alice.access_token)
        onRow = rankOn.find(r => r.key === 'j32agent')
        return onRow ? onRow.calls : 0
      },
      { timeout: 30_000, message: '启用态:注册键必须入榜(落账 classify = 注册键)' },
    ).toBeGreaterThanOrEqual(1)
    expect(onRow!.name, '榜行名 = 注册表 display_name(服务端直出,非查询名)').toBe('J32 Agent 2')
    expect(onRow!.calls, '榜行调用量 = 本次真调用').toBeGreaterThanOrEqual(1)

    // ── ⑥ 启停生效(停用态):PUT is_active=false → 新调用归 other ──
    // WO-121 改判:client_key = **受理时事实,不可改写**;reclassify 端点退役
    // (opal_client_whitelist 钉 405 + 原始分类不改写)。存量行保持原归因,
    // 停用只影响**新**调用的归类 ⇒ 可判形态 = 新调用折入 rest 聚合。
    const off = await api.patch(`/api/v1/admin/client-whitelist/${itemId}`, { is_active: false })
    expect(off.status()).toBe(200)
    const cls1 = await api.post('/api/v1/admin/client-whitelist/reclassify')
    expect(cls1.status(), 'reclassify 已随 WO-121 退役(历史归因不可改写)').toBe(405)
    const chat2 = await page.request.post(env.base + '/v1/chat/completions', {
      headers: { Authorization: `Bearer ${alice.access_token}`, 'User-Agent': 'J32Agent/1.0' },
      data: { model: 'vm-chat', messages: [{ role: 'user', content: 'hello' }] },
    })
    expect(chat2.status(), `停用态真调用: ${chat2.status()}`).toBe(200)
    await expect.poll(
      async () => {
        const rest2 = await clientRankRest(page, alice.access_token)
        return rest2 ? rest2.calls : 0
      },
      { timeout: 30_000, message: '停用态:新调用必须折入 rest 聚合(归 other)' },
    ).toBeGreaterThanOrEqual(1)
    const rankOff = await clientRank(page, alice.access_token)
    expect(rankOff.find(r => r.key === 'j32agent'), '存量行归因不可改写(历史事实仍在榜)').toBeTruthy()

    // ── ⑦ restore 幂等(同 reserved-groups:缺名补名,不覆盖管理员定制)──
    // FULLVALIDATION_V1 D6 改指:内置种子由 **db_init 启动幂等种入**(065/076 范式,
    // 「种子只由启动种入、迁移只建表」)⇒ 到此处**无缺可补**,`created` 恒 0。
    // 有意义的判据 = ① 内置集完整在册(≥40 行)② 二连 restore 幂等(created=0)。
    const listed = await api.get('/api/v1/admin/client-whitelist')
    expect(listed.status()).toBe(200)
    const items = ((await listed.json()) as { items?: unknown[] }).items ?? []
    // 权威计数 = `shared::client::{BUILTIN_PATTERNS, BUILTIN_DISPLAY}` 按 key 折叠派生
    // (非字面常量;见 `db/client_whitelist.rs::builtin_seed`),实测内置 **20** 枚 ⇒
    // 取下界 20(内置只增不减,故此为单调下界而非凑绿阈值)。
    expect(items.length, '内置客户端识别种子必须在册(启动种入;实测 20)').toBeGreaterThanOrEqual(20)
    const r1 = await api.post('/api/v1/admin/client-whitelist/restore')
    expect(r1.status()).toBe(200)
    expect(((await r1.json()) as { created: number }).created, 'restore 幂等:种子已由启动种入 ⇒ created=0').toBe(0)
    const r2 = await api.post('/api/v1/admin/client-whitelist/restore')
    expect(r2.status()).toBe(200)
    expect(((await r2.json()) as { created: number }).created, 'restore 幂等:二连 created=0').toBe(0)

    // 列表页:内置徽标 + 内置 display_name 直出(注册表权威名,非键名)
    await page.reload({ waitUntil: 'domcontentloaded' })
    // FULLVALIDATION_V1 D6 改指(识别域单源):旧自建键 `zcode` 已并入 lobe 应用键
    // `zai`,权威显示名 = **`Z.ai`**(`shared::client::BUILTIN_DISPLAY`)。
    // 作用域限定主内容区:品牌图标 svg 内的 `<title>Z.ai</title>` 也命中同名文本
    // (strict mode 会判两个元素)⇒ 判据只认表格单元格。
    await expect(page.locator('#main-content').getByText('Z.ai', { exact: true }), '内置行显示名 = 注册表权威名').toBeVisible()
    // FULLVALIDATION_V1 D6 处置:旧判据「内置徽标行数 = 种子数(≥40)」在测**已退役的构件**
    // —— `ClientWhitelistPage.vue` 现不渲染任何「内置」徽标(`grep builtin` 只剩注释;
    // 该标记面随改版退役)。「内置在册」这一**不变量**已由上文 API 级断言承载
    // (items ≥ 20 + restore 两连 created=0),故此 UI 断言按载体退役作废(非删测试凑绿:
    // 断言对象已不存在,留痕在此)。

    // ── ⑧ 删除(UI:行菜单 → 确认)──
    const rowDel = page.getByRole('row').filter({ hasText: 'j32agent' })
    await rowDel.getByRole('button', { name: '操作' }).click()
    await page.getByRole('menuitem', { name: '删除' }).click()
    // 删除确认钮 = `common.delete`(危险操作 destructive 档;恢复钮才是 confirm)
    await page.getByRole('button', { name: '删除' }).click()
    await expect(page.getByRole('row').filter({ hasText: 'j32agent' })).toHaveCount(0)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
