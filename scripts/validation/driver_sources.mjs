#!/usr/bin/env node
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'

// 本仓顶级驱动住 rust/drivers/vendors/<name>(集合由 driver_set 钉死 5 家)。
// 组合根唯一接线点 = rust/drivers/bundle(非厂商驱动,不入 drivers 集合)。
const VENDORS = 'rust/drivers/vendors'
const read = (file) => fs.readFileSync(file, 'utf8')
const section = (text, name) => text.match(new RegExp(`^\\[${name.replaceAll('.', '\\.') }\\]\\s*$([\\s\\S]*?)(?=^\\[|$(?![\\s\\S]))`, 'm'))?.[1] ?? ''
const packageName = (dir) => section(read(path.join(dir, 'Cargo.toml')), 'package').match(/^name\s*=\s*"([^"]+)"\s*(?:#.*)?$/m)?.[1]
const realDir = (dir) => fs.realpathSync(dir)
const slash = (p) => p.split(path.sep).join('/')

export function resolveSources(rootDir) {
  const root = realDir(path.resolve(rootDir))
  const toml = read(path.join(root, 'Cargo.toml'))
  const workspace = section(toml, 'workspace')
  const memberBlock = workspace.match(/^members\s*=\s*\[([\s\S]*?)\]/m)?.[1]
  if (memberBlock === undefined) throw new Error('source resolver: workspace members missing')
  const memberPaths = [...memberBlock.replace(/#.*$/gm, '').matchAll(/"([^"]+)"/g)].map(m => m[1])
  if (new Set(memberPaths).size !== memberPaths.length) throw new Error('source resolver: duplicate workspace member')
  const deps = section(toml, 'workspace.dependencies')
  const drivers = []
  const pushDriver = (crate, name, rel, dir) => {
    if (packageName(dir) !== crate) throw new Error(`source resolver: wrong package at ${rel}: expected ${crate}`)
    if (drivers.some(d => d.crate === crate || d.dir === dir)) throw new Error(`source resolver: duplicate crate ${crate}`)
    drivers.push({ name, crate, dir, rel, logical: `${VENDORS}/${name}`, external: rel.startsWith('../') })
  }
  // 本仓驱动的唯一合法住址 = rust/drivers/vendors/<name>(bundle 是接线点,不入集合)。
  for (const line of section(toml, 'workspace.dependencies').split('\n')) {
    const inTree = line.match(/^\s*(hermes-router-driver-([a-z0-9]+))\s*=\s*\{\s*(?:version\s*=\s*"[^"]+"\s*,\s*)?path\s*=\s*"([^"]+)"\s*\}\s*(?:#.*)?$/)
    if (inTree) {
      const [, crate, name, rel] = inTree
      if (name === 'bundle') continue
      if (rel !== `${VENDORS}/${name}` || !memberPaths.includes(rel)) {
        throw new Error(`source resolver: in-tree driver ${crate} must live at ${VENDORS}/${name}`)
      }
      pushDriver(crate, name, rel, path.resolve(root, rel))
      continue
    }
  }
  const localDir = path.join(root, VENDORS)
  for (const e of fs.existsSync(localDir) ? fs.readdirSync(localDir, { withFileTypes: true }) : []) {
    if (e.name.startsWith('.')) continue
    if (e.isDirectory() && !fs.existsSync(path.join(localDir, e.name, 'Cargo.toml')) && fs.readdirSync(path.join(localDir, e.name)).every(n => n.startsWith('.'))) continue
    if (!e.isDirectory() || !fs.existsSync(path.join(localDir, e.name, 'Cargo.toml'))) throw new Error(`source resolver: invalid local driver ${e.name}`)
    if (!drivers.some(d => !d.external && d.name === e.name)) throw new Error(`source resolver: unregistered/duplicate local driver ${e.name}`)
  }
  if (!drivers.length) throw new Error('source resolver: empty driver set')
  drivers.sort((a, b) => a.name.localeCompare(b.name, 'en'))
  const members = memberPaths.map(rel => {
    if (!/^rust\/[a-z0-9/-]+$/.test(rel) || rel.includes('/../')) throw new Error(`source resolver: unapproved member path ${rel}`)
    const dir = path.resolve(root, rel)
    if (realDir(dir) !== dir) throw new Error(`source resolver: symlink member ${rel}`)
    const crate = packageName(dir)
    if (!crate?.startsWith('hermes-router-')) throw new Error(`source resolver: invalid member package ${rel}`)
    return { crate, dir, rel, logical: rel, external: false }
  })
  // 驱动集合契约(driver_set)单独校验本仓 5 家。
  const crates = [...members]
  const externalDrivers = drivers.filter(d => d.external)
  if (new Set([...members, ...externalDrivers].map(c => c.crate)).size !== members.length + externalDrivers.length) {
    throw new Error('source resolver: duplicate crate across repositories')
  }
  const core = []
  const coreMoves = {
    'rust/foundation/shared': 'rust/foundation/primitives',
    // UNHEXQUADIUM TH-WP-06:AI 词汇四模块自 primitives 迁出,独立 crate(自映射登记)。
    'rust/foundation/ai-lexicon': 'rust/foundation/ai-lexicon',
    'rust/foundation/data': 'rust/foundation/data',
    'rust/foundation/pricing': 'rust/foundation/pricing',
    'rust/core/routing': 'rust/core/routing',
    'rust/core/modelcatalog': 'rust/core/modelcatalog',
    'rust/drivers/trait': 'rust/drivers/core',
    'rust/drivers/protocols/openai-completions': 'rust/drivers/protocols/openai-completions',
    'rust/drivers/protocols/openai-responses': 'rust/drivers/protocols/openai-responses',
    'rust/drivers/protocols/anthropic-messages': 'rust/drivers/protocols/anthropic-messages',
    'rust/drivers/protocols/gemini': 'rust/drivers/protocols/gemini',
    'rust/drivers/support': 'rust/drivers/support',
  }
  const relocations = []
  for (const line of deps.split('\n')) {
    if (!/^\s*hermes-core-/.test(line)) continue
    const match = line.match(/^\s*(hermes-core-[a-z0-9-]+)\s*=\s*\{\s*(?:version\s*=\s*"[^"]+"\s*,\s*)?path\s*=\s*"(\.\.\/hermes-core\/rust\/[a-z0-9/-]+)"\s*\}/)
    if (!match) throw new Error(`source resolver: invalid core dependency: ${line.trim()}`)
    const [, crate, rel] = match
    const dir = path.resolve(root, rel)
    if (realDir(dir) !== dir || packageName(dir) !== crate) throw new Error(`source resolver: wrong core source ${rel}`)
    const coreRel = rel.slice('../hermes-core/'.length)
    const logical = Object.entries(coreMoves).find(([, value]) => value === coreRel)?.[0] ?? rel
    core.push({ crate, dir, rel, logical, external: true })
    if (logical !== rel) relocations.push({ logical, dir, rel })
  }
  if (core.length) {
    relocations.push(
      { logical: 'rust/drivers/protocols', rel: '../hermes-core/rust/drivers/protocols', dir: path.resolve(root, '../hermes-core/rust/drivers/protocols') },
      { logical: 'rust/core/usage', dir: path.join(root, 'rust/core/usage-sqlite') },
      { logical: 'rust/core/routing/src/record.rs', dir: path.join(root, 'rust/interface/api/src/router/record.rs') },
      { logical: 'rust/core/routing/src/inflight.rs', dir: path.join(root, 'rust/interface/api/src/router/inflight.rs') },
      { logical: 'rust/core/routing/src/billing.rs', dir: path.join(root, 'rust/interface/api/src/router/billing_gate.rs') },
      { logical: 'rust/core/routing/src/rates.rs', dir: path.resolve(root, '../hermes-core/rust/foundation/primitives/src/rate_governor.rs') },
      ...['provider', 'modelsdev', 'preset'].map(name => ({ logical: `rust/interface/api/src/catalog/${name}.rs`, dir: path.resolve(root, `../hermes-core/rust/core/modelcatalog/src/${name}.rs`) })),
    )
  }
  relocations.sort((a, b) => b.logical.length - a.logical.length)
  return { root, drivers, members, crates, core, relocations }
}

export function sourcePath(sources, rel) {
  // 组合根接线点 = rust/drivers/bundle(workspace 成员,默认路径解析即可)。

  // UNTRIOCTIUM T0:剥尾斜杠 —— path.join 保留尾斜杠而 realpathSync 剥掉,尾斜杠令牌
  // 会触发 line 126 的 symlink 假阳性(doc_refs UNTRITRIUM §304 fixtures/ 实证)。
  const normalized = slash(rel).replace(/\/+$/, '') || slash(rel)
  const moved = (sources.relocations ?? []).find(d => normalized === d.logical || normalized.startsWith(`${d.logical}/`) || (d.rel && (normalized === d.rel || normalized.startsWith(`${d.rel}/`))))
  if (moved) {
    const prefix = normalized.startsWith('../') ? moved.rel : moved.logical
    const suffix = normalized.slice(prefix.length).replace(/^\//, '')
    if (suffix.split('/').some(p => p === '..' || p === '.')) throw new Error(`source resolver: escaped source path ${rel}`)
    return path.join(moved.dir, suffix)
  }
  const driver = [...sources.drivers, ...(sources.core ?? [])].find(d => normalized === d.logical || normalized.startsWith(`${d.logical}/`) || normalized === d.rel || normalized.startsWith(`${d.rel}/`))
  if (driver) {
    const prefix = normalized.startsWith('../') ? driver.rel : driver.logical
    const suffix = normalized.slice(prefix.length).replace(/^\//, '')
    if (suffix.split('/').some(p => p === '..' || p === '.')) throw new Error(`source resolver: escaped source path ${rel}`)
    const target = path.join(driver.dir, suffix)
    if (fs.existsSync(target) && fs.realpathSync(target) !== target) throw new Error(`source resolver: symlink source ${rel}`)
    return target
  }
  if (normalized.startsWith('../') || path.isAbsolute(rel) || normalized.split('/').includes('..')) throw new Error(`source resolver: unapproved source path ${rel}`)
  return path.join(sources.root, rel)
}

export function sourceAnchor(sources, anchor) {
  const m = anchor.match(/^(.*?)(:\d+)?$/)
  const absolute = sourcePath(sources, m[1])
  return slash(path.relative(sources.root, absolute)) + (m[2] ?? '')
}

export function sourceScanPaths(sources, rel) {
  const normalized = slash(rel).replace(/\/$/, '')
  const local = sourcePath(sources, normalized)
  const paths = fs.existsSync(local) ? [local] : []
  if (['.', 'rust', 'rust/core', 'rust/drivers', 'rust/drivers/protocols', 'rust/foundation'].includes(normalized)) {
    paths.push(...(sources.core ?? []).filter(d => normalized === '.' || normalized === 'rust' || d.rel.slice('../hermes-core/'.length).startsWith(`${normalized}/`)).map(d => d.dir))
  }
  for (const moved of sources.relocations ?? []) {
    if (normalized === '.' || moved.logical.startsWith(`${normalized}/`)) {
      if (fs.existsSync(moved.dir)) paths.push(moved.dir)
    }
  }
  const unique = [...new Set(paths)]
  return unique.filter(candidate => !unique.some(parent => parent !== candidate && candidate.startsWith(`${parent}${path.sep}`)))
}

// Scan real roots; logical labels preserve existing exact-set audit comparisons, never source anchors.
export function scanSources(sources, args) {
  let optionValue = false
  const mapped = args.flatMap(arg => {
    if (optionValue) { optionValue = false; return [arg] }
    if (['-e', '--regexp', '-g', '--glob', '--iglob', '-t', '--type', '-T', '--type-not', '--type-add', '--type-clear', '-r', '--replace', '-m', '--max-count', '-A', '-B', '-C', '--context', '--after-context', '--before-context'].includes(arg)) { optionValue = true; return [arg] }
    const abs = path.resolve(sources.root, arg)
    const rel = slash(path.relative(sources.root, abs)) || '.'
    if (arg.startsWith('-') || !(rel === '.' || rel === 'rust' || rel.startsWith('rust/') || rel.startsWith('../hermes-core/rust/'))) return [arg]
    return sourceScanPaths(sources, rel)
  })
  const result = spawnSync('rg', mapped, { cwd: sources.root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
  let out = result.stdout ?? ''
  for (const d of [...(sources.relocations ?? [])].sort((a, b) => b.dir.length - a.dir.length)) out = out.replaceAll(d.dir, d.logical)
  out = out.replaceAll(`${sources.root}${path.sep}`, '')
  return { ...result, stdout: out }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const sources = resolveSources(process.argv[2] ?? path.resolve(import.meta.dirname, '../..'))
    const mode = process.argv[3] ?? 'json'
    if (mode === 'tsv') console.log(sources.drivers.map(d => `${d.name}\t${d.dir}\t${d.rel}`).join('\n'))
    else if (mode === 'count') console.log(sources.crates.length + sources.core.length)
    else if (mode === 'guards') console.log([...sources.crates, ...sources.core].filter(c => /^\s*include!\("[^"\n]*edge_guard\.rs"\);/m.test(read(path.join(c.dir, 'build.rs')))).map(c => `${c.crate.startsWith('hermes-core-') ? c.rel : c.logical}/build.rs`).sort().join('\n'))
    else if (mode === 'path') console.log(sourcePath(sources, process.argv[4]))
    else if (mode === 'scan') {
      const result = scanSources(sources, process.argv.slice(4))
      process.stdout.write(result.stdout)
      process.stderr.write(result.stderr ?? '')
      process.exit(result.status ?? 1)
    }
    else if (mode === 'json') console.log(JSON.stringify(sources))
    else throw new Error(`source resolver: unknown mode ${mode}`)
  } catch (e) { console.error(`FAIL ${e.message}`); process.exit(1) }
}
