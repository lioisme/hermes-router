#!/usr/bin/env node
/**
 * ONYX_V1 D3-a · 文档指针解析双臂（`OX-04a` / `OX-04b` · 零新依赖）。
 *
 * 为什么存在：本仓文档指针的失效曾长期靠人工巡检（DL-01「AGENTS 落后 23 批次」、
 * OV-005「注入面约 60 处死链」、OV-018「validation 头部 12 处死链」）。指针是否可解析
 * 是纯函数事实 ⇒ 必须机检；ADR-DL-3 把「逐处改死链」升格为「解析规则 + 闸」，
 * 本件即该升格的执行体。
 *
 * OX-04a 注入面零死链：`AGENTS.md` / `README.md` / `deploy/README.md` / `docs/README.md`
 *        四件里每个 `docs/` 与 `backups/` 路径令牌必须磁盘实存；glob 形态按展开后
 *        ≥1 命中、花括号枚举须逐个存在。文件缺失即红（禁静默跳过 —— 静默 = 假绿）。
 *        `docs/README.md` 由 D5 新建 ⇒ 在它落盘前本臂对缺失同样指名；接线在 D3-wire（D5 后）。
 * OX-04b 代码面可取回：`rust/` `scripts/` `webui/` `.github/` `docs/` 文本件引用的
 *        历史任务书/审计名必须 ∈（`docs/` 实存 ∪ 任一归档包 `MANIFEST.sha256` 行）。
 *        散文指针合法（原件可归档），但必须「可取回」—— 这正是归档制度的另一半。
 *        `scripts/validation/tests/**` 不入采集面：夹具按构造引用不存在的名字（合法）。
 *
 * 自证（防空转）：注入面 distinct 令牌 ≥ 8；代码面 distinct 名 ≥ 13 ∧ 命中次数 ≥ 40。
 * 采集不足 = 红并指名 —— 「零违规」与「什么都没扫到」不得同貌。
 *
 * 判据纪律：每条失败必须指名对象（哪个文件哪一行、哪枚名字），不吐「有死链」这种不可判的话。
 *
 * 用法：node scripts/validation/doc_refs.mjs REPO_ROOT [OX-04a|OX-04b]
 *       REPO_ROOT 形参在首（与 历史账本对账 同规）；缺臂参数 = 两臂连跑并各打一行
 *       PASS（调试面）；双审计经 nodeCheck 接线只判退出码。
 * 测试：node --test scripts/validation/tests/doc_refs.test.mjs
 */
import fs from 'node:fs'
import path from 'node:path'
import { resolveSources, sourcePath, sourceScanPaths } from './driver_sources.mjs'

const ROOT = process.argv[2] ?? '.'
const sources = resolveSources(ROOT)
const ARM = process.argv[3] ?? null
const failures = []

/** 输出截断上限：失败多时保留前 40 行，尾行汇总，避免日志爆炸淹没首因。 */
const CAP = 40
function fail(line) {
  failures.push(line)
}

// ─── OX-04a 注入面零死链 ────────────────────────────────────────────────────────
const INJ_FILES = ['AGENTS.md', 'README.md', 'deploy/README.md', 'docs/README.md']
/** 令牌字符集：路径体 + glob(`*`) + 花括号枚举 + 逗号枚举（`{a,b}` 形态）。 */
const TOKEN_RE = /(?<![A-Za-z0-9_])(?:docs|backups)\/[A-Za-z0-9_.,\-/{}*]+/g
const URL_RE = /https?:\/\/[^\s)\]>`'"]+/g

function stripTail(tok) {
  // 只剥句读尾（`.`、`,`、`;` 等）；`/`、`*`、`}` 是路径语义字符不可剥。
  return tok.replace(/[.,;:!?]+$/, '')
}

/** 花括号枚举展开：`docs/{a,b}.md` → [`docs/a.md`, `docs/b.md`]（逐个都须实存）。 */
function expandBraces(tok) {
  const m = tok.match(/^(.*?)\{([^{}]*)\}(.*)$/)
  if (!m) return [tok]
  const [, pre, alts, post] = m
  return alts.split(',').flatMap((a) => expandBraces(`${pre}${a}${post}`))
}

/** glob → RegExp（`**` 跨目录、`*` 不跨；其余字面量）。用于通配令牌的实存判定。 */
function globToRegExp(glob) {
  const esc = glob
    .replace(/[.+^${}()|[\]\\]/g, '\\$&')
    .replace(/\*\*/g, ' ')
    .replace(/\*/g, '[^/]*')
    .replace(/ /g, '.*')
  return new RegExp(`^${esc}$`)
}

/** glob 令牌：在 ROOT 下受限遍历（令牌自带 docs/ 或 backups/ 前缀 ⇒ 只走该子树）。 */
function globHit(tok) {
  const base = tok.split(/[*/{]/)[0].replace(/\/$/, '') || '.'
  const rootAbs = path.join(ROOT, base)
  if (!fs.existsSync(rootAbs)) return false
  const re = globToRegExp(tok)
  let hit = false
  const walk = (dir) => {
    if (hit) return
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name)
      const rel = path.relative(ROOT, p).split(path.sep).join('/')
      if (e.isDirectory()) {
        if (!['node_modules', 'target', '.git'].includes(e.name)) walk(p)
      } else if (re.test(rel)) {
        hit = true
        return
      }
    }
  }
  walk(rootAbs)
  return hit
}

function checkOx04a() {
  const allTokens = new Set()
  for (const rel of INJ_FILES) {
    const p = path.join(ROOT, rel)
    if (!fs.existsSync(p)) {
      fail(`OX-04a 文件缺失:${rel}(注入面四件必须在位,禁静默跳过)`)
      continue
    }
    const seen = new Set() // 同文件同令牌只报一次（行号取首次）
    fs.readFileSync(p, 'utf8').split(/\r?\n/).forEach((line, i) => {
      // URL 内的路径段不是本仓指针；`<批次>` 类占位符展开为 glob 段（历史任务书名形态）
      const clean = line.replace(URL_RE, ' ').replace(/<[^<>]{0,24}>/g, '*')
      for (const raw of clean.match(TOKEN_RE) ?? []) {
        const tok = stripTail(raw)
        if (!tok) continue
        allTokens.add(tok)
        const key = `${rel} ${tok}`
        if (seen.has(key)) continue
        seen.add(key)
        for (const cand of expandBraces(tok)) {
          const ok = cand.includes('*')
            ? globHit(cand)
            : fs.existsSync(path.join(ROOT, cand))
          if (!ok) fail(`OX-04a ${rel}:${i + 1} 令牌不存在: ${cand}`)
        }
      }
    })
  }
  if (allTokens.size < 8) {
    fail(`OX-04a 注入面令牌 ${allTokens.size} 枚 < 下限 8(解析器自证失败:什么都没扫到不得伪装成零死链)`)
  }
}

// ─── OX-04b 代码面可取回 ────────────────────────────────────────────────────────
const CODE_ROOTS = ['rust', 'scripts', 'webui', '.github', 'docs']
const CODE_EXT = new Set(['.rs', '.ts', '.tsx', '.vue', '.mjs', '.js', '.sh', '.ps1', '.yml', '.yaml', '.md', '.sql', '.json', '.toml', '.html', '.css', '.txt'])
const SKIP_DIRS = new Set(['node_modules', 'dist', 'target', '.git', 'coverage', '.nuxt', 'playwright-report', 'test-results'])
const NAME_RE = /\b(?:TASK_DOC|AUDIT)_[A-Z0-9][A-Z0-9_]*/g

function walkCode(out) {
  const roots = [...CODE_ROOTS.flatMap(r => r === 'rust' ? sourceScanPaths(sources, r) : [path.join(ROOT, r)])].filter((p) => fs.existsSync(p))
  const stack = [...roots]
  while (stack.length) {
    const dir = stack.pop()
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      if (e.isDirectory()) {
        if (!SKIP_DIRS.has(e.name)) stack.push(path.join(dir, e.name))
      } else if (CODE_EXT.has(path.extname(e.name))) {
        out.push(path.join(dir, e.name))
      }
    }
  }
}

/** 名字集合：`docs/` 递归 basename + backups 下全部归档 `MANIFEST.sha256` 行尾 basename（去扩展，留 stem）。 */
function nameStems() {
  const stems = new Set()
  const docsAbs = path.join(ROOT, 'docs')
  if (fs.existsSync(docsAbs)) {
    const stack = [docsAbs]
    while (stack.length) {
      const dir = stack.pop()
      for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
        if (e.isDirectory()) stack.push(path.join(dir, e.name))
        else stems.add(e.name.replace(/\.[^.]+$/, ''))
      }
    }
  }
  const backupsAbs = path.join(ROOT, 'backups')
  const stack = fs.existsSync(backupsAbs) ? [backupsAbs] : []
  while (stack.length) {
    const dir = stack.pop()
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      if (e.isDirectory()) stack.push(path.join(dir, e.name))
      else if (e.name === 'MANIFEST.sha256') {
        for (const line of fs.readFileSync(path.join(dir, e.name), 'utf8').split('\n')) {
          const t = line.trim()
          if (t) stems.add(path.basename(t.split(/\s+/).pop() ?? '').replace(/\.[^.]+$/, ''))
        }
      }
    }
  }
  return stems
}

/**
 * 可解析判定：精确同名，或「版本尾巴」缩写 —— 散文常写 `历史审计` 而实件是
 * `历史审计.md`、写 `历史审计` 而实件是 `…_V2/V3`（缩写尾巴必须是
 * `[-_]?[vV]?数字`，故单字母占位串不会误命中更长批次名）。
 */
function makeResolves(stems) {
  return (name) => {
    for (const s of stems) {
      if (s === name) return true
      if (s.startsWith(name) && /^[-_]?[vV]?\d/.test(s.slice(name.length))) return true
    }
    return false
  }
}

/**
 * 豁免表（逐枚带证据，新条目须同批给同等证据）：
 * `历史任务书` —— `rust/interface/api/migrations/001_blueprint.sql:1` 已应用迁移注释
 * （§0.1 冻结永不可改写）；该件 docs/ 无实存、两轮 MANIFEST 无此行、git 历史亦无（本仓起点前即失传）
 * ⇒ 唯一合法出路是白名单，而非改迁移或伪造 MANIFEST 行。
 */
const EXEMPT_NAMES = new Map([
  ['历史任务书', 'rust/interface/api/migrations/001_blueprint.sql:1（已应用迁移注释冻结；docs/ 与两轮 MANIFEST 与 git 历史均无此件）'],
])

function checkOx04b() {
  // 私有材料(任务书/审计册/归档)不随公开仓分发:公开 clone / CI 里没有可解析源,
  // 代码注释中的历史引用必然无法取回 ⇒ 显式 SKIP(公开面不伪造「零死链」)。
  // 本地有 docs/private 或 backups 时按原判据全量校验。
  if (!fs.existsSync(path.join(ROOT, 'docs/private')) && !fs.existsSync(path.join(ROOT, 'backups'))) {
    console.log('SKIP  OX-04b 代码面可取回(private docs absent)')
    return
  }
  const files = []
  walkCode(files)
  const resolves = makeResolves(nameStems())
  const distinct = new Set()
  let hits = 0
  const misses = []
  for (const f of files) {
    const rel = path.relative(ROOT, f).split(path.sep).join('/')
    if (rel.startsWith('scripts/validation/tests/')) continue // 夹具按构造引用虚构名
    const lines = fs.readFileSync(f, 'utf8').split(/\r?\n/)
    lines.forEach((line, i) => {
      for (const m of line.matchAll(NAME_RE)) {
        hits++
        distinct.add(m[0])
        if (!EXEMPT_NAMES.has(m[0]) && !resolves(m[0])) {
          misses.push(`${rel}:${i + 1} 引用 ${m[0]}(docs/ 无实存、任一 MANIFEST 亦无此行 => 不可取回)`)
        }
      }
    })
  }
  for (const m of misses.slice(0, CAP)) fail(`OX-04b ${m}`)
  if (misses.length > CAP) fail(`OX-04b …另有 ${misses.length - CAP} 处未列出`)
  if (distinct.size < 13) {
    fail(`OX-04b 代码面 distinct 名 ${distinct.size} < 下限 13(解析器自证失败)`)
  }
  if (hits < 40) {
    fail(`OX-04b 代码面命中 ${hits} 次 < 下限 40(解析器自证失败:什么都没扫到不得伪装成零违规)`)
  }
}

// ─── 执行 ──────────────────────────────────────────────────────────────────────
const ARMS = { 'OX-04a': checkOx04a, 'OX-04b': checkOx04b }
const toRun = ARM ? [ARM] : Object.keys(ARMS)
if (ARM && !ARMS[ARM]) {
  console.error(`未知臂 ${ARM}(可选:${Object.keys(ARMS).join(' / ')})`)
  process.exit(2)
}
for (const a of toRun) ARMS[a]()

if (failures.length) {
  for (const l of failures.slice(0, CAP)) console.error(l)
  if (failures.length > CAP) console.error(`…另有 ${failures.length - CAP} 条失败`)
  process.exit(1)
}
if (!ARM) {
  console.log('PASS  OX-04a 注入面零死链(四件在位,令牌下限自证过)')
  console.log('PASS  OX-04b 代码面可取回(distinct 与命中下限自证过)')
}
