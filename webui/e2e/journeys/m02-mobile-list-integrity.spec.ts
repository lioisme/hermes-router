import { expect, test, type Page } from '@playwright/test'
import { env, gotoApp, loginAs } from '../fixtures/helpers'

/**
 * THORIUM_V1 D5(第八十九次业主令④⑥):移动列表完整性旅程(m02)。
 *
 * 判据(结果级,取证册 `docs/thorium-mobile-forensics.md` 的机判化):
 *  (i)  **零细竖线**:卡片档(容器 <46rem)内 checkbox/switch 控件渲染宽 ≥ 12px
 *       (TF-01 真凶 = StackTable `> .flex` 通配把 CheckboxRoot 压成 border 合计
 *       2×16 竖条;修复 = `:not([data-slot=…])` 排除。本判据 = 回潮即红);
 *  (ii) **零可见空伪元素**:卡片档格的键名伪元素 `content ≠ none ∧ display ≠ none`
 *       时必须有非空 `data-col-label`(TF-02 检测器口径:content∧display 双判);
 *  (iii) **Uptime Tracker 移动同显**(令④;/models 移动档经 NOBELIUM D5/D6 改为
 *       StackTable 卡片档,UptimeBars 仍随行内嵌;「简单的圆点」回潮 = 红);
 *  (iv) 375 档页级零横滚(HORIZON 契约续守)。
 */

const BASE = 375

async function scanControls(page: Page) {
  return page.evaluate(() => {
    const thin: string[] = []
    document.querySelectorAll('[data-slot=checkbox], [data-slot=switch]').forEach((el) => {
      const w = el.getBoundingClientRect().width
      if (w === 0) return // display:none(折叠面/隐藏档)不计
      if (w < 12) {
        const label = el.closest('[data-testid]')?.getAttribute('data-testid')
          ?? el.getAttribute('aria-label') ?? el.tagName.toLowerCase()
        thin.push(`${label}:${w.toFixed(1)}px`)
      }
    })
    return thin
  })
}

async function scanEmptyPseudo(page: Page) {
  return page.evaluate(() => {
    const bad: string[] = []
    document.querySelectorAll('[data-stack-table] [data-slot=table-cell]').forEach((c) => {
      const bf = getComputedStyle(c, '::before')
      // 检测器口径(THORIUM D5 修正):content ∧ display 双判 —— display:none 的
      // 伪元素不可见,不构成缺陷(KvRow 豁免形态)。
      if (bf.display === 'none' || !bf.content || bf.content === 'none' || bf.content === '""') return
      const lbl = c.getAttribute('data-col-label')
      const disp = c.getAttribute('data-col-display')
      if ((lbl == null || lbl === '') && !['identity', 'icon', 'control', 'action'].includes(disp ?? '') && !c.hasAttribute('data-col-check')) {
        bad.push(c.textContent?.trim().slice(0, 24) ?? '(empty)')
      }
    })
    return bad
  })
}

test.describe('m02 移动列表完整性(THORIUM 令④⑥)', () => {
  test.use({ viewport: { width: BASE, height: 812 } })

  test('管理端三面:零细竖线 + 零可见空伪元素 + 页级零横滚', async ({ page }) => {
    await loginAs(page, env.users.admin, env.users.adminPassword, '/console/users')
    for (const path of ['/console/users', '/console/models?view=platform', '/console/identification']) {
      await gotoApp(page, path)
      await page.waitForLoadState('load')
      await page.waitForTimeout(800)
      const thin = await scanControls(page)
      expect(thin, `${path} 细竖线(控件被压 <12px,TF-01 回潮):${thin.join('; ')}`).toEqual([])
      const pseudo = await scanEmptyPseudo(page)
      expect(pseudo, `${path} 可见空伪元素(键名缺失格):${pseudo.join('; ')}`).toEqual([])
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
      expect(overflow, `${path} 页级横滚 ${overflow}px`).toBeLessThanOrEqual(2)
    }
  })

  test('模型目录移动卡:Uptime Tracker 同显(非圆点)', async ({ page }) => {
    await loginAs(page, env.users.user, env.users.password, '/models')
    await gotoApp(page, '/models')
    await page.waitForLoadState('load')
    await page.waitForTimeout(1000)
    // NOBELIUM D5/D6:五段式移动卡退役 —— /models 统一 StackTable 卡片档
    // (容器 <46rem);UptimeBars 仍随行内嵌,判据本体不变。
    const rows = page.locator('[data-stack-table] [data-slot=table-body] [data-slot=table-row]')
    const mobile = page.locator('[data-testid="mobile-card-list"]')
    const useMobile = await mobile.count() > 0 && await mobile.first().isVisible().catch(() => false)
    const scope = useMobile ? mobile.first() : rows.first()
    const rowCount = useMobile ? await mobile.count() : await rows.count()
    expect(rowCount, '/models 移动档应渲染移动卡片或 StackTable 卡片档').toBeGreaterThan(0)
    const first = scope
    await expect(first.locator('.uptime-bars, [data-testid="uptime-bars"]').first()).toBeVisible()
    const dots = await first.locator('span.size-2.rounded-full').count()
    expect(dots, '移动卡状态位不应回潮为圆点(uptime 槽在位时圆点退位)').toBe(0)
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
    expect(overflow).toBeLessThanOrEqual(2)
  })
})
