import { expect, test } from '@playwright/test'
import { randomUUID } from 'node:crypto'
import { apiLogin, collectConsoleErrors, env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * RADIUM_V1 D12 → ACTINIUM_V1 D12 改判 → **PROTACTINIUM_V1 D12 改判**（WO-90 令②③④）。
 *
 * 判据（**DUBNIUM_V1 D5(第一百零二次业主令⑤)改判**：实例界面 = 表格列表，
 *  与其他管理页同宿主 StackTable；`ProviderCard` 退役）：
 *  ① `/console/providers` = 表格台账（`provider-table`）∧ 行数 ≥ 1 ∧ 零控制台错误；
 *  ② **三独立界面**（令④）：`/config` `/models` `/credentials` 各自独立挂载
 *     （互不共宿 Tab）；旧 `?view=` 深链与 `/console/provider-instances/*` 重定向全覆盖；
 *  ③ 卡片交互（AMERICIUM D6 令⑥ → FERMIUM_V1 令⑤改判）：**卡体不可点**；
 *     「更多」菜单四项 = 编辑 / 删除 / 模型管理 / 凭证管理（业主逐字序，
 *     Settings 图标退役）；页头跨面入口（ProviderSurfaceNav）同批退役；
 *  ④ 新建页：驱动卡**整卡可点**（零卡内按钮）→ `?driver=` 配置态；
 *     配置态与编辑态**同一件表单**（`data-testid=provider-config-form`，结构同形）；
 *  ⑤ 多 BaseURL：接入点池可增行、可排序、**内置行与手工行同权（可编辑，D2 令②）**；
 *     保存后条数守恒；
 *  ⑥ 用户域唯一凭据面：`/credentials` 可达，提交的凭据可见，详情页可达。
 */
const PROVIDER_ID = env.instances.a

test.describe('PROTACTINIUM 提供商 IA（三独立界面 + 卡片交互）', () => {
  test('提供商卡片页可达且零控制台错误', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers')
    await expect(page).toHaveURL(/\/console\/providers$/)
    await expect(page.locator('[data-testid="provider-table"]')).toBeVisible()
    // DUBNIUM_V1 D5(令⑤):表格台账;动作 = 行尾「更多」菜单 + 行内接收凭证开关
    await expect(page.locator('[data-testid^="provider-more-"]').first()).toBeVisible()
    // WO-166 令②:列表行内不再有 is_public 开关(只读徽标;切换入口 = 配置表单);
    // 行内仍保留实例启停开关。
    await expect(page.locator('[data-testid^="provider-active-"]').first()).toBeVisible()
    await expect(page.locator('[data-testid^="provider-config-"]')).toHaveCount(0)
    await expect(page.locator('[data-testid^="provider-models-"]')).toHaveCount(0)
    // 台账与其他管理页同宿主(全站唯一表格宿主)
    await expect(page.locator('#main-content table').first()).toBeVisible()
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('三面 = 三个完全独立界面(令④)+ 旧深链重定向全覆盖', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers')
    // 新路径各自独立挂载
    for (const face of ['config', 'models', 'credentials'] as const) {
      await gotoApp(page, `/console/providers/${PROVIDER_ID}/${face}`)
      await expect(page).toHaveURL(new RegExp(`/console/providers/${PROVIDER_ID}/${face}$`))
      await expect(page.locator('#main-content')).toBeVisible()
      // Tab 聚合宿主退役:三面页面内零 tablist
      await expect(page.locator('[role="tablist"]')).toHaveCount(0)
    }
    // 实例根路径 → 凭证面(令④落点)
    await gotoApp(page, `/console/providers/${PROVIDER_ID}`)
    await expect(page).toHaveURL(new RegExp(`/console/providers/${PROVIDER_ID}/credentials$`))
    // 旧 ?view= 深链 → 独立界面
    await gotoApp(page, `/console/providers/${PROVIDER_ID}?view=config`)
    await expect(page).toHaveURL(new RegExp(`/console/providers/${PROVIDER_ID}/config$`))
    // 旧 provider-instances 书签腿
    await gotoApp(page, `/console/provider-instances/${PROVIDER_ID}/models`)
    await expect(page).toHaveURL(new RegExp(`/console/providers/${PROVIDER_ID}/models$`))
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('三面返回 = 提供商列表(令⑧;BERKELIUM D9 钉死)', async ({ page }) => {
    // 业主令⑧:「编辑配置界面返回后是提供商列表而不是凭证管理界面」——
    // 三面 PageHeader back-to 均指向 /console/providers,本用例锁死该事实
    // (旧观感病灶 = 配置页头部带旋转箭头的「凭证管理」跨链,已降级为纯文字链接)。
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers')
    for (const face of ['config', 'models', 'credentials'] as const) {
      await gotoApp(page, `/console/providers/${PROVIDER_ID}/${face}`)
      await page.locator('#main-content a[href="/console/providers"]').first().click()
      await expect(page).toHaveURL(/\/console\/providers$/)
    }
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('卡片交互:四动作全在「更多」菜单(WO-120 令①:凭证管理/模型管理/编辑/删除)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers')
    const openMenu = async () => {
      await page.locator('[data-testid^="provider-more-"]').first().click()
    }
    // 菜单四项 = 业主逐字序「凭证管理、模型管理、编辑、删除」(WO-120 令①,
    // 覆盖 FERMIUM D4 的「编辑、删除、模型管理、凭证管理」);
    // 图标门禁(icon-consistency)守 RowActionItem.icon 必填,词面在此钉。
    await openMenu()
    const actions = page.locator('[role="menuitem"]')
    await expect(actions).toHaveCount(4)
    const menuText = await actions.allTextContents()
    expect(menuText.map(s => s.trim())).toEqual(['凭证管理', '模型管理', '编辑', '删除'])
    // 删除项在菜单内(destructive 变体,不点击)
    await expect(page.locator('[data-action="delete"]')).toBeVisible()
    await page.keyboard.press('Escape')
    // 编辑(原「配置」项改判;Settings 图标退役)
    await openMenu()
    await page.locator('[data-action="edit"]').click()
    await expect(page).toHaveURL(/\/config$/)
    await expect(page.locator('#main-content')).toBeVisible()
    // 凭证管理
    await gotoApp(page, '/console/providers')
    await openMenu()
    await page.locator('[data-action="credentials"]').click()
    await expect(page).toHaveURL(/\/credentials$/)
    await expect(page.locator('#main-content')).toBeVisible()
    // 模型管理
    await gotoApp(page, '/console/providers')
    await openMenu()
    await page.locator('[data-action="models"]').click()
    await expect(page).toHaveURL(/\/models$/)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('配置态可见性开关:关→开往返(AMERICIUM D8 令⑧;WO-166 令②归配置表单)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const configUrl = `/console/providers/${PROVIDER_ID}/config`
    const waitSave = () => page.waitForResponse(response => response.request().method() === 'PATCH'
      && new URL(response.url()).pathname === `/api/v1/admin/provider-instances/${PROVIDER_ID}`)
    await loginAs(page, env.users.admin, env.users.adminPassword, configUrl)
    const sw = page.locator('#provider-public-access')
    await expect(sw).toHaveAttribute('data-state', 'checked')
    await sw.click()
    await expect(sw).toHaveAttribute('data-state', 'unchecked')
    const first = waitSave()
    await page.getByRole('button', { name: '保存' }).click()
    expect((await first).status()).toBe(200)
    // 保存成功回列表;重新进入配置页核对回填态。
    await gotoApp(page, configUrl)
    await expect(page.locator('#provider-public-access')).toHaveAttribute('data-state', 'unchecked')
    await page.locator('#provider-public-access').click()
    const second = waitSave()
    await page.getByRole('button', { name: '保存' }).click()
    expect((await second).status()).toBe(200)
    await gotoApp(page, configUrl)
    await expect(page.locator('#provider-public-access')).toHaveAttribute('data-state', 'checked')
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('新建提供商 = 整卡可点 → 同一配置表单 → 单一返回(令①③④)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers/new')
    await expect(page.locator('[data-testid="driver-grid"]')).toBeVisible()
    const cards = page.locator('[data-testid="driver-grid"] a[href*="?driver="]')
    expect(await cards.count(), '驱动卡必须是链接').toBeGreaterThan(0)
    // 卡内零按钮(旧「选择此驱动」标志已退役)
    expect(await page.locator('[data-testid="driver-grid"] button').count()).toBe(0)

    // 整卡点击 = 一次导航(V66);选择态住 URL
    await cards.first().click()
    await expect(page).toHaveURL(/\/console\/providers\/new\?driver=/)
    const form = page.locator('[data-testid="provider-config-form"]')
    await expect(form).toBeVisible()
    await expect(form).toHaveAttribute('data-mode', 'create')
    await expect(page.locator('[role="dialog"]')).toHaveCount(0)

    // 令④:恰一枚返回入口,且回到驱动选择面
    const back = page.locator('[data-testid="page-back"]')
    await expect(back).toHaveCount(1)
    await back.click()
    await expect(page).toHaveURL(/\/console\/providers\/new$/)
    await expect(page.locator('[data-testid="driver-grid"]')).toBeVisible()
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('接入点池:增行/排序/内置行同权可编辑 + 保存后条数守恒(D2 令②+D3)', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword,
      `/console/providers/${PROVIDER_ID}/config`)
    const pool = page.locator('[data-testid="endpoint-pool"]')
    await expect(pool).toBeVisible()

    const before = await page.locator('[data-testid^="endpoint-row-"]').count()
    expect(before, '提供商必须至少有一条接入点').toBeGreaterThan(0)

    // 新增一行 + 填地址
    await pool.getByTestId('endpoint-add').click()
    const added = page.locator(`[data-testid="endpoint-row-${before}"]`)
    await expect(added).toBeVisible()
    await added.locator('input[id^="endpoint-url-"]').fill(
      `https://e2e-${env.runId}-${randomUUID().slice(0, 8)}.example/v1`,
    )

    // 保存 → 条数 +1 守恒(旧形态会把池塌成 1 条)
    const saved = page.waitForResponse(response => response.request().method() === 'PATCH'
      && new URL(response.url()).pathname === `/api/v1/admin/provider-instances/${PROVIDER_ID}`)
    await page.getByTestId('provider-config-submit').click()
    expect((await saved).status()).toBe(200)
    await gotoApp(page, `/console/providers/${PROVIDER_ID}/config`)
    await expect.poll(async () => page.locator('[data-testid^="endpoint-row-"]').count(), {
      message: '保存后接入点条数必须守恒(不得塌缩)',
    }).toBe(before + 1)

    // D2 令②:内置行与手工行同权 —— 地址输入可用(锁定态退役)
    const builtinRows = page.locator('[data-testid^="endpoint-row-"][data-builtin]')
    if (await builtinRows.count() > 0) {
      await expect(builtinRows.first().locator('input[id^="endpoint-url-"]')).toBeEnabled()
    }
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('S07 跨仓三家驱动仍注册、五语随行且新建卡可达', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const { access_token } = await apiLogin(page, env.users.admin, env.users.adminPassword)
    const response = await page.request.get('/api/v1/admin/provider-drivers', {
      headers: { Authorization: `Bearer ${access_token}` },
    })
    expect(response.status(), await response.text()).toBe(200)
    const { drivers } = await response.json() as { drivers: Array<{ name: string, credential_acquisition: string[], tags: string[], i18n: string }> }
    for (const name of ['custom', 'openai', 'deepseek']) {
      const matches = drivers.filter(driver => driver.name === name)
      expect(matches).toHaveLength(1)
      expect(Object.keys(JSON.parse(matches[0]!.i18n)).sort()).toEqual(['en', 'ja', 'ko', 'pt', 'zh'])
    }
    expect(drivers.find(driver => driver.name === 'custom')!.credential_acquisition).toEqual(['api_key'])
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/providers/new')
    for (const name of ['custom', 'openai', 'deepseek']) {
      await expect(page.locator(`[data-testid="driver-grid"] a[href$="?driver=${name}"]`)).toHaveCount(1)
    }
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('编辑态与新建态是同一件配置表单(令③「一模一样」)', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword,
      `/console/providers/${PROVIDER_ID}/config`)
    const editForm = page.locator('[data-testid="provider-config-form"]')
    await expect(editForm).toBeVisible()
    await expect(editForm).toHaveAttribute('data-mode', 'edit')
    // AMERICIUM D5(令⑤):单卡内分区,恰一枚 Card
    await expect(editForm.locator('[data-slot="card"]')).toHaveCount(1)
    // 同一件:同样的字段 id / 接入点池 / 提交位(零第二实现)
    await expect(page.locator('#provider-display-name')).toBeVisible()
    await expect(page.locator('[data-testid="endpoint-pool"]')).toBeVisible()
    await expect(page.getByTestId('provider-config-submit')).toHaveCount(1)
  })

  test('用户域唯一凭据面：提交 → 列表 → 详情', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    const { access_token } = await apiLogin(page, env.users.user, env.users.password)
    const headers = { Authorization: `Bearer ${access_token}` }
    const submit = await page.request.post(
      `/api/v1/provider-instances/${PROVIDER_ID}/credentials`,
      { headers, data: { label: `e2e-radium-${env.runId}`, api_key: 'e2e-radium-key' } },
    )
    expect(submit.status(), await submit.text()).toBe(201)
    const list = await page.request.get('/api/v1/provider-credentials', { headers })
    expect(list.status()).toBe(200)
    // DUBNIUM_V1 D4:列表 DTO `id` = 专业 ID(`crd_` uid)——详情路由即按 uid 寻址。
    const rows = (await list.json()).provider_credentials as Array<{ id: string, label: string }>
    const credentialId = rows.find(r => r.label === `e2e-radium-${env.runId}`)?.id
    expect(credentialId, '提交后必须能读到本人凭据(uid 轨)').toMatch(/^crd_/)

    await loginAs(page, env.users.user, env.users.password, '/credentials')
    await expect(page).toHaveURL(/\/credentials$/)
    await expect(page.locator('#main-content')).toBeVisible()
    // 旧实例目录页只做 redirect（唯一凭据面 = /credentials）
    await gotoApp(page, '/provider-instances')
    await expect(page).toHaveURL(/\/credentials$/)

    await gotoApp(page, `/credentials/${credentialId}`)
    await expect(page).toHaveURL(new RegExp(`/credentials/${credentialId}`))
    await expect(page.locator('#main-content')).toBeVisible()
    // UNQUADNILIUM_V1 批修:凭证详情的余额能力探测(WO-137③/O-102「409 安静隐藏」
    // 设计:用户面无驱动能力目录,直接调余额端点探活)对无额度腿驱动必然产生一条
    // 浏览器**网络层** console 记录(非应用异常/非未处理拒绝)。收域剔除该已知预期
    // 409 一条,其余控制台错误仍然必红。
    const idx409 = errors.findIndex((e) => e.includes('409 (Conflict)'))
    if (idx409 >= 0) errors.splice(idx409, 1)
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
