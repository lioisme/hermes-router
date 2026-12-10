<script setup lang="ts">
/**
 * 模型家族图标(GERMANIUM_V1 D11 → XENON_V1 D9/D10/V257 → NICKEL_V1 D5 双侧解析;
 * **15D D08 改判:单一匹配器 + 单一呈现路径**)。
 * 薄封装 = 与 `DriverIcon` / `OAuthProviderIcon` 同族,解析与渲染全交 `BrandIcon`
 * (内联 SVG sprite 范式,YTTRIUM_V1 D4.3/V238)。fallback="project" 消费域(与驱动维同档;ACTINIUM_V1 D8)
 * (业主令④:只有模型作者图标未命中可落网站图标)。
 *
 * 解析序(15D D08 收口 —— 业主令⑧「仅实现一个模型匹配器」):
 *  ① **模型方**:`modelVendorKey`(服务端 `model_vendor` 归因键,`shared::modelvendor`
 *     闭集单源)经 `resolveBrandAssetKey(…, 'model')` 归侧(Provider 类键若配对表有模型方
 *     素材则改指,如 `anthropic` → `claude`);缺声明则 `name` 经 `lib/modelIcons.ts`
 *     有序匹配器派生家族键;
 *  ② 两级皆不可达 ⇒ **本项目图标**兜底(MOLYBDENUM_V1 D22 + ACTINIUM_V1 D8),
     禁首字母方块伪装品牌图标、禁第三方网站图标。
 *
 * **服务方回退整链退役**(15D D08):旧形态模型方不可达时回落 `providerKey`
 * (渠道厂商图标)—— 同一「模型身份」事实出现第二呈现来源,弱的那处决定 UI
 * (旧病灶 R-07 同族),且与市场观测的 `model_vendor` 归因分叉 ⇒ 图标与份额
 * 可能各说各话。现:模型身份**只**经模型方单源(服务端归因键 ∪ 同一 classify);
 * 服务方素材走 `DriverIcon`(提供商身份域),两域不再互串。
 */
import { computed } from 'vue'
import BrandIcon from './BrandIcon.vue'
import { modelIconAssetKey } from '@/lib/domain/modelIcons'
import { resolveBrandAssetKey } from '@/lib/brandSides'

/** 归因哨兵键 = 无身份(V247/V224 同律):「其它/未知」不是品牌,不得当图标键 */
const SENTINEL_VENDOR_KEYS = new Set(['other', 'unknown', ''])

const props = withDefaults(defineProps<{
  /** 模型名(wire 标识:`vendor_model_id` / 平台模型 `name` / 目录 `id`) */
  name?: string | null
  /** 服务端归因键(`model_vendor`;有值即权威 —— 声明优先,V257) */
  modelVendorKey?: string | null
  /** 无障碍标注;相邻已有模型文本时可留空 = 装饰性 */
  label?: string
  size?: string
}>(), {
  name: null,
  modelVendorKey: null,
  label: '',
  size: 'size-5',
})

const assetKey = computed(() => {
  // 单源:模型方(声明归因键 ∪ 名字派生;服务方回退已退役 = 15D D08)
  const declared = props.modelVendorKey?.trim() ?? ''
  const modelSide = declared && !SENTINEL_VENDOR_KEYS.has(declared)
    ? declared
    : modelIconAssetKey(props.name)
  return resolveBrandAssetKey(modelSide, 'model')
})
</script>

<template>
  <BrandIcon
    :icon-key="assetKey"
    :label="props.label"
    :size="props.size"
    :warn-on-miss="false"
    fallback="project"
  />
</template>
