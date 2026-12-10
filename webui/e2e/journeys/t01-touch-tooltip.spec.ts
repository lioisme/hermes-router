import { expect, test } from '@playwright/test'
import { loginAs } from '../fixtures/helpers'

/**
 * OBSIDIAN_V2 D9/D11(业主要求⑪)—— 触屏浮层可达性。
 *
 * 为什么必须是独立 project:reka-ui 的 `TooltipTrigger` 对 `pointerType === 'touch'`
 * 直接 return(源码 `dist/Tooltip/TooltipTrigger.js`),桌面鼠标 project 无论怎么
 * `hover()` 都测不到业主所见的那一半症状「有些地方移动端是无法调出」。
 * 本 spec 只在 `hasTouch` 的触摸 project 下执行(首条断言自证设备形态,防空转)。
 *
 * 判据取向 = 业主可见结果:轻点能不能出、出的是不是全值、点外面能不能收。
 */
const tip = (page: import('@playwright/test').Page) => page.locator('[role=tooltip]').last()

/** 列索引以表头文案为准，避免列增删后硬编码 nth 漂移。 */
async function columnIndex(page: import('@playwright/test').Page, label: RegExp): Promise<number> {
  const headers = page.locator('table thead th')
  const texts = await headers.allInnerTexts()
  const index = texts.findIndex(text => label.test(text))
  expect(index, `列「${label}」未找到: ${texts.join(' | ')}`).toBeGreaterThanOrEqual(0)
  return index
}


test.describe('t01 触屏浮层可达(要求⑪)', () => {
  test('设备形态自证:触摸 project 才有本 spec', ({ hasTouch }) => {
    expect(hasTouch, 't01 必须跑在 hasTouch 的 project(否则本判据空转)').toBe(true)
  })

  test('Token 列轻点出四指标全值,点外收合', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    // 列序演进频繁（方向/状态/用户列增删）⇒ 以表头 Token 文案定位，不再硬编码 nth。
    const tokenCol = await columnIndex(page, /Token/i)
    const cell = page.locator('table tbody tr').first().locator('td').nth(tokenCol)
    await expect(cell).toBeVisible()
    // 15D D15:触发器 = 右侧独立信息图标(非整格)⇒ 瞄准触发器
    await cell.locator('[data-slot="tooltip-trigger"]').tap()
    const t = tip(page)
    await expect(t, '轻点 Token 单元格必须浮现明细浮层').toBeVisible({ timeout: 4000 })
    const text = (await t.textContent()) ?? ''
    for (const label of ['全部', '输入', '输出', '缓存']) {
      expect(text, `触屏浮层缺「${label}」:${text}`).toContain(label)
    }
    // 点外收合(旧形态单向 open 无关闭路径 ⇒ 触屏「开了关不掉」)
    await page.locator('main').tap({ position: { x: 4, y: 4 } })
    await expect(t, '点外必须收合').toBeHidden({ timeout: 4000 })
  })

  test('延迟列轻点出延迟与首字两行,无机制旁白', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/billing')
    // 列序演进频繁 ⇒ 以表头延迟文案定位，不再硬编码 nth。
    const latencyCol = await columnIndex(page, /延迟|Latency/i)
    const cell = page.locator('table tbody tr').first().locator('td').nth(latencyCol)
    // EUROPIUM_V1 D3(令②):格内**恒双行**(首字行 + 耗时行;耗时缺失走占位破折号)
    const cellText = ((await cell.textContent()) ?? '').trim()
    expect(cellText, `延迟格应为双行(含首字/耗时标签):${cellText}`).toContain('首字')
    expect(cellText, `延迟格应为双行(含耗时行):${cellText}`).toContain('耗时')
    // 15D D15/D11:触发器 = 行内数字串(非整格)⇒ 瞄准触发器
    await cell.locator('[data-slot="tooltip-trigger"]').tap()
    const t = tip(page)
    await expect(t, '轻点延迟单元格必须浮现明细').toBeVisible({ timeout: 4000 })
    const text = (await t.textContent()) ?? ''
    expect(text).toContain('延迟')
    expect(text).toContain('首字')
    expect(text, `浮层含机制旁白:${text}`).not.toContain('上游调用')
  })

  test('标识列截断值轻点可见全值(触屏与桌面同一件同一行为)', async ({ page }) => {
    await loginAs(page, 'alice', 'User#12345', '/keys')
    // 数据前置:本用例只对**有行**的表成立(alice 可无密钥 ⇒ 空表软跳过,
    // 有行时判截断/未截断两态 —— 否则空表 = 判据不在覆盖域)
    if (await page.locator('table tbody tr').count() === 0) return
    const cell = page.locator('table tbody tr').first().locator('td').nth(1)
    await expect(cell).toBeVisible()
    const truncated = await cell.evaluate(el => el.scrollWidth - el.clientWidth > 1)
    await cell.tap()
    const t = tip(page)
    if (truncated) {
      await expect(t, '被截断的标识列轻点必须给出全值').toBeVisible({ timeout: 4000 })
    }
    else {
      // 未截断 ⇒ 不该有浮层(旧形态会挂一个空壳浮层 = 「一闪而过」观感来源)
      await expect(t, '未截断不应浮现浮层').toBeHidden({ timeout: 2000 })
    }
  })
})
