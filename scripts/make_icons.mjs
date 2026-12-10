#!/usr/bin/env node
/**
 * 站点图标光栅化(VANADIUM_V1 D2 / IRIDIUM_V1 D12 的在册产法,脚本化以便复现)。
 *
 * 为什么必须落磁盘 PNG:Safari 系不吃 SVG favicon;PWA/安卓安装面板要 192/512 双 purpose。
 * 零新依赖 = 借前端已装的 playwright chromium 光栅化(与业主既有基线同一手法)。
 * 用法:node scripts/make_icons.mjs
 */
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, resolve } from 'node:path'

// playwright 只在前端依赖里(devDependency)⇒ 从 webui 的解析域取,仓根不装第二份
const { chromium } = createRequire(import.meta.url)('../webui/node_modules/playwright/index.js')

const PUB = resolve('webui/public')
const svg = readFileSync(join(PUB, 'icon.svg'), 'utf8')
const sizes = [['icon-32.png', 32], ['icon-512.png', 512]]

const browser = await chromium.launch()
const page = await browser.newPage()
for (const [name, px] of sizes) {
  await page.setContent(
    `<body style="margin:0"><img id="i" width="${px}" height="${px}" src="data:image/svg+xml;base64,${Buffer.from(svg).toString('base64')}"></body>`,
    { waitUntil: 'load' },
  )
  const buf = await page.locator('#i').screenshot({ omitBackground: name !== 'icon-512.png' })
  const { writeFile } = await import('node:fs/promises')
  await writeFile(join(PUB, name), buf)
  console.log(`${name}: ${px}x${px} · ${buf.length}B`)
}
await browser.close()
