#!/usr/bin/env node
/**
 * 拼写门禁:精选错拼词典 + 历史代号 allowlist。
 *
 * 范围 = 仓库内常见文本文件;排除生成物/历史备份/私有文档/第三方代码。
 * 用法:node scripts/validation/spelling.mjs .
 * 自检:node scripts/validation/spelling.mjs --self-test
 */
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, extname } from 'node:path'

const root = process.argv[2] === '--self-test' ? '.' : (process.argv[2] ?? '.')
const selfTest = process.argv[2] === '--self-test'

/** 无歧义错拼 → 正确写法(大小写不敏感)。 */
const TYPOS = new Map([
  ['ooencode', 'OpenCode'],
  ['cadium', 'cadmium'],
  ['darmstadium', 'DARMSTADTIUM'],
  ['unquadrium', 'unquadtrium'],
  ['retaged', 'retagged'],
  ['recieve', 'receive'],
  ['recieved', 'received'],
  ['seperate', 'separate'],
  ['seperated', 'separated'],
  ['occured', 'occurred'],
  ['sucess', 'success'],
  ['sucessful', 'successful'],
  ['lenght', 'length'],
  ['paramter', 'parameter'],
  ['credentail', 'credential'],
  ['providor', 'provider'],
  ['enviroment', 'environment'],
  ['dependancy', 'dependency'],
  ['retreive', 'retrieve'],
  ['responce', 'response'],
  ['requst', 'request'],
  ['authetication', 'authentication'],
  ['exsist', 'exist'],
  ['defualt', 'default'],
  ['calback', 'callback'],
  ['endpiont', 'endpoint'],
  ['availible', 'available'],
  ['occurence', 'occurrence'],
  ['priviledge', 'privilege'],
  ['recomend', 'recommend'],
  ['refered', 'referred'],
  ['transfered', 'transferred'],
  ['usefull', 'useful'],
  ['verison', 'version'],
  ['writting', 'writing'],
  ['connetion', 'connection'],
  ['buisness', 'business'],
  ['begining', 'beginning'],
  ['exmaple', 'example'],
  ['foriegn', 'foreign'],
  ['garantee', 'guarantee'],
  ['reponse', 'response'],
  ['seperator', 'separator'],
  ['truely', 'truly'],
  ['unecessary', 'unnecessary'],
])

/** 历史批次代号/刻意命名:不是笔误,不参与判定。 */
const ALLOW = new Set(['hydrargyum', 'tellur', 'dyzprosium'])

const SKIP_DIRS = new Set([
  '.git', 'target', 'node_modules', 'dist', 'backups', '_artifacts', '.local',
  'third_party', 'docs/private', 'coverage', '.turbo', '.cache', '.zcode',
])
const TEXT_EXT = new Set([
  '.rs', '.ts', '.vue', '.md', '.json', '.toml', '.yml', '.yaml', '.sql',
  '.mjs', '.js', '.ps1', '.sh', '.py', '.css', '.html', '.txt',
])

function walk(dir, out) {
  for (const name of readdirSync(dir)) {
    if (name === '.DS_Store') continue
    const full = join(dir, name)
    const rel = (root === '.' ? full : full.slice(root.length + 1)).replaceAll('\\', '/')
    if (SKIP_DIRS.has(name) || SKIP_DIRS.has(rel)) continue
    // 词典自身含错拼字面量(负控样本),不自扫。
    if (rel === 'scripts/validation/spelling.mjs') continue
    let st
    try { st = statSync(full) } catch { continue }
    if (st.isSymbolicLink()) continue
    if (st.isDirectory()) { walk(full, out); continue }
    if (TEXT_EXT.has(extname(name)) && st.size < 4 * 1024 * 1024) out.push(full)
  }
}

function scan(text) {
  const hits = []
  const lines = text.split(/\r?\n/)
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    for (const [typo, fix] of TYPOS) {
      if (ALLOW.has(typo)) continue
      // 字母边界(下划线/连字符视为分隔):避免命中葡萄牙语 sucesso/recomendamos 等。
      const re = new RegExp(`(?<![A-Za-z])${typo}(?![A-Za-z])`, 'i')
      const at = re.exec(line)
      if (at) {
        hits.push({ line: i + 1, typo, fix, text: line.trim().slice(0, 160) })
      }
    }
  }
  return hits
}

if (selfTest) {
  const sample = scan('the ooencode free driver has a cadium typo and retaged text')
  if (sample.length !== 3) {
    console.error(`FAIL  self-test expected 3 hits, got ${sample.length}`)
    process.exit(1)
  }
  if (scan('OpenCode Free / cadmium / retagged / HYDRARGYUM').length !== 0) {
    console.error('FAIL  self-test flagged corrected text')
    process.exit(1)
  }
  console.log('PASS  spelling self-test')
  process.exit(0)
}

const files = []
walk(root, files)
const failures = []
for (const file of files) {
  let text
  try { text = readFileSync(file, 'utf8') } catch { continue }
  for (const hit of scan(text)) failures.push({ file, ...hit })
}

if (failures.length) {
  for (const f of failures) {
    console.error(`FAIL  ${f.file}:${f.line}  "${f.typo}" → "${f.fix}"  ${f.text}`)
  }
  console.error(`\n${failures.length} spelling failure(s)`)
  process.exit(1)
}
console.log(`PASS  spelling (${files.length} files)`)
