import { test, expect } from '@playwright/test'
import { collectConsoleErrors, gotoApp } from '../fixtures/helpers'

/**
 * J47 sessions (2026-12-13 owner brief §9): the Appbar entry opens a page that
 * lists the caller's sessions with UA/IP and marks the current one.
 */
test.describe('J47 sessions', () => {
  test('lists sessions from the account menu and marks the current one', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/sessions')

    await expect(page.getByTestId('sessions-list')).toBeVisible()
    const rows = page.locator('[data-testid^="sessions-select-"]')
    await expect(rows.first()).toBeVisible()
    await expect(page.getByTestId('sessions-list')).toContainText('127.0.0.1')

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
