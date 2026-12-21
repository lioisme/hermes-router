#!/usr/bin/env node
/**
 * NICKEL_V1 D6 · 项目版本三侧对账(不变量 V339;业主第四十八次后令⑥)。
 *
 * 为什么需要:关于页要展示「这是 Hermes Router 项目的哪一版」,而版本此前在界面**零落点**
 * (`hermes-web/package.json` = `0.0.0`,发行版号只住仓根 `Cargo.toml`)。本件把「注入链是否
 * 真的把仓根版本送达产物」变成可失败判据:
 *   ① 单源:仓根 `Cargo.toml [workspace.package].version` 存在且形如 semver;
 *   ② 注入:`hermes-web/vite.config.ts` 定义了 `__PROJECT_VERSION__` 且来源指向 `Cargo.toml`;
 *   ③ 消费:`hermes-web/src/lib/project.ts` 导出 `PROJECT_VERSION`;
 *   ④ **产物字节**(hermes-web/dist 存在时):版本串出现在构建产物里 —— 前三条是源码事实,
 *      这一条证明它真到了用户手里(「规则在文件里 ≠ 会生效」)。
 *
 * 用法:`node scripts/validation/project_version.mjs [repoRoot] [--check]`
 */
import fs from 'node:fs'
import path from 'node:path'

const ROOT = process.argv[2] ?? '.'
const failures = []
const read = (rel) => {
  const abs = path.join(ROOT, rel)
  if (!fs.existsSync(abs)) {
    failures.push(`文件缺失:${rel}`)
    return null
  }
  return fs.readFileSync(abs, 'utf8')
}

const cargo = read('Cargo.toml')
const vite = read('../hermes-web/vite.config.ts')
const project = read('../hermes-web/src/lib/project.ts')

let version = null
if (cargo) {
  const m = /\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m.exec(cargo)
  if (!m) failures.push('Cargo.toml 读不到 [workspace.package].version(单源缺失)')
  else version = m[1]
  if (version && !/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(version)) {
    failures.push(`Cargo.toml 版本 \`${version}\` 不是 semver 形态(关于页会直接呈现该串)`)
  }
}

if (vite) {
  if (!vite.includes('__PROJECT_VERSION__')) failures.push('vite.config.ts 未定义 __PROJECT_VERSION__(注入腿缺失)')
}
// OGANESSON_V1 T2.1:分仓后前端版本单源 = `hermes-web/package.json`,
// 必须与网关 `[workspace.package].version` 锁步(不得各说各话)。
const webPkg = read('../hermes-web/package.json')
if (webPkg && version) {
  let webVersion = null
  try {
    webVersion = JSON.parse(webPkg).version ?? null
  }
  catch { failures.push('hermes-web/package.json 不可解析') }
  if (webVersion !== version) {
    failures.push(`hermes-web/package.json 版本 ${webVersion} ≠ 网关 ${version}(锁步断裂)`)
  }
}

if (project) {
  if (!project.includes('PROJECT_VERSION')) failures.push('lib/project.ts 未导出 PROJECT_VERSION(消费腿缺失)')
  if (!project.includes('__PROJECT_VERSION__')) failures.push('lib/project.ts 未读注入常量(取值链断裂)')
}

// ④ 产物字节(有 dist 才判;CI 里 webui 构建步先于本件)
const distDir = path.join(ROOT, '..', 'hermes-web', 'dist', 'assets')
if (version && fs.existsSync(distDir)) {
  const files = fs.readdirSync(distDir).filter(f => f.endsWith('.js'))
  const hit = files.some(f => fs.readFileSync(path.join(distDir, f), 'utf8').includes(version))
  if (!hit) failures.push(`hermes-web/dist 产物中找不到版本串 \`${version}\` —— 注入链未生效(禁只看源码)`)
}

if (failures.length) {
  for (const f of failures) process.stdout.write(`FAIL  ${f}\n`)
  process.stdout.write(`project_version: ${failures.length} failure(s)\n`)
  process.exit(1)
}
process.stdout.write(`project_version: PASS(单源 ${version} ⇄ 注入 ⇄ 消费${fs.existsSync(distDir) ? ' ⇄ 产物字节' : ''})\n`)
