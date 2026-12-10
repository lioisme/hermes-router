import { test, expect } from '@playwright/test'
import { adminToken, adminApi, gotoApp, expectNoRefetch, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J18 行级即时更新(admin,用户启停)。
 * 断言:建户 → 搜索定位 → 行内 Switch 启停零整表重取(D1 范式;写响应快照原位
 * 替换,服务端不再 GET /admin/users)。try/finally 清理删除用户。
 */
test.describe('J18 行级即时更新', () => {
  test('用户行内启停零整表重取', async ({ page }) => {
    const token = await adminToken(page)
    const api = adminApi(page, token)

    const create = await api.post('/api/v1/admin/users', {
      username: 'j18usr', password: 'User#12345', email: 'j18@example.com', email_verified: true,
    })
    expect(create.status(), `建户: ${create.status()}`).toBe(201)
    const uid = (await create.json()).user.id

    const errors = collectConsoleErrors(page)
    try {
      await gotoApp(page, '/console/users')

      // 搜索定位到目标用户(300ms 防抖,服务端 ?q= 下推)
      // 先等这条防抖 GET **落地**,再起「写后零重取」闸;否则它会在闸内完成,
      // 把「搜索请求」误判成「写后整表重取」(全矩阵并发时稳定复现 = 判据时序缺陷)。
      const searchLanded = page.waitForResponse(r =>
        r.request().method() === 'GET'
        && r.url().includes('/api/v1/admin/users?')
        && r.url().includes('q=j18usr'),
      )
      await page.getByPlaceholder('搜索用户名 / 邮箱').fill('j18usr')
      await searchLanded
      const sw = page.getByRole('switch', { name: 'j18usr' })
      await expect(sw).toBeVisible()

      // 启停:零整表重取(写响应快照原位替换,不得出现 GET /admin/users 重拉)
      const guard = expectNoRefetch(page, [/\/admin\/users\?/])
      await sw.click()
      await guard.assert()

      expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
    }
    finally {
      await api.delete(`/api/v1/admin/users/${uid}`)
    }
  })
})
