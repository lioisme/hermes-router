#!/usr/bin/env node
/**
 * 公开静态页预渲染(UNQUADUNIUM_V1 令①)。
 *
 * 目的:不执行 JS 的爬虫(百度/必应/社交卡片)也能读到**正文**,而不是只有 `<div id="app">`。
 *
 * 范围纪律:只预渲染**内容静态**的公开页(`/` 门户、`/about` 关于)。数据页
 * (`/models`、`/ecosystem`、`/rankings`)刻意不预渲染 —— 构建期没有真实数据,
 * 快照只会把空态/错误态烤进产物,比"只有 meta"更糟。它们的收录信号由
 * 服务端文档头(title/description/canonical/OG)承担。
 *
 * 用法:`npm run prerender`(在 webui 目录)。依赖:
 *  * `webui/dist` 已由 `npm run build` 产出(含 `seo-manifest.json`);
 *  * Playwright Chromium 已安装(`npx playwright install chromium`)。
 * 预览服务器只读本地 dist,不连网关、不写数据库。
 */
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const require = createRequire(new URL('../webui/package.json', import.meta.url))
const { chromium } = require('@playwright/test')

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const WEBUI = join(ROOT, 'webui')
const DIST = join(WEBUI, 'dist')
const PORT = Number(process.env.PRERENDER_PORT ?? 4319)
const BASE = `http://127.0.0.1:${PORT}`

/** 内容静态、值得预渲染的公开页(见文件头范围纪律)。 */
const PRERENDER_PATHS = new Set(['/', '/about'])
const DATA_PAGES = new Set(['/models', '/ecosystem', '/rankings'])

function manifestRoutes() {
  const raw = JSON.parse(readFileSync(join(DIST, 'seo-manifest.json'), 'utf8'))
  return raw.routes
    .filter(r => r.indexable && !r.path.includes(':') && PRERENDER_PATHS.has(r.path))
    .map(r => r.path)
}

async function waitForServer(timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`${BASE}/`, { redirect: 'manual' })
      if (res.status < 500) return
    }
    catch { /* not up yet */ }
    await new Promise(r => setTimeout(r, 250))
  }
  throw new Error(`vite preview 未在 ${timeoutMs}ms 内就绪: ${BASE}`)
}

function outputFileFor(route) {
  // 快照独立成件(**不覆盖 index.html**):静态壳必须零品牌字面量(OV2-06b),
  // 而快照是 Hydration 前的正文。服务端按 `{key}.snapshot.html` 查表。
  return route === '/'
    ? join(DIST, 'home.snapshot.html')
    : join(DIST, `${route.slice(1).replaceAll('/', '-')}.snapshot.html`)
}

async function main() {
  const routes = manifestRoutes()
  if (routes.length === 0) throw new Error('seo-manifest.json 里没有被选中的预渲染路由')

  const preview = spawn(
    join(WEBUI, 'node_modules', '.bin', 'vite'),
    ['preview', '--port', String(PORT), '--strictPort', '--host', '127.0.0.1'],
    { cwd: WEBUI, stdio: ['ignore', 'pipe', 'pipe'] },
  )
  let previewLog = ''
  preview.stdout.on('data', d => { previewLog += d })
  preview.stderr.on('data', d => { previewLog += d })

  const browser = await chromium.launch()
  try {
    await waitForServer()
    const page = await browser.newPage({ viewport: { width: 1280, height: 900 } })
    for (const route of routes) {
      await page.goto(`${BASE}${route}`, { waitUntil: 'domcontentloaded' })
      await page
        .waitForFunction(() => (document.querySelector('#app')?.children.length ?? 0) > 0, null, { timeout: 15_000 })
        .catch(() => { throw new Error(`${route} 预渲染失败:#app 无内容(vite preview 日志:${previewLog.slice(-500)})`) })
      await page.waitForLoadState('networkidle', { timeout: 5_000 }).catch(() => {})
      // 首帧之后 Vue 已完成挂载;sprite/首帧脚本仍在文档内(爬虫不需要执行)。
      // Vite 运行时注入的 modulepreload 链接带 preview 绝对地址,且预览响应的
      // nonce 会被烤进标签 —— 两者都只在 4319 成立;网关换端口/换 nonce 后就是
      // CSP 拦截。快照只保留同源相对地址,nonce 由服务端每请求重新注入。
      const html = (await page.content())
        .replaceAll(`${BASE}/`, '/')
        .replace(/ nonce="[^"]*"/g, '')
      if (html.includes(BASE)) throw new Error(`${route} 快照仍引用 preview 源 ${BASE}`)
      const out = outputFileFor(route)
      mkdirSync(dirname(out), { recursive: true })
      writeFileSync(out, html, 'utf8')
      console.log(`prerendered ${route} → ${out} (${Buffer.byteLength(html)} B)`)
    }
    console.log(`done: ${routes.length} route(s); data pages intentionally skipped: ${[...DATA_PAGES].join(', ')}`)
  }
  finally {
    await browser.close()
    preview.kill('SIGTERM')
  }
}

main().catch((e) => {
  console.error(e instanceof Error ? e.message : e)
  process.exit(1)
})
