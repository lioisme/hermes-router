#!/usr/bin/env node
/**
 * 历史审计 V3-01(a):边界第三道闸 —— cargo metadata 结构化对账。
 * 事实源 = cargo 真实解析的依赖图(`cargo metadata --no-deps`),与行级双闸
 * (build.rs 守卫 + check.mjs)互补,封三类行级盲区:① [target.'cfg(..)'.dependencies] 段
 * (metadata 把 target 段依赖照常纳入 packages[].dependencies,带 target 字段);② 改名包
 * (alias = { package = "hermes-router-x" } 在 metadata 中按真实包名呈现,别名只出现在 rename 字段);
 * ③ 多行内联表等非常规书写。规则唯一事实源仍 = tools/boundary/edges.toml。
 * 运行位:CI audit job 在 rust 工具链安装步之后、cargo install 之前(fail fast);需 cargo,
 * 不随 kit 发布分发(消费环境自检用行级 check.mjs,零依赖)。机检 = constitution_audit BR-06b。
 */
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { resolveSources } from '../../scripts/validation/driver_sources.mjs'

const root = process.argv[2] ?? join(dirname(fileURLToPath(import.meta.url)), '..', '..')
const sources = resolveSources(root)
const edgesPath = join(root, 'tools', 'boundary', 'edges.toml')
if (!existsSync(edgesPath)) {
  console.error('FAIL: tools/boundary/edges.toml 不存在(BR-01)')
  process.exit(1)
}
// 行级解析 edges.toml:与 check.mjs 同款段扫描(仅认整行 `key = [` 与 `]`,取引号内文本)
const src = readFileSync(edgesPath, 'utf8')
const section = (key) => {
  const out = []
  let inside = false
  const marker = `${key} = [`
  for (const raw of src.split('\n')) {
    const t = raw.trim()
    if (!inside) {
      if (t === marker) inside = true
      continue
    }
    if (t === ']') break
    out.push(...t.split('"').filter((_, idx) => idx % 2 === 1))
  }
  return out
}
const edges = section('edges')
const devEdges = section('dev_edges')
const forbids = section('forbid_external')
const declared = new Map()
const declaredDev = new Map()
for (const rec of edges) {
  const [a, b] = rec.split('>').map((s) => s.trim())
  if (!declared.has(a)) declared.set(a, new Set())
  if (b) declared.get(a).add(b)
}
for (const rec of devEdges) {
  const [a, b] = rec.split('>').map((s) => s.trim())
  if (!declaredDev.has(a)) declaredDev.set(a, new Set())
  declaredDev.get(a).add(b)
}

// --no-deps only exposes members: fetch each connected external manifest separately, not all external manifests.
const metadataFile = process.argv[3]
const packages = []
if (metadataFile) packages.push(...JSON.parse(readFileSync(metadataFile, 'utf8')).packages)
else {
  for (const manifest of [join(sources.root, 'Cargo.toml'), ...sources.drivers.filter(d => d.external).map(d => join(d.dir, 'Cargo.toml'))]) {
    const proc = spawnSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--manifest-path', manifest], {
      cwd: sources.root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
    })
    if (proc.status !== 0 || !proc.stdout) {
      console.error(`FAIL: cargo metadata 不可用(exit=${proc.status}):${(proc.stderr || '').slice(0, 400)}`)
      process.exit(1)
    }
    for (const pkg of JSON.parse(proc.stdout).packages) {
      if (sources.crates.some(c => join(c.dir, 'Cargo.toml') === pkg.manifest_path) && !packages.some(p => p.id === pkg.id)) packages.push(pkg)
    }
  }
}

const failures = []
const real = new Map() // 短名 -> { deps:Set, dev:Set }(metadata 实测边,供反向等集)
// 短名映射(与守卫/check.mjs 同语义):hermes-router-X → X
const shortOf = (n) => n?.startsWith('hermes-router-') ? n.slice('hermes-router-'.length) : null
for (const pkg of packages) {
  if (!shortOf(pkg.name)) continue
  const expected = sources.crates.find(c => c.crate === pkg.name)
  if (!expected || join(expected.dir, 'Cargo.toml') !== pkg.manifest_path) failures.push(`${pkg.name}: 未批准或错址 metadata package ${pkg.manifest_path}`)
  const crate = shortOf(pkg.name)
  if (real.has(crate)) failures.push(`${pkg.name}: duplicate metadata crate`)
  if (!declared.has(crate)) failures.push(`${pkg.name}: 未登记于 edges.toml(V3-01;新成员先入清单再入 workspace)`)
  const seen = { deps: new Set(), dev: new Set(), externalDev: new Set() }
  for (const dep of pkg.dependencies) {
    if (!shortOf(dep.name)) {
      if (dep.kind === 'dev') seen.externalDev.add(dep.name)
      // 外部 crate:家族禁令只作用于普通依赖(kind null;dev/build 不在禁令面,与行级闸同口径)
      if ((dep.kind ?? null) === null) {
        for (const rec of forbids) {
          const [a, ext] = rec.split('!').map((s) => s.trim())
          if (a === crate && ext === dep.name) {
            failures.push(`${pkg.name}: [dependencies] 禁含 ${ext}(家族禁令;含 target 段声明形态)`)
          }
        }
      }
      continue
    }
    const short = shortOf(dep.name)
    const kind = dep.kind ?? null
    if (kind === 'dev') {
      seen.dev.add(short)
      if (!declaredDev.get(crate)?.has(short)) {
        failures.push(`${pkg.name}: [dev-dependencies] ${short} 无 dev_edges 豁免`)
      }
    } else if (kind === 'build') {
      // build-dependencies 只作用于 build.rs 编译,不能承载 crate 本体 use 级依赖(§6.3),不校验
    } else {
      seen.deps.add(short)
      if (!declared.get(crate)?.has(short)) {
        failures.push(`${pkg.name}: ${short} 未授权(普通/target 段/改名声明统按此闸;V3-01)`)
      }
    }
  }
  real.set(crate, seen)
}

// 反向等集:清单声明的边必须真实存在(防清单腐化成第二份假账;事实源 = metadata)
for (const [crate, seen] of real) {
  for (const d of declared.get(crate) ?? []) {
    if (!seen.deps.has(d)) failures.push(`${crate}: edges.toml 声明的 ${d} 未出现在 metadata 依赖图(清单腐化)`)
  }
  for (const d of declaredDev.get(crate) ?? []) {
    if (!seen.dev.has(d) && !seen.externalDev.has(d)) failures.push(`${crate}: dev_edges 声明的 ${d} 未出现在 metadata 依赖图(清单腐化)`)
  }
}
// 成员计数对账:--no-deps 下 packages = workspace 成员,一个不能少
// (HAFNIUM_V1 D4:28 → 29 增 vendor platform family;NEODYMIUM_V1:29 → 31 增 core 家族 routing/usage;ND-06 臂改自证 = build.rs 计数须与 cargo metadata 成员数相等,字面量不再参与判定)
const memberCount = real.size
for (const c of sources.crates) if (!real.has(shortOf(c.crate))) failures.push(`${c.crate}: metadata 遗漏已接入 crate(含外仓)`)
if (memberCount !== sources.crates.length) {
  failures.push(`metadata 解析到 ${memberCount} 个 hermes-router 包(期望真实成员 + 已接入外仓 ${sources.crates.length})`)
}

if (failures.length > 0) {
  console.error(`FAIL: boundary metadata check ${failures.length} 项违规(事实源 = cargo metadata;规则单源 tools/boundary/edges.toml)`)
  for (const f of failures) console.error(`  - ${f}`)
  process.exit(1)
}
console.log(`PASS  boundary metadata check: ${memberCount} 成员 × edges(${edges.length})/dev_edges(${devEdges.length})/forbid_external(${forbids.length}) 与真实依赖图双向等集`)
