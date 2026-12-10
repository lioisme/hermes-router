import { test, expect } from '@playwright/test'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { env, collectConsoleErrors } from '../fixtures/helpers'

/**
 * T9 §3 UI 压测(并发回放)—— 仅在 `E2E_STRESS=1` 时执行(默认门禁跳过,保绿且快)。
 *
 * 8 浏览器 context 并行回放读多写少旅程(用量/模型托管/钱包/密钥/平台模型),
 * 断言:前端零控制台错误、后端零 5xx。30min 长跑/2h 长会话为 CI-nightly
 * 变体(见文档 §3 登记),本用例取其**可复现缩略臂**(单轮爆发)入常态门禁可选跑。
 */
const here = dirname(fileURLToPath(import.meta.url))
const userState = join(here, '..', '.state', 'user.json')
const adminState = join(here, '..', '.state', 'admin.json')

const RUN = !!process.env.E2E_STRESS
// FERRUM_V1 D11:用户腿读面 `/plans` 随订阅域物理退役 ⇒ 改锚「模型托管」;
// 管理腿 `/console/commerce/plans` 同批死 ⇒ 改锚在役兑换码台账(同为稠密表页)。
const PAGES = ['/usage', '/credentials', '/wallet', '/keys']

test.describe('S1 并发读旅程回放', () => {
  test.skip(!RUN, '压测需 E2E_STRESS=1(缩略臂;长跑为 CI-nightly)')

  test('8 context × 读旅程 × 3 轮:零 console error + 零 5xx', async ({ browser }) => {
    const fifties: string[] = []
    const tasks = Array.from({ length: 8 }, async (_, i) => {
      const ctx = await browser.newContext({
        storageState: i % 2 === 0 ? userState : adminState,
        baseURL: env.base,
      })
      const page = await ctx.newPage()
      page.on('response', (r) => { if (r.status() >= 500) fifties.push(`${r.status()} ${r.url()}`) })
      const errors = collectConsoleErrors(page)
      const paths = i % 2 === 0 ? PAGES : ['/console/models/platform', '/console/usage', '/console/commerce/redeem-codes', '/console/users']
      for (let round = 0; round < 3; round++) {
        for (const p of paths) {
          await page.goto(p, { waitUntil: 'domcontentloaded' })
          await page.waitForLoadState('networkidle')
        }
      }
      await ctx.close()
      return errors
    })
    const allErrors = (await Promise.all(tasks)).flat()
    expect(allErrors, `控制台错误: ${allErrors.slice(0, 5).join(' | ')}`).toHaveLength(0)
    expect(fifties, `后端 5xx: ${fifties.slice(0, 5).join(' | ')}`).toHaveLength(0)
  })
})
