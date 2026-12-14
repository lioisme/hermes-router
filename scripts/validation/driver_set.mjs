#!/usr/bin/env node
/**
 * 驱动集合契约:本仓只承载顶级厂商驱动。
 *
 * 判据:
 *  1. 本仓 native 集合 = 12 家,住 `rust/drivers/vendors/<name>` 且为 workspace 成员;
 *  2. bundle 的 extern 与依赖行 = 12 家并集(多/少/错名都失败);
 *  3. 每个驱动含 build.rs(接 edge_guard)+ i18n.json 五语 + inventory 注册;
 *  4. 驱动名与源码不得出现非标准/指纹类驱动词族(词表由片段构造)。
 *
 * 用法:node scripts/validation/driver_set.mjs .
 */
import { readFileSync, existsSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { resolveSources } from './driver_sources.mjs'
import { localeNames } from '../lib/locales.mjs'

const root = process.argv[2] ?? '.'
const sources = resolveSources(root)
const failures = []

/** 本仓 12 家顶级厂商驱动。 */
const EXPECTED_NATIVE = [
  'agnes', 'anthropic', 'custom', 'deepseek', 'gemini', 'minimaxi',
  'moonshot', 'ollama', 'openai', 'opencode', 'openrouter', 'zai',
]
const sortNames = list => [...list].sort((a, b) => a.localeCompare(b, 'en'))
const actualNative = sortNames(sources.drivers.map(d => d.name))
if (actualNative.join(',') !== sortNames(EXPECTED_NATIVE).join(',')) {
  failures.push(`本仓驱动集合漂移:实际 [${actualNative.join(', ')}],期望 [${sortNames(EXPECTED_NATIVE).join(', ')}]`)
}

const checkCommon = (d, label) => {
  const dir = d.dir
  const build = join(dir, 'build.rs')
  if (!existsSync(build) || !/include!\("[^"]*edge_guard\.rs"\)/.test(readFileSync(build, 'utf8'))) {
    failures.push(`${label}: build.rs 未接 edge_guard.rs`)
  }
  // T4(2026-12-15 令④):驱动自带资源面 = 目录内全部 i18n*.json(不止 i18n.json;
  // agnes 的双门面各有资源)。五语 display_name + description 必须非空,
  // form 标签若声明也不得为空 —— 值级缺译不再靠肉眼抽查。
  const i18nFiles = existsSync(dir)
    ? readdirSync(dir).filter(f => /^i18n.*\.json$/.test(f))
    : []
  if (i18nFiles.length === 0) failures.push(`${label}: i18n 资源缺失`)
  for (const file of i18nFiles) {
    const parsed = JSON.parse(readFileSync(join(dir, file), 'utf8'))
    for (const code of localeNames()) {
      const doc = parsed[code]
      if (!doc?.description) failures.push(`${label}/${file}: i18n 缺 ${code} 描述`)
      // display_name 可选(缺省回落 manifest);声明了就必须有值(agnes 曾五语全中文)。
      if (doc && 'display_name' in doc && !doc.display_name) {
        failures.push(`${label}/${file}: i18n 缺 ${code} 显示名`)
      }
      if (doc?.form) {
        for (const [key, labelDoc] of Object.entries(doc.form)) {
          if (!labelDoc?.label) failures.push(`${label}/${file}: ${code} form.${key} 缺标签`)
        }
      }
    }
  }
  const src = readFileSync(join(dir, 'src/lib.rs'), 'utf8')
  if (!src.includes('inventory::submit!') || !src.includes('DriverRegistration')) {
    failures.push(`${label}: 缺少 inventory 注册`)
  }
  if (new RegExp('2' + 'api', 'i').test(src)) failures.push(`${label}: 源码出现非标准驱动词族`)
}

for (const d of sources.drivers) {
  if (d.rel !== `rust/drivers/vendors/${d.name}`) failures.push(`${d.name}: 非法住址 ${d.rel}`)
  checkCommon(d, d.name)
}

const bundleSrc = readFileSync(join(sources.root, 'rust/drivers/bundle/src/lib.rs'), 'utf8')
const nativeExterns = [...bundleSrc.matchAll(/extern crate hermes_router_driver_([a-z0-9]+);/g)].map(m => m[1])
if (sortNames(nativeExterns).join(',') !== sortNames(EXPECTED_NATIVE).join(',')) {
  failures.push(`bundle extern 漂移:[${sortNames(nativeExterns).join(', ')}]`)
}
const externs = sortNames(nativeExterns)
if (externs.join(',') !== actualNative.join(',')) {
  failures.push(`bundle extern 与驱动集合不等值:extern [${externs.join(', ')}],drivers [${actualNative.join(', ')}]`)
}

const bundleToml = readFileSync(join(sources.root, 'rust/drivers/bundle/Cargo.toml'), 'utf8')
const bundleDeps = [...bundleToml.matchAll(/^\s*(hermes-(?:router-)?driver-[a-z0-9]+)\.workspace\s*=\s*true\s*$/gm)]
  .map(m => m[1]).filter(name => name !== 'hermes-router-driver-bundle')
const bundleNames = sortNames(bundleDeps.map(name => name.replace(/^hermes-router-driver-/, '')))
if (bundleNames.join(',') !== actualNative.join(',')) {
  failures.push(`bundle Cargo 依赖与驱动集合不等值:[${bundleNames.join(', ')}]`)
}

const vendorsDir = join(sources.root, 'rust/drivers/vendors')
for (const entry of existsSync(vendorsDir) ? readdirSync(vendorsDir, { withFileTypes: true }) : []) {
  if (entry.isDirectory() && !EXPECTED_NATIVE.includes(entry.name)) {
    failures.push(`未入册的驱动目录: rust/drivers/vendors/${entry.name}`)
  }
}

if (failures.length) {
  for (const f of failures) console.error(`FAIL  ${f}`)
  process.exit(1)
}
console.log(`PASS  驱动集合契约(${actualNative.length} 家本仓;无非标准驱动词族)`)
