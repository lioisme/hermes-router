/**
 * 品牌素材**双侧优先级**单源(NICKEL_V1 D5 / 不变量 V338;业主第四十八次后令⑤)。
 *
 * 事实底座:lobe 全量池自带 `category`(Provider 服务方 / Model 模型方 / Application 应用)
 * —— `webui/src/lib/brandAssets.gen.ts:30-31`;但此前**唯一**消费方是图鉴筛选
 * (`lib/ecosystemCatalog.ts:20`),图标解析 (`lib/brandIcons.ts::poolHit`) 只看「池内有无此键」
 * ⇒ 同一模型的图标取决于键恰好命中哪一类,业主两条相反优先级无处表达。
 *
 * 业主口径(逐字):
 *  * **模型图标**:模型方 ＞ 服务方(模型行展示「谁训练/发布了它」;够不着才退回服务方);
 *  * **提供商图标**:服务方 ＞ 模型方(渠道行展示「谁在提供服务」;够不着才退回模型方)。
 *
 * 实现约束:池是**平铺命名空间**,没有 provider⇄model 的交叉引用字段 ⇒ 同品牌两侧键的
 * 对应关系只能**声明**(ADR-NK-5)。本表即该声明,并由测试逐条对账:
 *  ① 两侧键都必须真在池内;② 模型方键的 `category` 必须是 `Model`、服务方键必须是 `Provider`。
 * 表外键一律「合法降级」= 原键(池内只有一侧素材时,退回它比不渲染更接近用户预期)。
 */
import { BRAND_ASSETS } from './brandAssets.gen'
import { POOL_KEYS } from './poolKeys.gen'

/** 呈现侧(与 lobe 分类同词:服务方 Provider / 模型方 Model) */
export type BrandSide = 'model' | 'provider'

/**
 * 同品牌两侧键的声明配对表(键名逐字取自池;序 = 便于审阅,无语义)。
 * 收录判据(测试逐条对账):**两侧键都在池内** ∧ 模型方 `category === 'Model'`
 * ∧ 服务方 `category === 'Provider'` ∧ 该品牌在业主口径下会改变呈现结果。
 * 反例(曾拟收录、实测剔除):`kimi` 在池内是 `Application` 类(非模型方素材)⇒ 不成对;
 * `openai` 无「无 `codex`/`gpt` 模型方通用素材」⇒ 不配对,模型行落 `openai` = 合法降级。
 */
export const SIDE_PAIRS: ReadonlyArray<{ model: string, provider: string }> = [
  { model: 'claude', provider: 'anthropic' },
  { model: 'gemini', provider: 'google' },
  { model: 'gemma', provider: 'google' },
  { model: 'palm', provider: 'google' },
  { model: 'chatglm', provider: 'zhipu' },
  { model: 'glmv', provider: 'zhipu' },
  { model: 'cogview', provider: 'zhipu' },
  { model: 'cogvideo', provider: 'zhipu' },
  { model: 'wenxin', provider: 'baidu' },
  { model: 'hunyuan', provider: 'tencent' },
  { model: 'doubao', provider: 'bytedance' },
  { model: 'qwen', provider: 'alibaba' },
  { model: 'commanda', provider: 'cohere' },
  { model: 'grok', provider: 'xai' },
  { model: 'yi', provider: 'zeroone' },
  { model: 'spark', provider: 'iflytekcloud' },
]

/** 键 → 分类(池外/未收录 = null;`Application` 见 [`resolveBrandAssetKey`] 归服务方侧) */
export function categoryOf(key: string | null | undefined): string | null {
  const k = key?.trim() ?? ''
  if (!k) return null
  return BRAND_ASSETS[k]?.category ?? null
}

/** 键是否在池内(渲染前提;池外 = 不渲染,V238 不变) */
export function inPool(key: string | null | undefined): boolean {
  const k = key?.trim() ?? ''
  return Boolean(k && POOL_KEYS[k])
}

/**
 * 按侧解析素材键(唯一入口;解析序见件头)。
 * 返回 `undefined` = 池内无此键(调用方按域内兜底纪律处理:模型域落站点图标,其余不渲染)。
 *
 * COBALT_V1 D5(第四十九次业主后令⑤):`Application` 类键**显式归服务方侧**
 * (应用即服务方呈现素材)—— 驱动图标(`Application` 类键)走显式分支,不再靠
 * 「分类不匹配且无配对 ⇒ 原键」的隐式降级(审计 V-030 的「侥幸渲染」路径)。
 * 模型方侧不认 `Application`(它不是模型族素材)。
 */
export function resolveBrandAssetKey(key: string | null | undefined, side: BrandSide): string | undefined {
  const k = key?.trim() ?? ''
  if (!k || !inPool(k)) return undefined
  const cat = categoryOf(k)
  // ① 分类直接匹配目标侧
  if ((side === 'model' && cat === 'Model') || (side === 'provider' && cat === 'Provider')) return k
  // ② Application 类 = 显式归服务方侧(COBALT D5;模型方不认)
  if (side === 'provider' && cat === 'Application') return k
  // ③ 分类不匹配 ⇒ 查配对表;查到就改指,查不到 = 该品牌池内只有这一侧 ⇒ 合法降级回原键
  const pair = SIDE_PAIRS.find(p => (side === 'model' ? p.provider === k : p.model === k))
  return pair ? (side === 'model' ? pair.model : pair.provider) : k
}
