import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { classify, MODEL_VENDOR_KEYS, normalizeModelId } from '@/lib/domain/modelvendor'

/**
 * 模型厂商匹配引擎 v2 前端镜像判据(OPAL_V1 D1;与
 * `rust/foundation/shared/src/modelvendor.rs` 的 `#[cfg(test)]` 段**逐条同形**)。
 *
 * 契约链:黄金语料(`scripts/validation/modelvendor_corpus.json`,1003 条 / 57 键,
 * 由 `modelvendor_corpus.mjs` 从 cherry models.json 938 抽样 + 反例集生成并提交)
 * 是唯一对账面 —— cargo test 与 vitest 同读该文件,Rust/TS 双侧断言全等;
 * 镜像与 Rust 表逐行同构,语料 = 契约(OP-02 臂)。
 *
 * 本 spec 五件事:
 *  ① 黄金语料 parity(同一 JSON,`classify(id) === v`,`v` 必须在闭集,id 无重复);
 *  ② 归一化链 golden vectors(六步各取样,与 Rust `normalize_chain_golden` 逐条相同);
 *  ③ 闭集自洽:81 枚 wire 键、`other`/`unknown` 哨兵、顺序即 Rust `ALL` 序;
 *  ④ 黄金主流用例(与 Rust `golden_mainstream_model_ids` / `golden_chinese_model_vendors`
 *     逐条相同,含 OPAL_D1 判据三例);
 *  ⑤ 哨兵与误中防御(与 Rust `sentinels_and_misfire_guards` 相同)。
 */

const corpus = JSON.parse(
  // 路径式样与 `stack-and-focus-single-source.spec.ts` 一致(dirname + join):
  // 本仓 vitest 下 `new URL(相对串, import.meta.url)` 抛「The URL must be of
  // scheme file」(实测)。层级 = `src/lib/__tests__` → 仓库根 `scripts/…`。
  readFileSync(
    join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', '..', '..', 'scripts', 'validation', 'modelvendor_corpus.json'),
    'utf-8',
  ),
) as { entries: Array<{ id: string, v: string }> }

describe('黄金语料 parity(与 Rust 同读同一 JSON;语料 = 契约)', () => {
  it('语料规模与键面:≥400 条、v 全在闭集、id 无重复', () => {
    expect(corpus.entries.length, '黄金语料须 ≥400 条').toBeGreaterThanOrEqual(400)
    const keySet = new Set<string>(MODEL_VENDOR_KEYS)
    const seen = new Set<string>()
    for (const e of corpus.entries) {
      expect(keySet.has(e.v), `语料期望键不在闭集: ${e.v} (${e.id})`).toBe(true)
      expect(seen.has(e.id), `语料 id 重复: ${e.id}`).toBe(false)
      seen.add(e.id)
    }
  })

  it('全量全等:classify(id) === v(TS 镜像与 Rust 对同语料同断言)', () => {
    const mismatches: Array<[string, string, string]> = []
    for (const e of corpus.entries) {
      const got = classify(e.id)
      if (got !== e.v) mismatches.push([e.id, got, e.v])
    }
    expect(mismatches, `语料分歧 ${mismatches.length} 条: ${mismatches.slice(0, 5).map(m => `${m[0]} → ${m[1]}≠${m[2]}`).join('; ')}`).toEqual([])
  })
})

describe('归一化链 golden vectors(与 Rust `normalize_chain_golden` 逐条同形)', () => {
  it('命名空间剥除 + 聚合商前缀', () => {
    expect(normalizeModelId('openai/gpt-4o')).toBe('gpt-4o')
    expect(normalizeModelId('deepseek-ai/DeepSeek-V3')).toBe('deepseek-v3')
    expect(normalizeModelId('azure-gpt-4o')).toBe('gpt-4o')
    expect(normalizeModelId('siliconflow-01-ai/Yi-1.5-34B')).toBe('yi-1-5-34b')
    expect(normalizeModelId('openrouter/auto')).toBe('auto')
  })

  it('合法日期剥(月日合法才剥;`-9b` 尺寸恒保护;MMDD/YYMMDD/YYYYMMDD 三形态)', () => {
    expect(normalizeModelId('gpt-4o-2024-08-06')).toBe('gpt-4o')
    expect(normalizeModelId('claude-sonnet-4-5-20250929')).toBe('claude-sonnet-4-5')
    expect(normalizeModelId('kimi-k2-250905')).toBe('kimi-k2')
    expect(normalizeModelId('llava-v1.6-0802')).toBe('llava-v1-6')
  })

  it('尺寸恒保护(尾非纯数字串或月日非法):`-9b`/`-235b`/`-2024`(MM=20 非法)', () => {
    expect(normalizeModelId('glm-4-9b')).toBe('glm-4-9b')
    expect(normalizeModelId('qwen3-235b')).toBe('qwen3-235b')
    expect(normalizeModelId('gpt-4o-2024')).toBe('gpt-4o-2024')
  })

  it('变体/量化剥至不动点(`-turbo` 不剥 —— `hy-turbo` 剥成裸 `hy` 会丢锚)', () => {
    expect(normalizeModelId('mistral-large-latest')).toBe('mistral-large')
    expect(normalizeModelId('deepseek-chat')).toBe('deepseek')
    expect(normalizeModelId('gpt-4-turbo')).toBe('gpt-4-turbo')
    expect(normalizeModelId('glm-4.5-fp8')).toBe('glm-4-5')
  })

  it('版本分隔符归一 + 下划线折连字符', () => {
    expect(normalizeModelId('claude-3.5-sonnet')).toBe('claude-3-5-sonnet')
    expect(normalizeModelId('qwen3,5')).toBe('qwen3-5')
    expect(normalizeModelId('gpt-4p5')).toBe('gpt-4-5')
    expect(normalizeModelId('yi_34b')).toBe('yi-34b')
  })
})

describe('闭集自洽(92 枚 wire 键;顺序 = Rust `ALL` 序)', () => {
  it('MODEL_VENDOR_KEYS 与 Rust ALL 同序同值(判据:长度为 92 + 哨兵在位)', () => {
    expect(MODEL_VENDOR_KEYS.length, '闭集须 92 枚').toBe(92)
    expect(MODEL_VENDOR_KEYS[0]).toBe('openai')
    expect(MODEL_VENDOR_KEYS[1]).toBe('claude') // PLUMBUM_V1 D1:anthropic → lobe 模型方键 claude
    expect(MODEL_VENDOR_KEYS[13]).toBe('sora')
    expect(MODEL_VENDOR_KEYS[20]).toBe('nvidia')
    expect(MODEL_VENDOR_KEYS[21]).toBe('dbrx') // Databricks 的 wire 键 = 池基名
    expect(MODEL_VENDOR_KEYS[76]).toBe('kolors')
    expect(MODEL_VENDOR_KEYS[89]).toBe('yi') // zeroone(Provider)退役 ⇒ 模型方键 yi 单键承接
    expect(MODEL_VENDOR_KEYS[90]).toBe('other')
    expect(MODEL_VENDOR_KEYS[91]).toBe('unknown')
    expect(new Set(MODEL_VENDOR_KEYS).size, 'wire 键须唯一').toBe(92)
  })
})

describe('黄金主流用例(与 Rust `golden_mainstream_model_ids` 逐条同形)', () => {
  it('OpenAI 系(含命名空间与 o 系前缀;日期剥后仍正判)', () => {
    expect(classify('gpt-4o')).toBe('openai')
    expect(classify('gpt-5-mini')).toBe('openai')
    expect(classify('chatgpt-4o-latest')).toBe('openai')
    expect(classify('o3-mini')).toBe('openai')
    expect(classify('o4-mini')).toBe('openai')
    expect(classify('codex-mini-latest')).toBe('codex')
    expect(classify('dall-e-3')).toBe('dalle')
    expect(classify('whisper-1')).toBe('openai')
    expect(classify('text-embedding-3-large')).toBe('openai')
    expect(classify('openai/gpt-4o')).toBe('openai')
    // OPAL_D1 判据例一:日期后缀剥除后仍正判
    expect(classify('gpt-4o-2024-08-06')).toBe('openai')
  })

  it('Anthropic / Google / Meta / xAI(含 bedrock 虚线点段锚定)', () => {
    expect(classify('claude-sonnet-4-5')).toBe('claude')
    expect(classify('anthropic.claude-3-5-sonnet')).toBe('claude')
    expect(classify('gemini-2.5-pro')).toBe('gemini')
    expect(classify('gemma-3-27b')).toBe('gemma')
    expect(classify('nano-banana')).toBe('nanobanana')
    expect(classify('meta-llama/Llama-3-70b')).toBe('meta')
    expect(classify('llama-4-scout')).toBe('meta')
    expect(classify('grok-4')).toBe('grok')
    expect(classify('xai/grok-3')).toBe('grok')
  })

  it('DeepSeek / Mistral / Cohere / 国际阵营', () => {
    expect(classify('deepseek-chat')).toBe('deepseek')
    expect(classify('deepseek-ai/DeepSeek-V3')).toBe('deepseek')
    expect(classify('deepseek-r1')).toBe('deepseek')
    // OPAL_D1 判据例二:先专后泛不破(deepseek 蒸馏 qwen 仍是 deepseek 的作品)
    expect(classify('deepseek-r1-distill-qwen-32b')).toBe('deepseek')
    expect(classify('mistral-large-latest')).toBe('mistral')
    expect(classify('mixtral-8x7b')).toBe('mistral')
    expect(classify('codestral-latest')).toBe('mistral')
    expect(classify('ministral-8b')).toBe('mistral')
    expect(classify('command-r-plus')).toBe('commanda')
    expect(classify('us.cohere.command-r')).toBe('commanda')
    expect(classify('aya-expanse-32b')).toBe('aya')
    expect(classify('jamba-1.5-large')).toBe('ai21')
    expect(classify('sonar-pro')).toBe('perplexity')
    expect(classify('phi-4')).toBe('microsoft')
    expect(classify('phi-3-mini')).toBe('microsoft')
    expect(classify('gpt-oss-20b')).toBe('openai')
    expect(classify('gpt-oss-120b')).toBe('openai')
    expect(classify('nemotron-70b')).toBe('nvidia')
    expect(classify('hymba-1.5b')).toBe('nvidia')
    expect(classify('dbrx-instruct')).toBe('dbrx')
    expect(classify('snowflake-arctic-embed')).toBe('snowflake')
    expect(classify('granite-3.1-8b')).toBe('ibm')
    expect(classify('exaone-3.5')).toBe('lg')
    expect(classify('solar-pro')).toBe('upstage')
    expect(classify('falcon-180b')).toBe('tii')
    expect(classify('yandexgpt')).toBe('yandex')
    expect(classify('lfm-7b')).toBe('liquid')
    expect(classify('Nous-Hermes-2-Mixtral')).toBe('nousresearch')
    // 微调品牌先于基座家族
    expect(classify('dolphin-mixtral')).toBe('dolphin')
  })

  it('Amazon Nova / Cohere For AI / 嵌入·图像·视频·音频作者', () => {
    expect(classify('us.amazon.nova-lite-v1:0')).toBe('nova')
    expect(classify('nova-pro')).toBe('nova')
    expect(classify('titan-embed-g1-text-02')).toBe('nova')
    expect(classify('c4ai-embedding-2-2024')).toBe('aya')
    expect(classify('bge-m3')).toBe('baai')
    expect(classify('voyage-3')).toBe('voyage')
    expect(classify('jina-embeddings-v3')).toBe('jina')
    expect(classify('stable-diffusion-3.5')).toBe('stability')
    expect(classify('sdxl')).toBe('stability')
    expect(classify('FLUX.1-dev')).toBe('flux')
    expect(classify('flux.1-schnell')).toBe('flux')
    expect(classify('ideogram-v2')).toBe('ideogram')
    expect(classify('recraft-v3')).toBe('recraft')
    expect(classify('kling-v2-master')).toBe('kling')
    expect(classify('vidu-q1')).toBe('vidu')
    expect(classify('pixverse-v4')).toBe('pixverse')
    expect(classify('elevenlabs-tts')).toBe('elevenlabs')
    expect(classify('fish-speech-1.5')).toBe('fishaudio')
    expect(classify('suno-v4')).toBe('suno')
  })

  it('中国作者(与 Rust `golden_chinese_model_vendors` 逐条同形;判据例三)', () => {
    expect(classify('glm-4.5')).toBe('chatglm')
    expect(classify('glm-5.2')).toBe('chatglm')
    // OPAL_D1 判据例三:尺寸保护(`-9b` 不被当作日期/变体剥除,glm 家族归 lobe 模型方键 chatglm)
    expect(classify('glm-4-9b')).toBe('chatglm')
    expect(classify('chatglm3-6b')).toBe('chatglm')
    expect(classify('zhipu/glm-4')).toBe('chatglm')
    expect(classify('cogvideox-2')).toBe('cogvideo')
    expect(classify('codegeex-4')).toBe('codegeex')
    expect(classify('qwen3-max')).toBe('qwen')
    expect(classify('Qwen/Qwen2.5-72B')).toBe('qwen')
    expect(classify('qwq-32b')).toBe('qwen')
    expect(classify('qvq-72b-preview')).toBe('qwen')
    expect(classify('wanx-v1')).toBe('qwen')
    expect(classify('wan2.1-t2v')).toBe('qwen')
    expect(classify('kimi-k2-instruct')).toBe('moonshot')
    expect(classify('moonshot-v1-8k')).toBe('moonshot')
    expect(classify('MiniMax-M2')).toBe('minimax')
    expect(classify('abab6.5s-chat')).toBe('minimax')
    expect(classify('hailuo-02')).toBe('minimax')
    expect(classify('Baichuan2-13B')).toBe('baichuan')
    expect(classify('step-2-16k')).toBe('stepfun')
    expect(classify('step3')).toBe('stepfun')
    expect(classify('ernie-4.5')).toBe('wenxin')
    expect(classify('wenxinworkshop')).toBe('wenxin')
    expect(classify('hunyuan-turbos')).toBe('hunyuan')
    expect(classify('hy3')).toBe('hunyuan')
    expect(classify('hy3-x')).toBe('hunyuan')
    expect(classify('hy4-preview')).toBe('hunyuan')
    expect(classify('hy-turbo')).toBe('hunyuan')
    expect(classify('hyperbolic-nano')).toBe('other')
    expect(classify('sparkdesk-v3.5')).toBe('spark')
    expect(classify('yi-34b')).toBe('yi')
    expect(classify('yi-lightning')).toBe('yi')
    expect(classify('01-ai/Yi-1.5-34B')).toBe('yi')
    expect(classify('sensechat-5')).toBe('sensenova')
    expect(classify('doubao-pro-32k')).toBe('doubao')
    expect(classify('seed-1-pro')).toBe('doubao')
    expect(classify('seedance-1-0-pro')).toBe('doubao')
    expect(classify('seedream-3.0')).toBe('doubao')
    expect(classify('skylark2-pro-32k')).toBe('doubao')
    expect(classify('internlm2-20b')).toBe('internlm')
    expect(classify('rwkv-6')).toBe('rwkv')
    expect(classify('MiMo-7B-RL')).toBe('xiaomimimo')
    expect(classify('longcat-flash')).toBe('longcat')
    expect(classify('skywork-13b')).toBe('skywork')
    expect(classify('kwaipilot-a')).toBe('kwaipilot')
    expect(classify('agnes-2.0-flash')).toBe('agnesai')
    expect(classify('agnesai/agnes-2.5')).toBe('agnesai')
  })
})

describe('哨兵与误中防御(与 Rust `sentinels_and_misfire_guards` 逐条同形)', () => {
  it('空串不猜、未收录归其它', () => {
    expect(classify('')).toBe('unknown')
    expect(classify('   ')).toBe('unknown')
    expect(classify('my-private-llm')).toBe('other')
  })

  it('起点锚定:子串含品牌词但不以其开头 ⇒ 不误中', () => {
    expect(classify('delphi-7')).toBe('other')
    expect(classify('two-step-rl')).toBe('other')
    // "o1" 起点锚定不匹配中缀
    expect(classify('gpt-4o-2024')).toBe('openai')
    // llama 误中面:llava 不在目录(社区作品,不冒认 Meta)
    expect(classify('llava-1.6')).toBe('other')
    // 大小写归一 + spark 起点锚定
    expect(classify('ERNIE-4.5-turbo')).toBe('wenxin')
    expect(classify('SparkDesk-lite')).toBe('spark')
  })

  it('bedrock 虚线 ARN 点段锚定(全局区域段)', () => {
    expect(classify('global.meta.llama3-70b')).toBe('meta')
    expect(classify('us.anthropic.claude-sonnet-4-5-v1:0')).toBe('claude')
  })
})
