#!/usr/bin/env node
/**
 * LUTETIUM_V1 D1/BR-04:边界清单结构化对账(CI audit job 兜底;与 build.rs 守卫同规则)。
 * 直接解析全部成员 Cargo.toml(NEODYMIUM_V1 起 31 成员) 与 tools/boundary/edges.toml(零 cargo 依赖 —— 本脚本随
 * kit 发布资产分发(release.yml Stage kit release assets),消费环境仅有 node)。
 * 与守卫的差异 = 本脚本同时校验「edges.toml 声明的每条边都真实存在」(反向等集,防清单腐化)。
 * 规则唯一事实源 = tools/boundary/edges.toml;机检族 = constitution_audit BR 族。
 * V3-01 盲区封堵(与 edge_guard.rs 同批):①`target.'cfg(…)'.dependencies` 段同 dependencies
 * 判(注入实验实证旧版双闸同盲);②段内 `package = "hermes-router-…"` 改名按真实包名计入。
 * 行级解析的剩余盲区(多行内联表等非常规书写)由第三道闸 check_metadata.mjs(cargo metadata
 * 真实解析,CI 专用需工具链)兜底。
 */
import { readFileSync, existsSync } from 'node:fs'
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
const src = readFileSync(edgesPath, 'utf8')
const section = (key) => {
  // 行级解析:仅认整行 `key = [` 与整行 `]`,注释内的方括号/引号不构成边界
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

const members = sources.crates
const failures = []
const declared = new Map() // crate -> Set<dep> from edges
const declaredDev = new Map()
const parseEdge = (rec) => {
  const [l, r] = rec.split('>')
  return [l.trim(), r.trim()]
}
for (const rec of edges) {
  const [a, b] = parseEdge(rec)
  if (!declared.has(a)) declared.set(a, new Set())
  if (b) declared.get(a).add(b)
}
for (const rec of devEdges) {
  const [a, b] = parseEdge(rec)
  if (!declaredDev.has(a)) declaredDev.set(a, new Set())
  declaredDev.get(a).add(b)
}

for (const member of members) {
  const m = member.rel
  const manifest = readFileSync(join(member.dir, 'Cargo.toml'), 'utf8')
  const pkgName = manifest.match(/^name = "(.+)"$/m)?.[1]
  // 短名映射(与守卫同语义):hermes-router-X → X
  const shortOf = (n) => n?.startsWith('hermes-router-') ? n.slice('hermes-router-'.length) : null
  if (!shortOf(pkgName)) {
    failures.push(`${m}: 包名缺失或非 hermes-router- 前缀`)
    continue
  }
  const crate = shortOf(pkgName)
  // V3-01:段分类(与守卫 boundary_dep_kind 同语义)—— dev 段先判(".dependencies" 后缀
  // 与 "-dependencies" 字面不相交,但先 dev 后普通以自证);build-dependencies 不承载
  // use 级依赖,维持忽略(审计 §6.3)。
  const depKind = (s) =>
    s === 'dev-dependencies' || (s.startsWith('target.') && s.endsWith('.dev-dependencies'))
      ? 'dev-dependencies'
      : s === 'dependencies' || (s.startsWith('target.') && s.endsWith('.dependencies'))
        ? 'dependencies'
        : null
  // V3-01:改名包 —— 键别名不带前缀时按 package = "hermes-router-…" 真实名计入。
  const renamedPackage = (t) => {
    const i = t.indexOf('package')
    if (i < 0) return null
    const rest = t.slice(i + 'package'.length).trimStart()
    if (!rest.startsWith('=')) return null
    const m = rest.slice(1).trimStart().match(/^"(hermes-router-)([^"]+)"/)
    return m ? m[2] : null
  }
  // ext = 外部 crate 键名(ND-04b 负控实证缺陷修复:旧形 forbid_external 只对
  // 内部列表判定,外部 crate 从不入列 ⇒ 家族禁令在本闸结构性 no-op)。
  const deps = { dependencies: [], 'dev-dependencies': [], ext: { dependencies: [], 'dev-dependencies': [] } }
  let sectionName = ''
  for (const line of manifest.split('\n')) {
    const t = line.trim()
    if (t.startsWith('[')) { sectionName = t.slice(1, -1); continue }
    const kind = depKind(sectionName)
    if (!kind || !t || t.startsWith('#') || !t.includes('=')) continue
    const name = t.split('=')[0].trim().split('.')[0].trim()
    const renamed = renamedPackage(t)
    if (renamed) deps[kind].push(renamed)
    else if (shortOf(name)) deps[kind].push(shortOf(name))
    else deps.ext[kind].push(name)
  }
  const label = `${m} (${crate})`
  if (!declared.has(crate)) failures.push(`${label}: 未登记于 edges.toml`)
  for (const d of deps.dependencies) {
    if (!declared.get(crate)?.has(d)) failures.push(`${label}: [dependencies] hermes-router-${d} 未授权`)
  }
  for (const d of deps['dev-dependencies']) {
    if (!declaredDev.get(crate)?.has(d)) failures.push(`${label}: [dev-dependencies] hermes-router-${d} 无 dev_edges 豁免`)
  }
  for (const rec of forbids) {
    const [a, ext] = rec.split('!')
    if (a.trim() !== crate) continue
    if (deps.ext.dependencies.includes(ext.trim())) failures.push(`${label}: [dependencies] 禁含 ${ext.trim()}(家族禁令)`)
  }
  if (!existsSync(join(member.dir, 'build.rs'))) failures.push(`${label}: build.rs 缺失(BR-02)`)
  else {
    const buildRs = readFileSync(join(member.dir, 'build.rs'), 'utf8')
    if (!/^\s*include!\("[^"\n]*edge_guard\.rs"\);/m.test(buildRs)) failures.push(`${label}: build.rs 未接共享 edge_guard.rs`)
    // WO-156 起 RD 自持守卫(RD tools/boundary/edge_guard.rs + rules.txt);外仓既可用
    // 自持副本,也可接兄弟 TH 守卫。两形都必须真实 include edge_guard.rs。
    const sibling = /^\s*include!\("\.\.\/\.\.\/\.\.\/hermes-router\/tools\/boundary\/edge_guard\.rs"\);/m
    const selfHeld = /^\s*include!\("\.\.\/\.\.\/tools\/boundary\/edge_guard\.rs"\);/m
    if (member.external && !sibling.test(buildRs) && !selfHeld.test(buildRs)) failures.push(`${label}: 外仓 build.rs 未接自持或批准兄弟 TH 守卫`)
  }
  // 反向等集:清单里声明的边必须真实存在(防清单腐化成第二份假账)
  for (const d of declared.get(crate) ?? []) {
    if (!deps.dependencies.includes(d)) failures.push(`${label}: edges.toml 声明的 hermes-router-${d} 在 Cargo.toml 中不存在(清单腐化)`)
  }
  for (const d of declaredDev.get(crate) ?? []) {
    if (!deps['dev-dependencies'].includes(d) && !deps.ext['dev-dependencies'].includes(d)) failures.push(`${label}: dev_edges 声明的 ${d} 在 [dev-dependencies] 中不存在(清单腐化)`)
  }
}

if (failures.length > 0) {
  console.error(`FAIL: boundary check ${failures.length} 项违规(单源清单 tools/boundary/edges.toml;跨域新边须 ADR)`)
  for (const f of failures) console.error(`  - ${f}`)
  process.exit(1)
}
console.log(`PASS  boundary check: ${members.length} crate × edges(${edges.length})/dev_edges(${devEdges.length})/forbid_external(${forbids.length}) 双向等集`)
