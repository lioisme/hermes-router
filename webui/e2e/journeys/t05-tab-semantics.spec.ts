import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, loginAs } from '../fixtures/helpers'

/**
 * **T05 Tab 语义**（BROMINE_V1 D8；第八十二次业主令⑨；AC-30…AC-34）。
 *
 * 判据：Tab 点击只改 `?view=`（同界面视图），不改路径；旧 Tab 路径 redirect
 * 到同一宿主；非法 view 回落默认 Tab（不 404、不空屏）。
 */
test.describe('T05 Tab 只能做同界面视图切换', () => {
  test('模型管理：点击 Tab 只改 ?view= ∨ 路径不变 ∨ 旧路径 redirect', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/models')
    await expect(page.getByRole('tab', { name: '平台模型' })).toBeVisible()

    // RADIUM_V1 D7(令③):Tab = 平台模型 / 上游模型;模型目录迁设置「数据」区
    await page.getByRole('tab', { name: '上游模型' }).click()
    await expect(page).toHaveURL(/\/console\/models\?view=upstream$/)
    await expect(page.getByRole('tab', { name: '上游模型' })).toHaveAttribute('aria-selected', 'true')

    // Tab 触发器内部不得是 <a>（同界面视图，不是导航入口）
    const anchors = await page.locator('[role="tab"] a').count()
    expect(anchors, 'Tab 触发器内不得挂 RouterLink（令⑨）').toBe(0)

    // 旧模型目录路径 = 书签腿。S10/G14 改判留痕:UNBIHEXIUM D3(业主令③)把模型
    // 目录迁回模型管理页(纠正反向 IA),本旧路径 redirect 目标随之改为
    // /console/models(原 RADIUM D7 的 settings?view=data 目标已退役)。
    await page.goto('/console/models/catalog')
    await expect(page).toHaveURL(/\/console\/models$/)
    await expect(page.getByRole('tab', { name: '平台模型' })).toHaveAttribute('aria-selected', 'true')

    // 旧 Tab 路径 = 书签腿
    await page.goto('/console/models/platform')
    await expect(page).toHaveURL(/\/console\/models\?view=platform$/)
    await expect(page.getByRole('tab', { name: '平台模型' })).toHaveAttribute('aria-selected', 'true')

    // 非法 view 回落默认，不 404
    await page.goto('/console/models?view=bogus')
    await expect(page.getByRole('tab', { name: '平台模型' })).toHaveAttribute('aria-selected', 'true')
    await expect(page.locator('#app')).toBeVisible()

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  test('识别管理：客户端/厂商 = 同宿主两 Tab（旧两路径 redirect）', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/identification')
    await expect(page.getByRole('tab', { name: '客户端识别' })).toBeVisible()
    await page.getByRole('tab', { name: '模型厂商识别' }).click()
    await expect(page).toHaveURL(/\/console\/identification\?view=vendor$/)
    await expect(page.getByRole('tab', { name: '模型厂商识别' })).toHaveAttribute('aria-selected', 'true')
    await page.getByRole('tab', { name: '客户端识别' }).click()
    await expect(page).toHaveURL(/\/console\/identification\?view=client$/)

    await page.goto('/console/model-vendor-rules')
    await expect(page).toHaveURL(/\/console\/identification\?view=vendor$/)
    await expect(page.getByRole('tab', { name: '模型厂商识别' })).toHaveAttribute('aria-selected', 'true')
  })
})
