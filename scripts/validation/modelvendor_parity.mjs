// OPAL_V1 D1 黄金语料 parity(镜像对账):TS 侧镜像(`webui/src/lib/domain/modelvendor.ts`)
// 与 Rust 侧(`../hermes-core/rust/foundation/ai-lexicon/src/modelvendor.rs` 的
// `golden_corpus_parity` 测试)对**同一份** `scripts/validation/modelvendor_corpus.json` 断言全等 ——
// 语料 = 契约(OP-02 臂;审计臂 OP-02 判定 = 本脚本零分歧退出)。
//
// 用法:node scripts/validation/modelvendor_parity.mjs
// 前置:语料 JSON 已由 `modelvendor_corpus.mjs` 生成并提交(include_str! 编译期依赖,
// cargo test 缺它硬失败 —— 本脚本只做 TS 侧对账,双实现对账 = cargo test + 本脚本合取)。
//
// Node ≥ 24 原生 type-stripping 直吞 TS 镜像(零 import、零 transform;镜像保持
// 纯函数即为此)。Rust 侧在同一语料上由 `cargo test -p hermes-core-ai-lexicon --lib
// modelvendor` 断言;两侧各自对语料全等 = 结构性保证「Rust/TS 判定一致」。
import { readFileSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..')
// OGANESSON_V1 T2.4:语料单源 = hermes-core 夹具;TS 镜像 = hermes-web 同级检出。
const family = join(root, '..')
const corpus = JSON.parse(
  readFileSync(
    join(family, 'hermes-core', 'rust', 'foundation', 'ai-lexicon', 'tests', 'fixtures', 'modelvendor_corpus.json'),
    'utf8',
  ),
)
if (!Array.isArray(corpus.entries) || corpus.entries.length < 400) {
  console.error(`语料缺失或规模不足:${corpus.entries?.length ?? 0}(须 ≥400)`)
  process.exit(1)
}

const { classify, MODEL_VENDOR_KEYS } = await import(
  // 绝对 file:// URL → 原生 type-stripping 可解析;相对串在 ESM 里没有扩展名解析。
  new URL(`file://${join(family, 'hermes-web', 'src', 'lib', 'domain', 'modelvendor.ts')}`).href
)

const keySet = new Set(MODEL_VENDOR_KEYS)
const mismatches = []
const seen = new Set()
let unknownKeys = new Set()

for (const e of corpus.entries) {
  if (!keySet.has(e.v)) unknownKeys.add(`${e.v}(${e.id})`)
  if (seen.has(e.id)) throw new Error(`语料 id 重复:${e.id}`)
  seen.add(e.id)
  const got = classify(e.id)
  if (got !== e.v) mismatches.push(`${e.id} → ${got}(期望 ${e.v})`)
}

if (unknownKeys.size) {
  console.error(`语料期望键不在 TS 闭集(共 ${unknownKeys.size}):${[...unknownKeys].slice(0, 10).join(' ')}`)
  process.exit(1)
}
if (mismatches.length) {
  console.error(`TS 镜像语料分歧 ${mismatches.length} 条(前 10):\n  ${mismatches.slice(0, 10).join('\n  ')}`)
  process.exit(1)
}

console.log(
  `modelvendor parity OK:${corpus.entries.length} 条 × ${keySet.size} 键闭集,TS 镜像与语料全等 ` +
  `(Rust 侧由同一语料的 cargo test 断言;双实现同语料全等 ⇒ 判定一致)`,
)