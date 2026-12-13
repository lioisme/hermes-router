/**
 * 模型厂商匹配引擎 v2 镜像(OPAL_V1 D1;与 `rust/foundation/shared/src/modelvendor.rs`
 * **逐行同构**,黄金语料 parity 锁死 —— 改本文件必须同步 Rust 表与语料,否则
 * `cargo test modelvendor` / `vitest modelvendor` / `modelvendor_parity.mjs` 三处
 * 判红)。
 *
 * 设计(令①裁定):
 *  * `normalize_model_id` 归一化链单源:小写 → `split('/')` 取末段 → 剥聚合商前缀
 *    → 剥合法日期后缀(合法月日才剥,`-9b` 类尺寸恒保护)→ 变体/量化后缀剥至
 *    不动点 → 版本分隔符归一 + 下划线折连字符;
 *  * 模式表锚定互斥(`Kind.Starts` = 起点前缀,`Kind.Dot` = 任一点段起点;
 *    无 contains 中缀匹配),归属与遍历顺序无关;先专后泛保留(微调品牌先于家族);
 *  * `classify` 纯函数(与 Rust `classify` 同形):空串 → `unknown`(无锚不猜),
 *    未命中 → `other`(不伪造)。判定在归一化串上做锚定匹配,纯函数幂等。
 *
 * 本模块是**纯镜像**:零 import、零 DOM、零池依赖 —— parity 脚本可裸跑;
 * 池资产映射属呈现层,住 `modelIcons.ts`(吃 `classify` 输出 → wire 键 → 池键)。
 * 消费面(D1 判据 AC-01):模型图标 / 统计分组(后端归因)/ 榜色三面同归。
 */

/** Rust `ModelVendor::ALL` 的 92 枚 wire 键(与 `as_str()` 全等;改闭集三处同改;
 *  `dbrx` = Rust `Databricks` 的 wire 键 —— 池基名,`databricks` 非键)。
 *  PLUMBUM_V1 D1(业主令①):值域重键到 lobe「模型方」(池 `category` 为 `Model`)——
 *  机构级 `Provider` 键按家族级折入模型方键;无模型方键的品牌保留服务方兜底
 *  (登记见 `rust/foundation/shared/src/modelvendor.rs` 模块头 + `identity_sets.mjs` ③c)。 */
export type ModelVendorKey =
  | 'openai' | 'claude' | 'google' | 'gemini' | 'gemma' | 'palm' | 'meta' | 'mistral' | 'commanda' | 'grok' | 'aya' | 'codex' | 'dalle' | 'sora'
  | 'deepseek' | 'agnesai' | 'ai21' | 'perplexity' | 'reka' | 'microsoft'
  | 'nvidia' | 'dbrx' | 'snowflake' | 'ibm' | 'lg' | 'upstage' | 'tii'
  | 'yandex' | 'liquid' | 'nousresearch' | 'openchat' | 'inflection'
  | 'deepcogito' | 'arcee' | 'essentialai' | 'dolphin' | 'briaai' | 'nova'
  | 'stability' | 'flux' | 'ideogram' | 'recraft' | 'luma' | 'runway' | 'pika'
  | 'midjourney' | 'elevenlabs' | 'fishaudio' | 'suno' | 'udio' | 'coqui'
  | 'jina' | 'voyage' | 'baai' | 'chatglm' | 'glmv' | 'cogview' | 'cogvideo' | 'codegeex' | 'qwen' | 'moonshot' | 'minimax'
  | 'baichuan' | 'stepfun' | 'wenxin' | 'hunyuan' | 'spark' | 'yi'
  | 'sensenova' | 'doubao' | 'internlm' | 'rwkv' | 'xiaomimimo' | 'longcat'
  | 'skywork' | 'kwaipilot' | 'kling' | 'kolors' | 'vidu' | 'pixverse' | 'alephalpha'
  | 'assemblyai' | 'deepl' | 'doc2x' | 'docsearch' | 'infinigence' | 'livekit'
  | 'metaai' | 'nanobanana' | 'vectorizerai' | 'other' | 'unknown'

/** 闭集全集(与 Rust `ALL` 同序同值;spec 断言零漂移)。 */
export const MODEL_VENDOR_KEYS: readonly ModelVendorKey[] = [
  'openai', 'claude', 'google',
  'gemini', 'gemma', 'palm', 'meta', 'mistral', 'commanda', 'grok', 'aya', 'codex', 'dalle',
  'sora',
  'deepseek', 'agnesai', 'ai21', 'perplexity', 'reka', 'microsoft', 'nvidia',
  'dbrx', 'snowflake', 'ibm', 'lg', 'upstage', 'tii', 'yandex', 'liquid',
  'nousresearch', 'openchat', 'inflection', 'deepcogito', 'arcee', 'essentialai',
  'dolphin', 'briaai', 'nova', 'stability', 'flux', 'ideogram', 'recraft', 'luma',
  'runway', 'pika', 'midjourney', 'elevenlabs', 'fishaudio', 'suno', 'udio',
  'coqui', 'jina', 'voyage', 'baai', 'chatglm', 'glmv', 'cogview', 'cogvideo',
  'codegeex', 'qwen', 'moonshot', 'minimax',
  'baichuan', 'stepfun', 'wenxin', 'hunyuan', 'spark', 'sensenova',
  'doubao', 'internlm', 'rwkv', 'xiaomimimo', 'longcat', 'skywork',
  'kwaipilot', 'kling',
  'kolors', 'vidu', 'pixverse', 'alephalpha', 'assemblyai', 'deepl',
  'doc2x', 'docsearch', 'infinigence', 'livekit', 'metaai', 'nanobanana',
  'vectorizerai', 'yi', 'other', 'unknown',
]

/** 聚合商/托管转发前缀(与 Rust `AGGREGATOR_PREFIXES` 逐项同序)。 */
const AGGREGATOR_PREFIXES: readonly string[] = [
  'blian-', 'blian_', 'aihubmix-', 'aihub-', 'ahm-', 'alicloud-', 'azure-', 'baidu-', 'cbs-', 'cc-',
  'sf-', 'web-', 'deepinfra-', 'groq-', 'nvidia-', 'sophnet-', 'siliconflow-',
  'chutes-', 'huoshan-', 'coding-', 'dmxapi-', 'perplexity-', 'ai21-', 'openai-',
  'dmxapi_', 'aistudio_', 'databricks-', 'cerebras-', 'z-ai-', 'umans-',
  'replicate-', 'openrouter-', 'together-', 'fireworks-', 'novita-',
]

/** 变体后缀(与 Rust `VARIANT_SUFFIXES` 同序同值;刻意收窄:
 *  SKU 档词不剥,`-turbo` 亦不剥 —— `hy-turbo` 剥成裸 `hy` 会丢腾讯混元锚)。 */
const VARIANT_SUFFIXES: readonly string[] = ['-instruct', '-chat', '-preview', '-latest']

/** 量化后缀(与 Rust `QUANT_SUFFIXES` 同序同值)。 */
const QUANT_SUFFIXES: readonly string[] = [
  '-fp8', '-fp16', '-bf16', '-awq', '-int4', '-int8', '-gguf', '-gptq', '-q4',
  '-q4_0', '-q4_k_m', '-q4_k_s', '-q5', '-q5_k_m', '-q5_k_s', '-q6_k',
  '-q8', '-q8_0', '-q3_k_m', '-q2_k', '-f16',
]

/** 锚定种类:`Starts` = 起点前缀;`Dot` = 任一点段起点(Rust `Kind`)。 */
type Kind = 's' | 'd'

interface Pattern { k: Kind; n: string; v: ModelVendorKey }

const p = (k: Kind, n: string, v: ModelVendorKey): Pattern => ({ k, n, v })

/** 有序匹配表(与 Rust `PATTERNS` **逐行同序同值**;顺序即语义,禁重排)。 */
const PATTERNS: readonly Pattern[] = [
  // ── 微调/作品品牌先于基座家族(作者权先于基座)────────────────────────
  p('s', 'dolphin', 'dolphin'),
  p('s', 'hermes', 'nousresearch'),
  p('s', 'nous-', 'nousresearch'),
  p('s', 'openchat', 'openchat'),
  // ── 厂商命名空间 / 自报前缀(bedrock 虚线 ARN 形态经 Dot 锚定)──────────
  p('s', 'openai', 'openai'),
  p('d', 'anthropic', 'claude'),
  p('s', 'claude', 'claude'),
  p('d', 'google', 'google'),
  p('s', 'gemini', 'gemini'),
  p('s', 'gemma', 'gemma'),
  p('s', 'palm-', 'palm'),
  p('s', 'imagen', 'google'),
  p('s', 'veo', 'google'),
  p('s', 'learnlm', 'google'),
  p('s', 'lyria', 'google'),
  p('s', 'nano-banana', 'nanobanana'),
  // OPAL_V1 D1 语料补锚(上游 models.json ownedBy 实证):deep-research-* =
  // Google;text-embedding-0xx = Google 裸嵌入线(OpenAI 只有 -3/-ada 两 SKU);
  // text-multilingual-embedding-* = Google 多语嵌入;paligemma = Google
  // PaLI-Gemma(NIM 托管,作者归 Google)。
  p('s', 'deep-research', 'gemini'),
  p('s', 'text-embedding-0', 'google'),
  p('s', 'text-multilingual-embedding', 'google'),
  p('s', 'paligemma', 'gemma'),
  p('s', 'meta-llama', 'meta'),
  // metaai 必须先于 Dot "meta"(点段锚定会吞进 Meta;先专后泛)。
  p('s', 'metaai', 'metaai'),
  p('d', 'meta', 'meta'),
  p('s', 'llama', 'meta'),
  p('d', 'mistralai', 'mistral'),
  p('s', 'deepseek', 'deepseek'),
  p('s', 'deepseek-ai', 'deepseek'),
  p('s', 'zhipu', 'chatglm'),
  p('d', 'qwen', 'qwen'),
  p('d', 'moonshotai', 'moonshot'),
  p('s', 'moonshot', 'moonshot'),
  p('s', '01-ai', 'yi'),
  p('s', '01ai', 'yi'),
  p('d', 'microsoft', 'microsoft'),
  p('d', 'nvidia', 'nvidia'),
  p('s', 'hymba', 'nvidia'),
  p('d', 'xai', 'grok'),
  p('s', 'grok', 'grok'),
  p('d', 'amazon', 'nova'),
  p('d', 'cohere', 'commanda'),
  p('s', 'c4ai-', 'aya'),
  p('d', 'ai21', 'ai21'),
  p('d', 'minimax', 'minimax'),
  p('s', 'bytedance', 'doubao'),
  p('s', 'agnes', 'agnesai'),
  p('s', 'yandex', 'yandex'),
  // ── OpenAI 系(线名与型号名;o 系必须前缀)──────────────────────────
  p('s', 'gpt', 'openai'),
  p('s', 'chatgpt', 'openai'),
  p('s', 'dall', 'dalle'),
  p('s', 'whisper', 'openai'),
  p('s', 'tts-', 'openai'),
  p('s', 'text-embedding-3', 'openai'),
  p('s', 'text-embedding-ada', 'openai'),
  p('s', 'text-moderation', 'openai'),
  p('s', 'codex', 'codex'),
  p('s', 'davinci', 'openai'),
  p('s', 'babbage', 'openai'),
  p('s', 'sora', 'sora'),
  p('s', 'o1', 'openai'),
  p('s', 'o3', 'openai'),
  p('s', 'o4', 'openai'),
  // ── Mistral 家族(线名逐枚,家族串最后)───────────────────────────────
  p('s', 'mixtral', 'mistral'),
  p('s', 'codestral', 'mistral'),
  p('s', 'ministral', 'mistral'),
  p('s', 'pixtral', 'mistral'),
  p('s', 'voxtral', 'mistral'),
  p('s', 'magistral', 'mistral'),
  p('s', 'devstral', 'mistral'),
  p('s', 'mathstral', 'mistral'),
  p('s', 'open-mistral', 'mistral'),
  p('s', 'open-mixtral', 'mistral'),
  p('s', 'labs-mistral', 'mistral'),
  p('s', 'labs-pixtral', 'mistral'),
  p('s', 'mistral', 'mistral'),
  // ── 国际其余 ─────────────────────────────────────────────────────────
  p('s', 'command', 'commanda'),
  p('s', 'tiny-aya', 'aya'),
  p('s', 'aya-', 'aya'),
  p('s', 'jamba', 'ai21'),
  p('s', 'sonar', 'perplexity'),
  p('s', 'pplx', 'perplexity'),
  p('s', 'perplexity', 'perplexity'),
  p('s', 'reka', 'reka'),
  p('s', 'phi', 'microsoft'),
  p('s', 'nemotron', 'nvidia'),
  p('s', 'cosmos-', 'nvidia'),
  p('s', 'nv-embed', 'nvidia'),
  p('s', 'dbrx', 'dbrx'),
  p('s', 'databricks', 'dbrx'),
  p('s', 'arctic', 'snowflake'),
  p('s', 'snowflake', 'snowflake'),
  p('s', 'granite', 'ibm'),
  p('s', 'exaone', 'lg'),
  p('s', 'solar', 'upstage'),
  p('s', 'upstage', 'upstage'),
  p('s', 'falcon', 'tii'),
  p('s', 'lfm', 'liquid'),
  p('s', 'liquid', 'liquid'),
  p('s', 'inflection', 'inflection'),
  p('s', 'deepcogito', 'deepcogito'),
  p('s', 'cdg-', 'deepcogito'),
  p('s', 'arcee', 'arcee'),
  p('s', 'trinity-', 'arcee'),
  p('s', 'essentialai', 'essentialai'),
  p('s', 'bria', 'briaai'),
  p('s', 'fibo', 'briaai'),
  p('s', 'nova-', 'nova'),
  p('s', 'titan-', 'nova'),
  // ── 图像 / 视频 / 音频作者 ───────────────────────────────────────────
  p('s', 'stable-', 'stability'),
  p('s', 'sdxl', 'stability'),
  p('s', 'sd3', 'stability'),
  p('s', 'flux', 'flux'),
  p('s', 'ideogram', 'ideogram'),
  p('s', 'recraft', 'recraft'),
  p('s', 'luma', 'luma'),
  p('s', 'photon', 'luma'),
  p('s', 'runway', 'runway'),
  p('s', 'pika', 'pika'),
  p('s', 'midjourney', 'midjourney'),
  p('s', 'elevenlabs', 'elevenlabs'),
  p('s', 'fishaudio', 'fishaudio'),
  p('s', 'fish-speech', 'fishaudio'),
  p('s', 'suno', 'suno'),
  p('s', 'udio', 'udio'),
  p('s', 'coqui', 'coqui'),
  p('s', 'jina', 'jina'),
  p('s', 'voyage', 'voyage'),
  p('s', 'bge', 'baai'),
  p('s', 'aquila', 'baai'),
  // ── 中国作者 ─────────────────────────────────────────────────────────
  p('s', 'glmv', 'glmv'),
  p('s', 'glm', 'chatglm'),
  p('s', 'chatglm', 'chatglm'),
  p('s', 'codegeex', 'codegeex'),
  p('s', 'cogview', 'cogview'),
  p('s', 'cogvideo', 'cogvideo'),
  p('s', 'cogvlm', 'glmv'),
  p('s', 'qingyan', 'chatglm'),
  p('s', 'qwq', 'qwen'),
  p('s', 'qvq', 'qwen'),
  p('s', 'tongyi', 'qwen'),
  p('s', 'wanx', 'qwen'),
  p('s', 'wan2', 'qwen'),
  p('s', 'wan', 'qwen'),
  p('s', 'kimi', 'moonshot'),
  p('s', 'k3-', 'moonshot'),
  p('s', 'abab', 'minimax'),
  p('s', 'hailuo', 'minimax'),
  p('s', 'baichuan', 'baichuan'),
  p('s', 'step', 'stepfun'),
  p('s', 'ernie', 'wenxin'),
  p('s', 'wenxin', 'wenxin'),
  p('s', 'baidu', 'wenxin'),
  p('s', 'hunyuan', 'hunyuan'),
  p('s', 'tencent', 'hunyuan'),
  p('s', 'hy3', 'hunyuan'),
  p('s', 'hy4', 'hunyuan'),
  p('s', 'hy-', 'hunyuan'),
  p('s', 'spark', 'spark'),
  // 归一化把 `yi_` 折为 `yi-`,零一万物(lobe 模型方键 `yi`)单键承接。
  p('s', 'yi-', 'yi'),
  p('s', 'sensenova', 'sensenova'),
  p('s', 'sensechat', 'sensenova'),
  p('s', 'sensevoice', 'sensenova'),
  p('s', 'sensecoder', 'sensenova'),
  p('s', 'doubao', 'doubao'),
  p('s', 'kat-coder', 'doubao'),
  p('s', 'skylark', 'doubao'),
  p('s', 'seedance-', 'doubao'),
  p('s', 'seedream-', 'doubao'),
  p('s', 'seed-', 'doubao'),
  p('s', 'internlm', 'internlm'),
  p('s', 'rwkv', 'rwkv'),
  p('s', 'mimo', 'xiaomimimo'),
  p('s', 'xiaomi', 'xiaomimimo'),
  p('s', 'longcat', 'longcat'),
  p('s', 'skywork', 'skywork'),
  p('s', 'tiangong', 'skywork'),
  p('s', 'kwaipilot', 'kwaipilot'),
  p('s', 'kling', 'kling'),
  p('s', 'kolors', 'kolors'),
  p('s', 'vidu', 'vidu'),
  p('s', 'pixverse', 'pixverse'),
  // ── THALLIUM_V1 D5.2 扩容键(先专后泛;前缀锚定防子串误中)──────────────
  p('s', 'alephalpha', 'alephalpha'),
  p('s', 'assemblyai', 'assemblyai'),
  p('s', 'universal-', 'assemblyai'),
  p('s', 'deepl', 'deepl'),
  p('s', 'doc2x', 'doc2x'),
  p('s', 'docsearch', 'docsearch'),
  p('s', 'infinigence', 'infinigence'),
  p('s', 'livekit', 'livekit'),
  p('s', 'nanobanana', 'nanobanana'),
  p('s', 'vectorizer', 'vectorizerai'),
]

/**
 * 尾部合法日期剥(与 Rust `strip_legal_date_tail` 同构):`-YYYY-MM-DD`(按
 * 倒数第 11/第 6 位判形,rfind 只给最后一段)、`-YYYYMMDD`/`-YYMMDD`/`-YYMM`/
 * `-MMDD`(纯数字尾);月 1-12 且日 1-31 才剥,`-9b` 类尺寸恒保护。
 */
function stripLegalDateTail(s: string): string | null {
  const legal = (m: number, d: number): boolean => m >= 1 && m <= 12 && d >= 1 && d <= 31
  const n = s.length
  if (n >= 11 && s[n - 11] === '-' && s[n - 6] === '-') {
    // Rust 侧按 `ymd[..4].parse().ok()?` 逐段解析,失败即整函数 None;
    // 镜像用「纯数字段」正则先判形,等价于 parse 失败路径(禁科学计数法 `1e3` 形态)。
    const ymd = s.slice(n - 10)
    if (!/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/.test(ymd)) return null
    const y = Number(ymd.slice(0, 4))
    const m = Number(ymd.slice(5, 7))
    const d = Number(ymd.slice(8, 10))
    return y >= 2000 && y <= 2099 && legal(m, d) ? s.slice(0, n - 11) : null
  }
  const dash = s.lastIndexOf('-')
  if (dash < 0) return null
  const tail = s.slice(dash + 1)
  if (!/^[0-9]+$/.test(tail)) return null
  if (tail.length === 8 && tail.startsWith('20')) {
    const m = Number(tail.slice(4, 6))
    const d = Number(tail.slice(6))
    return legal(m, d) ? s.slice(0, dash) : null
  }
  if (tail.length === 6 && tail[0] === '2') {
    const m = Number(tail.slice(2, 4))
    const d = Number(tail.slice(4))
    return legal(m, d) ? s.slice(0, dash) : null
  }
  if (tail.length === 5 && tail[0] === '2') {
    const m = Number(tail.slice(3))
    return m >= 1 && m <= 12 ? s.slice(0, dash) : null
  }
  if (tail.length === 4) {
    const m = Number(tail.slice(0, 2))
    const d = Number(tail.slice(2))
    return legal(m, d) ? s.slice(0, dash) : null
  }
  return null
}

/**
 * 模型 id 归一化链(与 Rust `normalize_model_id` 六步同构):
 * 小写 → split('/') 取末段 → 剥聚合商前缀 → 剥 @tag 与合法日期至不动点 →
 * 变体/量化剥至不动点 → 版本分隔符归一 + 下划线折连字符。
 */
export function normalizeModelId(modelId: string): string {
  let s = modelId.trim().toLowerCase()
  // ⓪ 客户端上下文标记(`[1M]`):不是模型名的一部分(PLATINUM_V2 D1)
  if (s.endsWith('[1m]')) {
    const rest = s.slice(0, -4).trimEnd()
    if (rest) s = rest
  }
  // ① 命名空间剥除:取最后一个 `/` 段(上游把作者放命名空间位时,模型名才是判别位);
  //    与 Rust `rsplit('/').next()` 同形 —— 末段为空(尾部斜杠)则保留原串。
  const parts = s.split('/')
  const leaf = parts.at(-1) ?? ''
  if (leaf) s = leaf
  for (const prefix of AGGREGATOR_PREFIXES) {
    if (s.startsWith(prefix)) {
      const rest = s.slice(prefix.length)
      if (rest) s = rest
      break
    }
  }
  const at = s.indexOf('@')
  if (at >= 0 && at + 1 < s.length) s = s.slice(0, at)
  for (;;) {
    const rest = stripLegalDateTail(s)
    if (rest === null || rest.length === 0 || rest === s) break
    s = rest
  }
  for (;;) {
    let next: string | null = null
    outer: for (const sfx of [...VARIANT_SUFFIXES, ...QUANT_SUFFIXES]) {
      if (s.endsWith(sfx) && s.length > sfx.length) {
        const rest = s.slice(0, s.length - sfx.length)
        if (rest !== s) { next = rest; break outer }
      }
    }
    if (next === null) break
    s = next
  }
  let out = ''
  for (let i = 0; i < s.length; i++) {
    const ch = s[i]!
    const prevDigit = i > 0 && /[0-9]/.test(s[i - 1]!)
    const nextDigit = i + 1 < s.length && /[0-9]/.test(s[i + 1]!)
    if (prevDigit && nextDigit && (ch === '.' || ch === ',' || ch === 'p' || ch === '_')) out += '-'
    else if (ch === '_') out += '-'
    else out += ch
  }
  return out
}

function patternHits(pat: Pattern, lower: string): boolean {
  if (pat.k === 's') return lower.startsWith(pat.n)
  return lower.split('.').some(seg => seg.startsWith(pat.n))
}

/**
 * 模型 id 原串 → 模型厂商 wire 键(与 Rust `classify` 同形):空串 → `unknown`,
 * 未命中 → `other`。判定在归一化串上做锚定匹配,纯函数幂等。
 */
export function classify(modelId: string): ModelVendorKey {
  const s = modelId.trim()
  if (!s) return 'unknown'
  const lower = normalizeModelId(s)
  for (const pat of PATTERNS) {
    if (patternHits(pat, lower)) return pat.v
  }
  return 'other'
}