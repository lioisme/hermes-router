#!/usr/bin/env node
/**
 * 公开仓卫生门禁(阶段 1 起)。
 *
 * 判据:
 *   ① 公开跟踪面零私有材料路径(任务书/审计册/批次账/归档/内部运维/迁移工具);
 *   ② 公开跟踪面零运行期密钥文件(.env / *.secret / *.jwt-secret / 数据库);
 *   ③ --brand 时公开跟踪面零旧品牌(三段拼接构造,避免本脚本自匹配);
 *   ④ --baseline 时公开跟踪面零基线baseline source names;
 *   ⑤ --forbidden 时公开跟踪面零私有仓库名。
 *
 * 私有区(docs/private、backups、deploy/ops、scripts/maintenance)不随公开仓分发,
 * 本脚本只读 `git ls-files`,不扫描工作树中的未跟踪私有文件。
 *
 * 用法:node scripts/validation/public_hygiene.mjs [repoRoot] [--brand]
 * 退出码:0 = 全绿;1 = 有违规。
 */
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'

const ROOT = process.argv[2] ?? '.'
const BRAND = process.argv.includes('--brand')
const BASELINE = process.argv.includes('--baseline')
const FORBIDDEN = process.argv.includes('--forbidden')
const files = execFileSync('git', ['-C', ROOT, 'ls-files', '-z'], { encoding: 'utf8' })
  .split('\0')
  .filter(Boolean)

const failures = []
const forbiddenPaths = [
  [/^backups\//, '内部归档'],
  [/^deploy\/ops\//, '内部运维脚本'],
  [/^scripts\/maintenance\//, '旧身份迁移工具'],
  [/^docs\/private\//, '私有文档区'],
  [/^audit\//, '内部取证'],
]
for (const f of files) {
  for (const [re, label] of forbiddenPaths) {
    if (re.test(f)) failures.push(`私有材料入库(${label}): ${f}`)
  }
}

const sensitive = [
  [/(^|\/)\.env$/, '.env'],
  [/(^|\/)\.env\.[^/]+$/, '.env.*'],
  [/\.secret$/, '*.secret'],
  [/\.jwt-secret$/, '*.jwt-secret'],
  [/\.(db|db-wal|db-shm|db-journal)$/, 'SQLite 运行库'],
  [/\.(pem|key|p12|pfx)$/, '证书/私钥'],
]
const allowSensitive = /(^|\/)\.env\.example$/
for (const f of files) {
  if (allowSensitive.test(f)) continue
  for (const [re, label] of sensitive) {
    if (re.test(f)) failures.push(`密钥/运行库入库(${label}): ${f}`)
  }
}

if (BRAND) {
  const textExt = /\.(md|rs|toml|ya?ml|ts|tsx|vue|mjs|js|sh|ps1|json|html|css|sql|txt|example|xml|svg|lock)$/i
  // 旧名拼接构造:本文件不得出现连续旧名(否则被宪审 C8b 自匹配)。
  const oldBrand = ['token' + 'rust', 'rust' + 'router', 'router' + 'rust']
  const brandRe = new RegExp(oldBrand.join('|'), 'i')
  for (const f of files) {
    if (!textExt.test(f)) continue
    if (f === 'Cargo.lock' || f.endsWith('package-lock.json')) continue // 由 cargo/npm 重生成
    const abs = path.join(ROOT, f)
    if (!fs.existsSync(abs)) continue
    const text = fs.readFileSync(abs, 'utf8')
    if (brandRe.test(text)) failures.push(`旧品牌残留: ${f}`)
  }
}

if (BASELINE || FORBIDDEN) {
  const textExt = /\.(md|rs|toml|ya?ml|ts|tsx|vue|mjs|js|sh|ps1|json|html|css|sql|txt|example|xml|svg)$/i
  // Gateway reverse-proxy project names are assembled from fragments so this
  // file does not match itself. Client-identification brands are intentionally excluded.
  const gatewayWords = [
    '2' + 'api', 'sub' + '2' + 'api',
    'lit' + 'ellm', '9r' + 'outer',
    'cherry' + 'ai', 'deepai' + 'code', 'hig' + 'ress',
    'new' + '-api', 'one' + '-api', 'new' + '_api', 'one' + '_api',
  ]
  // `\b` keeps first-party driver names that merely end in the numeric
  // gateway suffix out of the baseline-project scan.
  const gatewayRe = new RegExp('\\b(?:' + gatewayWords.join('|') + ')\\b', 'i')
  // baseline source names:小写网关前缀独占一条大小写敏感规则,避免误伤 `NewApiKey`。
  // 名称按片段拼接,避免本脚本被自身扫描命中。
  const baselineWords = ['lit' + 'ellm', '9r' + 'outer', 'router' + 'rust', 'token' + 'rust', '供' + '体', 'do' + 'nor']
  const baselineRe = new RegExp(baselineWords.join('|'), 'i')
  const baselineLowerRe = new RegExp('\\b(?:new' + 'api|one' + 'api)\\b')
  // Private sibling repositories must never be named in the public tree; the
  // public `hermes-driver` family repository is allowed.
  const privateRepoWords = [
    'hermes[-_ ]' + 'dri' + 'ver[-_ ]private',
    'hermes[-_ ]' + 'router[-_ ]private',
    'hermes[-_ ]' + 'core[-_ ]private',
  ]
  const forbiddenRe = new RegExp(privateRepoWords.join('|'), 'i')
  const privatePathWords = [
    'docs/rust-' + 'audit', 'deploy/' + 'ops', 'audit/' + 'repro',
    'third_party/' + 'do' + 'nors', 'docs/' + 'AUDIT_', 'docs/audit-' + 'do' + 'nor-channels',
  ]
  const privatePathRe = new RegExp(privatePathWords.join('|'), 'i')
  for (const f of files) {
    if (FORBIDDEN && forbiddenRe.test(f)) failures.push(`私有仓库名出现在路径: ${f}`)
    if (BASELINE && gatewayRe.test(f)) failures.push(`gateway project name in path: ${f}`)
    if (!textExt.test(f)) continue
    if (f === 'Cargo.lock' || f.endsWith('package-lock.json')) continue
    const abs = path.join(ROOT, f)
    if (!fs.existsSync(abs)) continue
    let text = fs.readFileSync(abs, 'utf8')
    // Client-identification seeds are functional UA rules, not source attribution.
    if (f === 'rust/db/schema_baseline.sql') text = text.replace(/^INSERT INTO client_whitelist .*$/gm, '')
    if (BASELINE && (baselineRe.test(text) || baselineLowerRe.test(text) || gatewayRe.test(text))) failures.push(`gateway/baseline source name residue: ${f}`)
    if (BASELINE && f !== 'scripts/validation/public_hygiene.mjs' && privatePathRe.test(text)) failures.push(`private path reference: ${f}`)
    if (FORBIDDEN && forbiddenRe.test(text)) failures.push(`私有仓库名残留: ${f}`)
  }
}

if (files.length < 100) failures.push(`采集下限自证失败:仅 ${files.length} 个跟踪文件`)
if (failures.length) {
  for (const f of failures.slice(0, 80)) console.log(`FAIL  ${f}`)
  if (failures.length > 80) console.log(`FAIL  …另有 ${failures.length - 80} 条`)
  console.log(`public_hygiene: ${failures.length} failure(s)`)
  process.exit(1)
}
console.log(`PASS  public_hygiene(${files.length} 个跟踪文件;零私有路径、零密钥文件${BRAND ? '、零旧品牌' : ''}${BASELINE ? '、零 gateway/baseline source 名' : ''}${FORBIDDEN ? '、零私有仓库名' : ''})`)
