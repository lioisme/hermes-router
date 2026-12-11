#!/usr/bin/env node
// Section toolbar discipline: a page-level FilterBar is only allowed when the
// controls are shared by multiple tabs/sections. A filter for one table/card
// must live inside that card.
//
// Heuristic: count unclosed <Card> tags before the FilterBar. If at least one
// card is open, the toolbar is inside a section. Page-level toolbars are
// allowlisted only where the same filters drive several sections.
//
// Usage: node scripts/validation/section_toolbar.mjs [repo-root]
//        node scripts/validation/section_toolbar.mjs --self-test
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { basename, join, relative } from 'node:path'

const ROOT = process.argv[2] && process.argv[2] !== '--self-test'
  ? process.argv[2]
  : process.cwd()

const PAGE_LEVEL_ALLOWED = new Set([
  // Filters drive KPI + trend + detail sections on this page.
  'UsageAdminPage.vue',
])

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name)
    const stat = statSync(path)
    if (stat.isDirectory())
      walk(path, out)
    else if (name.endsWith('.vue'))
      out.push(path)
  }
  return out
}

export function violations(root = ROOT) {
  const pages = join(root, 'webui', 'src', 'pages')
  const found = []
  for (const file of walk(pages)) {
    const lines = readFileSync(file, 'utf8').split('\n')
    let openCards = 0
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i]
      openCards += (line.match(/<Card\b/g) ?? []).length
      openCards -= (line.match(/<\/Card>/g) ?? []).length
      if (!line.includes('<FilterBar'))
        continue
      if (openCards > 0 || PAGE_LEVEL_ALLOWED.has(basename(file)))
        continue
      found.push(`${relative(root, file)}:${i + 1}: page-level FilterBar`)
    }
  }
  return found
}

if (process.argv.includes('--self-test')) {
  const inside = '<Card>'.match(/<Card\b/g)?.length ?? 0
  const outside = '<FilterBar>'.match(/<Card\b/g)?.length ?? 0
  if (inside !== 1 || outside !== 0)
    throw new Error('self-test failed')
  console.log('section_toolbar self-test: ok')
  process.exit(0)
}

const found = violations(ROOT)
if (found.length > 0) {
  console.error('FilterBar must live inside its section card:')
  for (const item of found)
    console.error(`  ${item}`)
  process.exit(1)
}
console.log('section_toolbar: ok')
