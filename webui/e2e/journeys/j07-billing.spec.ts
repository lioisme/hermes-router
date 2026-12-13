import { test, expect } from '@playwright/test'
import { gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J7 账单(user)。
 * 断言:区间档(7d 缺省)与模型筛选可见;日志行可达;点击行弹出详情对话框
 * (STRATUM Q4:标题 = 「调用详情」,裸 `#id` 随该令退役;弹窗为**完整信息面**),
 * 全程零控制台错误。
 */
test.describe('J7 账单明细', () => {
  test('区间/筛选/行详情对话框', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/billing')

    await expect(page.getByTestId('billing-range-filter')).toHaveText(/7/)
    await expect(page.getByTestId('billing-model-filter')).toBeVisible()

    const row = page.getByTestId('model-call-row').first()
    await expect(row).toBeVisible()
    await row.click()

    const dlg = page.getByRole('dialog')
    await expect(dlg).toBeVisible()
    // 旧断言 `toContainText('#')` 钉的是「标题 = 裸内部编号」,已被业主要求③ + Q4 否决
    await expect(dlg.locator('h2').first()).toContainText('调用详情')
    // 要求③:弹窗 = 对用户有意义的全集(名 + 值成对出现,禁再只留两行)
    const body = await dlg.locator('[data-slot="kv-row"]').allInnerTexts()
    const joined = body.join('\n')
    // 词表按界面实际用词(与账单表头同源:`billing.columnModel` = 「模型」;PROMETHIUM_V1 D2),
    // Token 四指标名吃 `TOKEN_SERIES`(全部/输入/输出/缓存);
    // EUROPIUM_V1 D7(令③):客户端 IP → `IP`(详情面同名词条一并收口)。
    for (const label of ['时间', '模型', 'Key', '状态', '全部', '输入', '输出', '缓存', '延迟', 'IP']) {
      expect(joined, `账单详情弹窗缺「${label}」行:\n${joined}`).toContain(label)
    }
    // IODINE_V1 D4（令②）：金额只显示「应付/实付」或「应收/实收」，不再出现泛化「费用」行。
    const dlgText = (await dlg.innerText()).replace(/\s+/g, ' ')
    expect(dlgText, `账单详情缺金额对:\n${dlgText}`).toMatch(/(应付.*实付)|(应收.*实收)/)
    expect(dlgText, '金额不得回潮为泛化「费用」单行').not.toMatch(/费用\s*\$/)
    // Q4 边界:上游归因与内部编号不上用户面
    expect(joined, `用户面出现上游归因/内部编号:\n${joined}`).not.toMatch(/channel_id|physical_model_id|credential_id/)

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
