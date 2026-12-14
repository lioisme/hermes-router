import { expect, test, type Page } from '@playwright/test'
import { appRoutes, gotoApp } from '../fixtures/helpers'

/**
 * MAGNESIUM_V1 D6(业主令④⑥):移动排版全量矩阵。
 *
 * 与 m01 的分工:
 *  * m01 = 几何(页级横滚 / 单元格溢出与重叠 / 横滚债务登记);
 *  * m06 = **排版质量**:筛选器移动档满宽、可见静默裁切、顶栏单行恒高、
 *    浮层不越视口。
 *
 * 判据全部结果级(量盒/量计算样式),不量组件名;320/375/430 三档 × 全路由。
 */

const VIEWPORTS = [
  { width: 320, height: 568 },
  { width: 375, height: 812 },
  { width: 430, height: 932 },
]

interface Audit {
  overflow: number
  clips: string[]
  filterWidths: string[]
  headerHeight: number | null
  crumb: { whiteSpace: string, textOverflow: string } | null
}

async function audit(page: Page): Promise<Audit> {
  return page.evaluate(() => {
    const clips: string[] = []
    const filterWidths: string[] = []
    const SKIP = new Set(['svg', 'path', 'g', 'img', 'video', 'canvas', 'input', 'textarea',
      'select', 'iframe', 'pre', 'code', 'script', 'style'])
    for (const node of document.querySelectorAll('body *')) {
      if (!(node instanceof HTMLElement)) continue
      const el = node
      if (!el.getClientRects().length) continue
      if (el.classList.contains('sr-only') || el.closest('.sr-only')) continue
      const tag = el.tagName.toLowerCase()
      if (SKIP.has(tag)) continue
      if (el.dataset.hscroll !== undefined) continue
      const cs = getComputedStyle(el)
      if (cs.overflowX !== 'hidden' && cs.overflowX !== 'clip') continue
      if (el.scrollWidth <= el.clientWidth + 2) continue
      if (cs.textOverflow === 'ellipsis') continue
      if (el.closest('[data-truncated]') || el.querySelector('[data-truncated], .truncate')) continue
      // 只判**自身直接文本**溢出;容器祖先的 textContent 不归因。
      const direct = [...el.childNodes].some(n => n.nodeType === Node.TEXT_NODE && (n.textContent ?? '').trim())
      if (!direct) continue
      clips.push(`${tag}.${String(el.className).slice(0, 48)}:${el.scrollWidth}/${el.clientWidth}`)
    }

    for (const bar of document.querySelectorAll('[data-testid="filter-bar"]')) {
      if (!(bar instanceof HTMLElement) || !bar.getClientRects().length) continue
      const bw = bar.getBoundingClientRect().width
      for (const c of bar.querySelectorAll('[data-slot="select-trigger"], input')) {
        if (!(c instanceof HTMLElement) || !c.getClientRects().length) continue
        const w = c.getBoundingClientRect().width
        if (w < bw - 12) filterWidths.push(`${c.tagName.toLowerCase()}:${w.toFixed(1)}/${bw.toFixed(1)}`)
      }
    }

    const header = document.querySelector('header')
    const crumb = document.querySelector('[data-testid="breadcrumb-current"]')
    // testid 挂在 BreadcrumbItem(li) 上;单行/省略在内部的 BreadcrumbPage(span)。
    const crumbEl = crumb?.querySelector('[data-slot="breadcrumb-page"]') ?? crumb
    return {
      overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      clips,
      filterWidths,
      headerHeight: header ? header.getBoundingClientRect().height : null,
      crumb: crumbEl
        ? {
            whiteSpace: getComputedStyle(crumbEl).whiteSpace,
            textOverflow: getComputedStyle(crumbEl).textOverflow,
          }
        : null,
    }
  })
}

for (const vp of VIEWPORTS) {
  test.describe(`viewport ${vp.width}x${vp.height}`, () => {
    test.use({ viewport: vp })

    test('全路由排版矩阵:零静默裁切 / 筛选器满宽 / 顶栏单行恒高', async ({ page }) => {
      expect(appRoutes().length, '路由矩阵下限(缩水即覆盖丢失)').toBeGreaterThanOrEqual(30)
      test.setTimeout(300_000)
      const failures: string[] = []
      let filterBars = 0
      let crumbs = 0

      for (const route of appRoutes()) {
        await gotoApp(page, route)
        await page.waitForLoadState('load')
        await page.waitForTimeout(400)
        const a = await audit(page)
        if (a.overflow > 2) failures.push(`${route} 页级横滚 ${a.overflow}px`)
        for (const c of a.clips) failures.push(`${route} 静默裁切 ${c}`)
        for (const w of a.filterWidths) failures.push(`${route} 筛选控件未满宽 ${w}`)
        filterBars += await page.locator('[data-testid="filter-bar"]').count()
        if (a.headerHeight !== null && Math.abs(a.headerHeight - 48) > 1) {
          failures.push(`${route} 顶栏高度 ${a.headerHeight.toFixed(1)}px(应 48)`)
        }
        if (a.crumb) {
          crumbs += 1
          if (a.crumb.whiteSpace !== 'nowrap' || a.crumb.textOverflow !== 'ellipsis') {
            failures.push(`${route} 当前页标题未单行省略(${a.crumb.whiteSpace}/${a.crumb.textOverflow})`)
          }
        }
      }

      // 自证下限:判据必须真的量到筛选器与面包屑,否则「零违规」只是扫描面为空。
      expect(filterBars, '筛选行采集下限').toBeGreaterThanOrEqual(8)
      expect(crumbs, '面包屑采集下限').toBeGreaterThanOrEqual(10)
      expect(failures, failures.join('\n')).toEqual([])
    })
  })
}

test.describe('用户分析 Tab 移动档', () => {
  test.use({ viewport: { width: 320, height: 568 } })

  test('320 档:零页级横滚 / 零静默裁切 / 筛选行满宽', async ({ page }) => {
    await gotoApp(page, '/console/users?view=email')
    await page.waitForLoadState('load')
    await page.waitForTimeout(700)
    const a = await audit(page)
    expect(a.overflow, `页级横滚 ${a.overflow}px`).toBeLessThanOrEqual(2)
    expect(a.clips, a.clips.join('\n')).toEqual([])
    expect(a.filterWidths, a.filterWidths.join('\n')).toEqual([])
    if (a.crumb) {
      expect(a.crumb.whiteSpace).toBe('nowrap')
      expect(a.crumb.textOverflow).toBe('ellipsis')
    }
  })
})

test.describe('触控目标 ≥44×44（HIG）', () => {
  test.use({ viewport: { width: 375, height: 812 }, hasTouch: true, isMobile: true })

  test('全路由按钮热区不得小于 44', async ({ page }) => {
    test.setTimeout(300_000)
    const failures: string[] = []
    let measured = 0
    for (const route of appRoutes()) {
      await gotoApp(page, route)
      await page.waitForLoadState('load')
      await page.waitForTimeout(250)
      const small = await page.evaluate(() => {
        const out: string[] = []
        const nodes = document.querySelectorAll('button,[role="button"],a[data-slot="button"]')
        for (const node of nodes) {
          if (!(node instanceof HTMLElement)) continue
          if (!node.getClientRects().length) continue
          // Switch/Checkbox 的命中区由 `::after` 扩到 44(几何盒仍是控件本体);
          // 吐司关闭钮是瞬态通知的附属动作,不占首屏主操作位。
          if (node.matches('[data-slot="switch"],[data-slot="checkbox"]')) continue
          if (node.closest('[data-sonner-toaster]')) continue
          const cs = getComputedStyle(node)
          if (cs.visibility === 'hidden' || cs.display === 'none') continue
          const r = node.getBoundingClientRect()
          if (r.width === 0 || r.height === 0) continue
          if (r.width < 43 || r.height < 43) {
            out.push(`${node.tagName.toLowerCase()}.${String(node.className).slice(0, 36)}:${r.width.toFixed(0)}x${r.height.toFixed(0)}`)
          }
        }
        return out
      })
      measured += await page.locator('button,[role="button"],a[data-slot="button"]').count()
      for (const item of small) failures.push(`${route} ${item}`)
    }
    expect(measured, '触控目标采集下限（0 = 扫描面空转）').toBeGreaterThanOrEqual(100)
    expect(failures, `小于 44×44 的触控目标:\n${failures.join('\n')}`).toEqual([])
  })
})

test.describe('桌面筛选单行', () => {
  for (const vp of [{ width: 1440, height: 900 }, { width: 1280, height: 800 }]) {
    test.describe(`${vp.width}x${vp.height}`, () => {
      test.use({ viewport: vp })

      test('模型目录筛选行保持一行', async ({ page }) => {
        await gotoApp(page, '/models')
        await page.waitForLoadState('load')
        await page.waitForTimeout(400)
        const box = await page.evaluate(() => {
          const bar = document.querySelector('[data-testid="filter-bar"]')
          if (!(bar instanceof HTMLElement)) return null
          const tops = [...bar.children]
            .filter(el => el instanceof HTMLElement && el.getClientRects().length > 0)
            .map(el => Math.round(el.getBoundingClientRect().top))
          return { count: tops.length, distinct: new Set(tops).size }
        })
        expect(box, '模型目录筛选行缺失').not.toBeNull()
        expect(box!.count, '筛选行控件数').toBeGreaterThanOrEqual(6)
        expect(box!.distinct, '筛选行折行(控件顶边不一致)').toBe(1)
      })
    })
  }
})

test.describe('浮层宽度不越视口', () => {
  test.use({ viewport: { width: 320, height: 568 } })

  test('公告中心与调试台参数浮层 ≤ 视口 - 2rem', async ({ page }) => {
    await gotoApp(page, '/usage')
    await page.getByTestId('announcement-bell').click()
    const center = page.getByTestId('announcement-center')
    await expect(center).toBeVisible()
    const centerBox = await center.boundingBox()
    expect(centerBox!.width).toBeLessThanOrEqual(320 - 32 + 1)
    await page.keyboard.press('Escape')

    await gotoApp(page, '/playground')
    await page.getByTestId('pg-params').click()
    const popover = page.locator('[data-slot="popover-content"]:visible').first()
    await expect(popover).toBeVisible()
    const popBox = await popover.boundingBox()
    expect(popBox!.width).toBeLessThanOrEqual(320 - 32 + 1)
  })
})
