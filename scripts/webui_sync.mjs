#!/usr/bin/env node
/**
 * webui_sync.mjs — 把已构建的 hermes-web 产物同步进 router 的 rust-embed 目录。
 *
 * 为什么需要:前端已分仓(hermes-web),但二进制仍内嵌前端 ⇒ 编译期
 * `rust-embed` 读 `webui/dist`。本脚本是**唯一**填充该目录的入口(禁手拷)。
 *
 * 纪律:
 * - 平台部署文件(`_headers` / `_redirects` / `404.html`)不得进二进制 —— 它们
 *   只属于 PaaS 宿主;复制后从目标根删除。
 * - source map 不进产物(source maps 只作 CI 工件)。
 * - 源目录缺失/为空 = 失败(fail-fast),不生成半套 dist。
 *
 * 用法:
 *   node scripts/webui_sync.mjs [--from ../hermes-web/dist] [--to webui/dist]
 */
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, statSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = dirname(fileURLToPath(import.meta.url))
const args = process.argv.slice(2)
const option = (name, fallback) => {
  const i = args.indexOf(name)
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback
}
const from = resolve(HERE, '..', option('--from', '../hermes-web/dist'))
const to = resolve(HERE, '..', option('--to', 'webui/dist'))

if (!existsSync(from) || !statSync(from).isDirectory()) {
  console.error(`webui_sync: source dist not found: ${from}\nBuild hermes-web first (npm ci && npm run build) or pass --from.`)
  process.exit(1)
}
const entries = readdirSync(from)
if (entries.length === 0) {
  console.error(`webui_sync: source dist is empty: ${from}`)
  process.exit(1)
}

rmSync(to, { recursive: true, force: true })
mkdirSync(to, { recursive: true })
cpSync(from, to, { recursive: true })

// 平台部署文件只属于 PaaS 宿主,不得被嵌进二进制。
const stripped = []
for (const name of ['_headers', '_redirects', '404.html']) {
  const path = resolve(to, name)
  if (existsSync(path)) {
    rmSync(path, { force: true })
    stripped.push(name)
  }
}
// source map 只作 CI 工件。
let maps = 0
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const full = resolve(dir, name)
    if (statSync(full).isDirectory()) walk(full)
    else if (name.endsWith('.map')) {
      rmSync(full, { force: true })
      maps += 1
    }
  }
}
walk(to)

const count = readdirSync(to).length
if (count === 0) {
  console.error('webui_sync: destination is empty after sync')
  process.exit(1)
}
console.log(
  `webui_sync: ${from} -> ${to} (${count} entries${stripped.length ? `, stripped ${stripped.join(', ')}` : ''}${maps ? `, removed ${maps} source maps` : ''})`,
)
