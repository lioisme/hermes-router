import { describe, expect, it, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { mount } from '@vue/test-utils'
import { modelIconAssetKey } from '@/lib/domain/modelIcons'
import { classify, MODEL_VENDOR_KEYS } from '@/lib/domain/modelvendor'
import { poolHit } from '@/lib/brandIcons'
import ModelIcon from '@/components/app/ModelIcon.vue'

/**
 * 模型图标派生层判据(OPAL_V1 D1 重写:**单一引擎取代四级阶梯**)。
 *
 * 五件事:
 *  ① **AC-01 三面同归(黄金语料全条目)**:图标键 = 引擎 `classify` 的 wire 键直投影,
 *     与统计分组/榜色的归因**逐条零分歧** —— 语料里归 `other` 的条目图标必须 `undefined`
 *     (站点兜底),归真实厂商的条目图标必须解析出**同名**池文件;
 *  ② **wire ⇄ 池双向对账**:79 枚真实 wire 键全部在池内(恒等投影零表的先决条件),
 *     哨兵 2 枚不进池;
 *  ③ **黄金个案**(wire 键语义,v2):业主点名个案与命名空间位取材现走引擎;
 *     归一化链前处理(日期剥/先专后泛/尺寸保护/Dot 锚)经全链验证;
 *  ④ **锚定反例**:家族词出现在**中缀**位置不得误中(v2 起点锚定,旧「反向前缀禁令」
 *     的语义由锚定结构接棒);
 *  ⑤ ModelIcon 真挂载(V238/V257 范式不变:命中出 sprite、未命中站点兜底零 warn、
 *     声明键优先、哨兵键回落派生)。
 *
 * 引擎本体(归一化链 / 模式表 / 语料 parity)由 `modelvendor.spec.ts` 与
 * `scripts/validation/modelvendor_parity.mjs` 锁死;本 spec 只锁**投影层一致性**。
 */

const CORPUS_PATH = join(
  dirname(fileURLToPath(import.meta.url)),
  '..', '..', '..', '..', '..',
  'scripts', 'validation', 'modelvendor_corpus.json',
)

const corpus = JSON.parse(readFileSync(CORPUS_PATH, 'utf-8')) as {
  entries: Array<{ id: string, v: string }>
}

// WO-123 令⑪:池 = lobe(AI 生态)∪ dashboard-icons(品牌通道)—— 资产真值面
// 随令⑪ 迁移扩入品牌目录(键解析仍以 POOL_KEYS 单源 = poolHit;此处只验文件在盘)。
const poolKeys = new Set(
  [
    ...Object.keys(import.meta.glob('../../../assets/lobe/*.svg', { eager: true, query: '?url', import: 'default' }) as Record<string, string>),
    ...Object.keys(import.meta.glob('../../../assets/dashboard-icons/*.svg', { eager: true, query: '?url', import: 'default' }) as Record<string, string>),
  ]
    .map(k => k.split('/').pop()!.replace(/(-color)?\.svg$/, '')),
)

/** 全链判据:模型名 → 引擎键 → 池内文件 URL(未命中 = undefined = 站点图标兜底) */
const resolves = (name: string): { key: string, variant: string } | undefined => poolHit(modelIconAssetKey(name))

const SENTINELS = new Set(['other', 'unknown'])

describe('modelIcons 单一引擎(OPAL_V1 D1,AC-01)', () => {
  it('黄金语料全条目「归因 ⇄ 图标」零分歧(≥400;icon = classify + 哨兵过滤 + 池同名)', () => {
    expect(corpus.entries.length, '语料须 ≥400 条(任务书 D1 下限)').toBeGreaterThanOrEqual(400)
    const iconMismatches = corpus.entries.filter((e) => {
      const engine = classify(e.id)
      const icon = modelIconAssetKey(e.id)
      const expectFallback = SENTINELS.has(engine)
      return expectFallback ? icon !== undefined : icon !== engine
    })
    expect(iconMismatches, `图标与引擎归因分歧: ${iconMismatches.slice(0, 5).map(m => `${m.id}→${classify(m.id)}`).join(', ')}`).toEqual([])
  })

  it('语料归真实厂商的条目逐个经池解析出同名文件;归哨兵的条目落站点兜底', () => {
    const misses = corpus.entries.filter((e) => {
      const solved = resolves(e.id)
      if (SENTINELS.has(e.v)) return solved !== undefined
      return solved?.key !== e.v
    })
    expect(misses, `池解析失败: ${misses.slice(0, 5).map(m => m.id).join(', ')}`).toEqual([])
  })

  it('wire ⇄ 池双向对账:90 枚真实 wire 键全部在池内,哨兵不进池(恒等投影先决)', () => {
    expect(MODEL_VENDOR_KEYS.length).toBe(92)
    const real = MODEL_VENDOR_KEYS.filter(k => !SENTINELS.has(k))
    expect(real.length).toBe(90)
    const missing = real.filter(k => !poolKeys.has(k))
    expect(missing, 'wire 键在池内无同名文件 → 须补投影表,禁静默缺图').toEqual([])
    for (const s of SENTINELS) {
      expect(poolKeys.has(s), '哨兵键不得出现在池内(禁当图标键)').toBe(false)
    }
  })

  it('黄金个案(v2 wire 键语义;PLUMBUM_V1 D1 值域 = lobe 模型方键,旧机构键 anthropic/zhipu/… 已退役)', () => {
    const cases: Array<[string, string]> = [
      // OpenAI / Qwen / DeepSeek / Anthropic / Moonshot / Mistral
      ['gpt-4o-mini', 'openai'], ['o3-mini', 'openai'], ['chatgpt-4o-latest', 'openai'],
      ['Qwen/Qwen3-8B', 'qwen'], ['qwen2.5-72b-instruct', 'qwen'], ['qwq-32b', 'qwen'],
      ['deepseek-ai/deepseek-r1', 'deepseek'], ['deepseek-chat', 'deepseek'],
      ['claude-3-5-sonnet-20240620', 'claude'], ['anthropic/claude-3.5-sonnet', 'claude'],
      ['kimi-k2-turbo', 'moonshot'], ['moonshot-v1-8k', 'moonshot'],
      ['mistral-large-latest', 'mistral'], ['Mixtral-8x7B-Instruct', 'mistral'],
      // 国产 / Google / xAI / Cohere / 其余
      ['glm-4.5-flash', 'chatglm'], ['chatglm3-6b', 'chatglm'],
      ['llama-3.1-70b', 'meta'], ['meta-llama/Llama-3-70b', 'meta'],
      ['command-r-plus', 'commanda'], ['ernie-4.5-347b', 'wenxin'], ['abab6.5s-chat', 'minimax'],
      ['sonar-pro', 'perplexity'], ['grok-4', 'grok'], ['gemini-2.5-pro', 'gemini'],
      ['nano-banana', 'nanobanana'], ['kling-v1', 'kling'], ['vidu-1.5', 'vidu'],
      // 业主点名个案(agnes / hy)现走引擎(wire 键 = agnesai / hunyuan)
      ['agnes-2.0-flash', 'agnesai'], ['agnes-2.5-flash', 'agnesai'],
      ['hy3', 'hunyuan'], ['hy3-x', 'hunyuan'], ['hy4-preview', 'hunyuan'], ['hy-turbo', 'hunyuan'], ['hunyuan-turbos', 'hunyuan'],
      // 双位置取材:作者写在命名空间位也能命中
      ['xiaomi/mimo-7b', 'xiaomimimo'], ['databricks/dbrx-instruct', 'dbrx'],
      ['01-ai/Yi-34B', 'yi'], ['openai/gpt-oss-120b', 'openai'],
    ]
    for (const [name, key] of cases) {
      expect(modelIconAssetKey(name), name).toBe(key)
      expect(resolves(name)?.key, `${name} 必须能出 ${key} 图标`).toBe(key)
    }
  })

  it('归一化链前处理经全链生效(判据例一/二/三 + Dot 锚变体)', () => {
    const cases: Array<[string, string]> = [
      ['gpt-4o-2024-08-06', 'openai'],        // 判据例一:合法日期剥除后仍正判
      ['deepseek-r1-distill-qwen-32b', 'deepseek'], // 判据例二:先专后泛不破
      ['glm-4-9b', 'chatglm'],                // 判据例三:尺寸保护(-9b 不剥)
      ['us.amazon.nova-lite-v1:0', 'nova'],   // Dot 锚:bedrock 虚线 ARN
      ['global.meta.llama3-70b', 'meta'],
      ['anthropic.claude-sonnet-4-5-v1:0', 'claude'],
      ['ERNIE-4.5-turbo', 'wenxin'],          // 大小写归一
    ]
    for (const [name, key] of cases) {
      expect(modelIconAssetKey(name), name).toBe(key)
    }
  })

  it('锚定反例:家族词出现在中缀位置 ⇒ 不误中(v2 起点锚定;空串不猜)', () => {
    for (const name of ['my-yi-project', 'about-deepseek', 'proxy-for-gpt', 'notgpt-4', 'delphi-7', 'two-step-rl', 'llava-1.6', 'my-private-llm', 'claudius-maximus']) {
      expect(modelIconAssetKey(name), name).toBeUndefined()
    }
    expect(modelIconAssetKey('')).toBeUndefined()
    expect(modelIconAssetKey(null)).toBeUndefined()
    expect(modelIconAssetKey('   ')).toBeUndefined()
  })

  it('在册缺口(引擎无锚 ⇒ 站点兜底而非猜品牌,禁手写别名绕过)', () => {
    // 旧四级阶梯曾以「唯一前缀」命中:notebook → notebooklm、sonnet → claude、
    // nanobanana → nanobanana(旧池键直出);镜像侧 `nanobanana` 是独立真实厂商键
    // (非缺口),而 sonnet/opus/haiku 裸档名与 embed-* 无锚(语料无证据),
    // honest 兜底 —— 补锚必须先补语料与 Rust 表。
    for (const name of ['notebooklm-pro', 'bard', 'sonnet-4', 'opus-4', 'haiku-3.5', 'embed-english-v3', 'ring-1t']) {
      expect(modelIconAssetKey(name), name).toBeUndefined()
    }
  })

  it('ModelIcon 真挂载(V238 范式):命中出 <use data-brand-icon>,未命中落站点图标兜底', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const hit = mount(ModelIcon, { props: { name: 'qwen2.5-7b-instruct', label: 'qwen2.5-7b-instruct' } })
    const svg = hit.find('svg[data-brand-icon]')
    expect(svg.exists(), '已知家族必须渲染品牌图(内联 sprite)').toBe(true)
    // V238:键 = sprite symbol 锚(变体选用在产线,组件无 URL)
    expect(svg.find('use').attributes('href')).toBe('#qwen')
    hit.unmount()

    // V238 兜底政策:模型厂商维 = 唯一 fallback="site" 域 —— 未命中落本站
    // 站点图标,芯片内图形节点恒恰一枚(互斥渲染),模型域缺键属常态 ⇒ 零 warn
    const miss = mount(ModelIcon, { props: { name: 'definitely-not-a-real-model-xyz-000', label: 'x' } })
    expect(miss.find('svg[data-brand-icon]').exists(), '未命中不得渲染任何品牌资产').toBe(false)
    const fb = miss.find('img[data-brand-fallback]')
    expect(fb.exists(), '未命中落站点图标兜底').toBe(true)
    expect(fb.attributes('src')).toBe('/icon.svg')
    expect(warn, '模型域派生键缺文件属常态,不得刷 DEV 告警').not.toHaveBeenCalled()
    warn.mockRestore()
    miss.unmount()
  })

  // XENON_V1 D10/V257 立此臂 → **NICKEL_V1 D5(令⑤「模型方 ＞ 服务方」)重锚**:
  // 声明键仍是权威**归因**(谁训练了模型),但**呈现键**要经 `resolveBrandAssetKey(…, 'model')`
  // 归侧 —— `zhipu` 是服务方(Provider)类素材,该品牌的模型方素材是 `chatglm`
  // (配对表 `lib/brandSides.ts`;两侧分类由 `brandSides.spec.ts` 逐条对账)。
  it('声明优先(V257)+ 模型方归侧(D5):归因键权威,呈现键归模型方;哨兵键回落派生', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    // 声明键与名字矛盾时以声明为准(声明 = 实现);呈现键按模型方归侧(zhipu → chatglm)
    const declared = mount(ModelIcon, {
      props: { name: 'some-unlisted-model', modelVendorKey: 'zhipu', label: 'x' },
    })
    expect(declared.find('use').attributes('href'), '服务方类归因键 ⇒ 呈现键改指模型方素材').toBe('#chatglm')
    declared.unmount()
    // 无配对的服务方键 = 合法降级(池内只有服务方素材,退回它比不渲染更接近用户预期)
    const degraded = mount(ModelIcon, { props: { name: 'some-unlisted-model', modelVendorKey: 'openai', label: 'x' } })
    expect(degraded.find('use').attributes('href')).toBe('#openai')
    degraded.unmount()
    // 哨兵键 = 无身份 ⇒ 回落派生(不得把 other/unknown 当图标键)
    const sentinel = mount(ModelIcon, { props: { name: 'gpt-4o', modelVendorKey: 'other', label: 'x' } })
    expect(sentinel.find('use').attributes('href'), '哨兵键不得直取').toBe('#openai')
    sentinel.unmount()
    // 无声明面(目录/平台模型名)⇒ 纯派生路径不变(agnes → wire 键 agnesai)
    const derived = mount(ModelIcon, { props: { name: 'agnes-2.0-flash', label: 'x' } })
    expect(derived.find('use').attributes('href')).toBe('#agnesai')
    derived.unmount()
    warn.mockRestore()
  })
})