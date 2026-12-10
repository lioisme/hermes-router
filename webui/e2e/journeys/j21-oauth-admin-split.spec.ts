import { expect, test } from '@playwright/test'
import { adminApi, adminToken, gotoApp } from '../fixtures/helpers'

/**
 * CHROMA_V1 D5(业主要求⑤「第三方平台要求浏览和编辑分离。列表仅展示列表,
 * 编辑时可以编辑每一个配置。另外密钥要求支持查看」)的真机判据。
 *
 * 判据全是业主可见结果,不是符号存在性:
 *  ① 列表页**零输入控件**(旧形态每平台一枚卡里坐三组 Input,读不清也易误改);
 *  ② 点行进编辑页 → 逐字段可编辑,且 Client Secret **默认明文可见**(要求「支持查看」);
 *  ③ 保存后返回列表并在台账里读到新名(与创建态对称,CREST D4 口径)。
 *
 * 夹具 = **自建平台 + 完整凭据**(经管理端 API 落库,再走界面):种子库里没有已配置的
 * 平台,而未配置行保存会撞后端「启用前置校验」400 `oauth_provider_incomplete`
 * (该 400 是**正确的**契约 —— ZENITH D16 为消灭「保存不上」歧义而加)⇒ 拿缺省内置平台
 * 改名 = 断言一个必然失败的操作。停用态 reveal 属后端契约,由
 * `cargo test -p hermes-router-gateway --test contract` 的 chroma 臂钉死,不在真机伪造。
 */
const PROVIDER = 'j21acme'

test.describe('J21 OAuth 治理:列表与编辑分离', () => {
  test('列表零输入控件 + 行内进编辑页 + 密钥默认可见 + 保存返回列表', async ({ page }) => {
    const api = adminApi(page, await adminToken(page))
    // 幂等夹具:一次浏览器启动只跑一遍,但同轮重跑不得因 409 卡住 ⇒ 撞了就 PATCH 复位
    const seeded = {
      provider: PROVIDER,
      display_name: 'J21 初始名',
      client_id: 'cid-j21',
      client_secret: 'sec-j21-visible',
      is_enabled: true,
      config: {
        authorize_url: 'https://acme.example/authorize',
        token_url: 'https://acme.example/token',
        userinfo_url: 'https://acme.example/userinfo',
        scope: 'read',
      },
    }
    const created = await api.post('/api/v1/admin/oauth-providers', seeded)
    expect([201, 409], `建自建平台: ${JSON.stringify(await created.json())}`).toContain(created.status())
    if (created.status() === 409) {
      const reset = await api.patch(`/api/v1/admin/oauth-providers/${PROVIDER}`, {
        display_name: seeded.display_name,
        client_id: seeded.client_id,
        client_secret: seeded.client_secret,
        is_enabled: true,
        config: seeded.config,
      })
      expect(reset.status(), `复位夹具: ${JSON.stringify(await reset.json())}`).toBe(200)
    }

    await gotoApp(page, '/console/oauth')
    // 锚 = 卡自己的 data-testid(OSMIUM D13 把通用设置上移后,「含『第三方平台』的
    // 第一张卡」会选中通用设置卡 ⇒ 文本 + .first() 这种相对锚不当用)
    const list = page.locator('[data-testid="oauth-providers-card"]')
    await expect(list).toBeVisible()
    // ① 列表 = 只读:整张卡内不得有可输入的表单控件(Switch 是动作件,不算输入)
    await expect(list.locator('input:not([role="switch"]), textarea')).toHaveCount(0)

    const row = list.locator(`[data-testid="oauth-row-${PROVIDER}"]`)
    await expect(row).toBeVisible()
    // ①b UNTRISEPTIUM_V1 令③(第一百三十五次业主令)改判:绑定名单独立页退役 ——
    //     行点击去向 = 编辑页(按绑定筛选收敛到用户管理列表;旧「行点击进绑定页」
    //     判据随批改判,IR-10a/b 宪法臂同步退役)。
    await row.click()
    await expect(page).toHaveURL(/\/console\/oauth\/[^/]+\/edit$/)
    await expect(page.locator('[data-slot="card"]').first()).toBeVisible()
    await gotoApp(page, '/console/oauth')

    // ①c 编辑与删除收进「更多」(要求⑩);菜单项仍在册可定位
    await row.locator(`[data-testid="oauth-more-${PROVIDER}"]`).click()
    await page.locator(`[data-testid="oauth-edit-${PROVIDER}"]`).click()

    // ② 编辑页:展示名 + Client ID + Client Secret 三件必在。
    // UNTRIHEXIUM_V1 令④(2026-11-19,改判旧「密文默认明文」):编辑打开即自动
    // reveal **预填**,但**默认掩码**(type=password),点眼睛切换明文 ——
    // 预填值在 DOM value 中可断言(掩码不改变 value)。
    await expect(page).toHaveURL(/\/console\/oauth\/[^/]+\/edit$/)
    await expect(page.locator('#oauth-display-name')).toHaveValue('J21 初始名')
    await expect(page.locator('#oauth-client-id')).toHaveValue('cid-j21')
    const secret = page.locator('#oauth-client-secret')
    await expect(secret).toHaveAttribute('type', 'password')
    await expect(secret).toHaveValue('sec-j21-visible', { timeout: 15_000 })

    // 改展示名 → 保存 → 回列表(③)
    const newName = `改名后平台 ${Date.now() % 100000}`
    await page.locator('#oauth-display-name').fill(newName)
    await page.locator('form button[type="submit"]').click()
    await expect(page).toHaveURL(/\/console\/oauth$/, { timeout: 15_000 })
    await expect(row).toContainText(newName, { timeout: 15_000 })
  })
})
