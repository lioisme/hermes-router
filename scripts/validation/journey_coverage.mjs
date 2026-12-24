#!/usr/bin/env node
/**
 * LUTETIUM_V1 D5:journeys 全覆盖自检(V2-04 销项防回潮)。
 * 断言 hermes-web/e2e/journeys/*.spec.ts 逐个被 playwright.config.ts 某 project 的 testMatch
 * 覆盖 —— 根绝「CI 不可达孤儿测试」(判据存在但任何 lane 都不执行,m02 即先例)。
 * 实现:从配置文本提取全部 testMatch 正则字面量(形如 /xxx-.*\.spec\.ts/),逐文件求交。
 */
import { readFileSync, readdirSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const e2eDir = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', 'hermes-web', 'e2e')
const config = readFileSync(join(e2eDir, 'playwright.config.ts'), 'utf8')

// 提取全部正则字面量 /.../(testMatch 均此形态),保留含 `spec` 字样者(配置里
// 的点号写作 `\.` —— 判定用真实文件名,故需把正则源码直接交给 RegExp 求交)。
// 锚 `, /` 前置:全站注释/文案里的裸 `/…/`(含 `//` 行注释、`(与 v03/b01…同法)`
// 之类)必须被排除 —— 它们不是 testMatch,带 `(`/空格会炸 `new RegExp`。
const patterns = [...config.matchAll(/, \/([^/\n]+)\//g)].map(m => m[1]).filter(p => p.includes('spec'))
if (patterns.length === 0) {
  console.error('FAIL: 未从 playwright.config.ts 提取到任何 testMatch 正则(配置形态漂移?)')
  process.exit(1)
}
const regexes = patterns.map(p => new RegExp(p))

const specs = readdirSync(join(e2eDir, 'journeys')).filter(f => f.endsWith('.spec.ts')).sort()
const uncovered = []
const report = []
for (const spec of specs) {
  const hit = regexes.findIndex(re => re.test(spec))
  if (hit < 0) uncovered.push(spec)
  report.push(`${spec} -> ${hit < 0 ? 'UNCOVERED' : `pattern[${hit}]`}`)
}
console.log(`journey coverage: ${specs.length} spec × ${regexes.length} testMatch pattern`)
for (const line of report) console.log(`  ${line}`)
if (uncovered.length > 0) {
  console.error(`FAIL: ${uncovered.length} 个 spec 无任何 project 覆盖(CI 不可达孤儿测试):\n  ${uncovered.join('\n  ')}`)
  process.exit(1)
}
console.log('PASS  journey coverage: 全部 spec 被至少一个 project 覆盖')
