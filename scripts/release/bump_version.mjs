#!/usr/bin/env node
/**
 * Single-source version bump.
 *
 * Updates the root `[workspace.package].version`, every internal
 * `hermes-router*` pin in `[workspace.dependencies]`, the matching Cargo.lock
 * path packages, the five README release badges and CHANGELOG.md.
 *
 * Usage:
 *   node scripts/release/bump_version.mjs [--to x.y.z] [--check]
 *
 * `--to` is optional (default: patch bump). `--check` writes nothing and exits
 * 1 when any carrier disagrees with the workspace version.
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..')
const CARGO = path.join(ROOT, 'Cargo.toml')
const LOCK = path.join(ROOT, 'Cargo.lock')
const CHANGELOG = path.join(ROOT, 'CHANGELOG.md')
const READMES = ['README.md', 'README.zh-CN.md', 'README.ja.md', 'README.ko.md', 'README.pt.md']

const SEMVER = /^(\d+)\.(\d+)\.(\d+)$/
const INTERNAL_DEP = /^(\s*hermes-router(?:-[A-Za-z0-9_-]+)?\s*=\s*\{[^}]*\bversion\s*=\s*")([^"]+)(")/
const BADGE = /release-v(\d+\.\d+\.\d+)/

function die(message) {
  console.error(`bump_version: ${message}`)
  process.exit(1)
}

function parseVersion(value, what) {
  const m = SEMVER.exec(value ?? '')
  if (!m) die(`${what}: expected x.y.z, got ${JSON.stringify(value)}`)
  return m.slice(1).map(Number)
}

/** 语义化版本比较:-1 / 0 / 1 */
function compare(a, b) {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number))
  return Math.sign(x[0] - y[0] || x[1] - y[1] || x[2] - y[2])
}

function read(file) {
  if (!fs.existsSync(file)) die(`missing file: ${path.relative(ROOT, file)}`)
  return fs.readFileSync(file, 'utf8')
}

let check = false
let target = null
for (let i = 2; i < process.argv.length; i++) {
  const arg = process.argv[i]
  if (arg === '--check') check = true
  else if (arg === '--to') target = process.argv[++i]
  else if (arg.startsWith('--to=')) target = arg.slice('--to='.length)
  else die(`unknown argument: ${arg}`)
}
if (target === undefined && process.argv.includes('--to')) die('--to requires x.y.z')
if (check && target) die('--check cannot be combined with --to')

// ── Root Cargo.toml ───────────────────────────────────────────────────────
function readCargo(text) {
  let section = ''
  let version = null
  const pins = []
  for (const line of text.split('\n')) {
    const heading = /^\[([^\]]+)\]\s*$/.exec(line)
    if (heading) {
      section = heading[1]
      continue
    }
    if (section === 'workspace.package') {
      const m = /^\s*version\s*=\s*"([^"]+)"/.exec(line)
      if (m && version === null) version = m[1]
    } else if (section === 'workspace.dependencies') {
      const m = INTERNAL_DEP.exec(line)
      if (m) pins.push(m[2])
    }
  }
  if (version === null) die('Cargo.toml: [workspace.package].version not found')
  if (pins.length === 0) die('Cargo.toml: no hermes-router* pins in [workspace.dependencies]')
  return { version, pins }
}

function bumpCargo(text, next) {
  let section = ''
  return text
    .split('\n')
    .map((line) => {
      const heading = /^\[([^\]]+)\]\s*$/.exec(line)
      if (heading) {
        section = heading[1]
        return line
      }
      if (section === 'workspace.package') {
        return line.replace(/^(\s*version\s*=\s*")[^"]+(")/, `$1${next}$2`)
      }
      if (section === 'workspace.dependencies') {
        return line.replace(INTERNAL_DEP, `$1${next}$3`)
      }
      return line
    })
    .join('\n')
}

// ── Cargo.lock: internal path packages only ───────────────────────────────
function lockBlocks(text) {
  return text.split(/(?=\[\[package\]\])/)
}

function readLock(text) {
  const versions = []
  for (const block of lockBlocks(text)) {
    if (!block.startsWith('[[package]]')) continue
    const name = /^name = "([^"]+)"$/m.exec(block)
    const version = /^version = "([^"]+)"$/m.exec(block)
    if (name && version && name[1].startsWith('hermes-router-') && !/^source = /m.test(block)) {
      versions.push(version[1])
    }
  }
  if (versions.length === 0) die('Cargo.lock: no internal hermes-router-* packages found')
  return versions
}

function bumpLock(text, next) {
  return lockBlocks(text)
    .map((block) => {
      if (!block.startsWith('[[package]]')) return block
      const name = /^name = "([^"]+)"$/m.exec(block)
      if (!name || !name[1].startsWith('hermes-router-') || /^source = /m.test(block)) return block
      return block.replace(/^version = "[^"]+"$/m, `version = "${next}"`)
    })
    .join('')
}

const cargoText = read(CARGO)
const { version: current, pins: cargoPins } = readCargo(cargoText)
const currentParts = parseVersion(current, 'Cargo.toml [workspace.package].version')
const lockText = read(LOCK)
const lockVersions = readLock(lockText)
const readmes = READMES.map((rel) => {
  const text = read(path.join(ROOT, rel))
  const badge = BADGE.exec(text)
  if (!badge) die(`${rel}: release-vX.Y.Z badge not found`)
  return { rel, text, badge: badge[1] }
})
const changelogText = read(CHANGELOG)

// ── --check: every carrier must agree with Cargo.toml ─────────────────────
if (check) {
  const failures = []
  for (const pin of cargoPins) {
    if (pin !== current) failures.push(`Cargo.toml: internal pin ${pin} != ${current}`)
  }
  for (const version of lockVersions) {
    if (version !== current) failures.push(`Cargo.lock: internal package ${version} != ${current}`)
  }
  for (const { rel, badge } of readmes) {
    if (badge !== current) failures.push(`${rel}: release-v${badge} != release-v${current}`)
  }
  if (!new RegExp(`^## \\[${current.replace(/\./g, '\\.')}\\]`, 'm').test(changelogText)) {
    failures.push(`CHANGELOG.md: no "## [${current}]" section`)
  }
  // 发行段落不得领先于工作区版本(0.0.5 段落配 0.0.3 工作区 = 曾被擅自升版的现场)。
  const newer = [...changelogText.matchAll(/^## \[(\d+\.\d+\.\d+)\]/gm)]
    .map(([, v]) => v)
    .filter((v) => compare(v, current) > 0)
  for (const v of newer) failures.push(`CHANGELOG.md: section [${v}] is newer than the workspace version ${current}`)
  if (failures.length > 0) {
    for (const failure of failures) console.error(`FAIL  ${failure}`)
    die(`${failures.length} inconsistency(ies) at ${current}`)
  }
  console.log(
    `bump_version: PASS (${current} matches ${cargoPins.length} Cargo.toml pins, ` +
      `${lockVersions.length} Cargo.lock packages, ${readmes.length} README badges, CHANGELOG)`,
  )
  process.exit(0)
}

// ── bump: validate the target, then rewrite every carrier ────────────────
const next = target ?? `${currentParts[0]}.${currentParts[1]}.${currentParts[2] + 1}`
const nextParts = parseVersion(next, '--to')
const cmp =
  nextParts[0] - currentParts[0] || nextParts[1] - currentParts[1] || nextParts[2] - currentParts[2]
if (cmp <= 0) die(`target ${next} must be greater than current ${current}`)
if (new RegExp(`^## \\[${next.replace(/\./g, '\\.')}\\]`, 'm').test(changelogText)) {
  die(`CHANGELOG.md already has a "## [${next}]" section`)
}
const unreleased = /^## \[Unreleased\]\s*$/m.exec(changelogText)
if (!unreleased) die('CHANGELOG.md: missing "## [Unreleased]" heading')

const afterUnreleased = changelogText.slice(unreleased.index + unreleased[0].length)
const nextHeading = /^## \[/m.exec(afterUnreleased)
const insertAt =
  nextHeading === null
    ? changelogText.length
    : unreleased.index + unreleased[0].length + nextHeading.index
// Keep a Changelog 惯例:`[Unreleased]` 下累积的内容整体成为新版本的发行段落,
// 其上留一个空的 `[Unreleased]`。旧做法只插入一个"See GitHub release notes."
// 空段、正文永远留在 Unreleased,发行段落因此长期名存实亡。
const date = new Date().toISOString().slice(0, 10)
const unreleasedBody = changelogText
  .slice(unreleased.index + unreleased[0].length, insertAt)
  .trim()
const releaseBody = unreleasedBody || 'See GitHub release notes.'
const bumpedChangelog =
  changelogText.slice(0, unreleased.index) +
  `## [Unreleased]\n\n## [${next}] - ${date}\n\n${releaseBody}\n\n` +
  changelogText.slice(insertAt)

fs.writeFileSync(CARGO, bumpCargo(cargoText, next))
fs.writeFileSync(LOCK, bumpLock(lockText, next))
for (const { rel, text } of readmes) {
  fs.writeFileSync(path.join(ROOT, rel), text.replace(BADGE, `release-v${next}`))
}
fs.writeFileSync(CHANGELOG, bumpedChangelog)

const changes = [
  `Cargo.toml: [workspace.package] ${current} -> ${next}`,
  `Cargo.toml: ${cargoPins.length} internal dependency pin(s) -> ${next}`,
  `Cargo.lock: ${lockVersions.length} internal package(s) -> ${next}`,
  ...READMES.map((rel) => `${rel}: release badge -> v${next}`),
  `CHANGELOG.md: [Unreleased] content became [${next}] - ${date}; new empty [Unreleased] on top`,
]
for (const change of changes) console.log(`  ${change}`)
console.log(`bump_version: ${current} -> ${next} (${changes.length} carrier(s))`)
