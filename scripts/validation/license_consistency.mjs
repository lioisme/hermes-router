#!/usr/bin/env node
/**
 * 许可证一致性:根 Cargo.toml / webui/package.json / project.ts / 五语 README / LICENSE
 * 必须同为 AGPL-3.0-only(防三处静默漂移)。
 */
import { readFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'

const root = process.argv[2] ?? '.'
const fail = []
const read = (rel) => readFileSync(join(root, rel), 'utf8')
const EXPECT = 'AGPL-3.0-only'

if (!/^license = "AGPL-3\.0-only"$/m.test(read('Cargo.toml'))) fail.push('Cargo.toml workspace license != AGPL-3.0-only')
if (!/"license": "AGPL-3\.0-only"/.test(read('../hermes-web/package.json'))) fail.push('hermes-web/package.json license != AGPL-3.0-only')
if (!/PROJECT_LICENSE = 'AGPL-3\.0-only'/.test(read('../hermes-web/src/lib/project.ts'))) fail.push('project.ts PROJECT_LICENSE != AGPL-3.0-only')
for (const readme of ['README.md', 'README.zh-CN.md', 'README.ja.md', 'README.ko.md', 'README.pt.md']) {
  const text = read(readme)
  if (!text.includes('license-AGPL--3.0--only')) fail.push(`${readme}: license badge missing AGPL-3.0-only`)
  if (!text.includes('LICENSE')) fail.push(`${readme}: LICENSE link missing`)
}
if (!existsSync(join(root, 'LICENSE'))) fail.push('LICENSE file missing')
else {
  const lic = read('LICENSE')
  if (!lic.includes('GNU AFFERO GENERAL PUBLIC LICENSE') || !lic.includes('Version 3')) fail.push('LICENSE is not AGPL-3.0 text')
}
if (existsSync(join(root, 'LICENSE-MIT'))) fail.push('stale LICENSE-MIT present')

if (fail.length) {
  for (const f of fail) console.error(`FAIL  ${f}`)
  process.exit(1)
}
console.log(`PASS  许可证一致性(${EXPECT}:Cargo / package.json / project.ts / README×5 / LICENSE)`)
