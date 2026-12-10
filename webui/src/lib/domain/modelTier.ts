/**
 * 平台模型类型标签单源(COBALT_V1 D14 / V355 建立;PROMETHIUM_V1 D8 业主第五十五次
 * 令⑫改判:UI 词「档位」→「类型」,必选且缺省「普通」;值域与后端 `model_tier`
 * normal/test/free 不变,`:test`/`:free` 后缀机制承继)。
 *
 * 三型 = 普通 / 测试 / 免费。键映射住这里(静态字面量)⇒ 词典零孤儿键门禁
 * (V82)可正向扫到,无需登记为「拼键域」;消费面(编辑页 / 管理列表 /
 * 用户目录)同吃一枚,禁各自拼 `virtualModels.tier_${...}`。
 */
import { t, type MessageKey } from '@/locales'
import type { ModelTier } from '@/api'

const TIER_KEYS: Record<ModelTier, MessageKey> = {
  normal: 'virtualModels.tierNormal',
  test: 'virtualModels.tierTest',
  free: 'virtualModels.tierFree',
}

/** 筛选器值域单源（UNHEXTRIUM W7）。 */
export const MODEL_TIERS: readonly ModelTier[] = ['normal', 'test', 'free']

/** 类型 → 本地化标签(闭集 ⇒ 恒命中)。 */
export function modelTierLabel(tier: ModelTier): string {
  return t(TIER_KEYS[tier])
}
