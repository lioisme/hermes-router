/* eslint-disable no-console */
// 生成 README 截图(用量总览 / 账单 / 市场观测 / 供应商 / 模型目录)。
// 前置:网关已启动并播种演示数据;管理员凭据经环境变量传入(不入库)。
// 用法:cd webui && BASE_URL=http://127.0.0.1:2117 ADMIN_USER=admin ADMIN_PASS=... node e2e/capture-screenshots.mjs
import { chromium } from '@playwright/test'

const BASE = process.env.BASE_URL ?? 'http://127.0.0.1:2117'
const USER = process.env.ADMIN_USER ?? 'admin'
const PASS = process.env.ADMIN_PASS ?? ''
if (!PASS) throw new Error('ADMIN_PASS is required')

const shots = [
  ['usage', '/usage'],
  ['billing', '/billing'],
  ['rankings', '/rankings'],
  ['console', '/console/providers'],
  ['models', '/models'],
]

const browser = await chromium.launch()
const context = await browser.newContext({
  viewport: { width: 1440, height: 1000 },
  colorScheme: 'light',
  deviceScaleFactor: 1,
})
const page = await context.newPage()

await page.goto(`${BASE}/login`, { waitUntil: 'networkidle' })
await page.fill('input[name="username"]', USER)
await page.fill('input[name="password"]', PASS)
await page.click('[data-testid="login-submit"]')
await page.waitForURL('**/usage', { timeout: 30_000 })

for (const [name, path] of shots) {
  await page.goto(`${BASE}${path}`, { waitUntil: 'networkidle' })
  // 图表/表格的异步绘制窗口(引擎异步入 DOM)
  await page.waitForTimeout(1500)
  await page.screenshot({ path: `../docs/assets/${name}.png`, fullPage: false })
  console.log(`captured ${name} <- ${path}`)
}

await browser.close()
