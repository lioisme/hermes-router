<script setup lang="ts">
/**
 * 计价模式徽标(AMERICIUM_V1 D4;第九十二次业主令④)。
 *
 * **DUBNIUM_V1 D3(第一百零二次业主令⑬)改判**:计价模式是计价模式,类型是类型,
 * 二者不混淆 —— 旧形态 free 档用 `model_tier` 覆盖显示「免费」属错误认知载体
 * (后端 `pricing_mode` 闭集 = per_token/per_request,「免费」是 tier 维取值)。
 * 本徽标**恒按 `pricing_mode` 取值**渲染按量/按次;「免费」的唯一呈现位 =
 * 模型目录「类型」列(`modelTierLabel`)。`tier` prop 随改判退役。
 * 完整模式名与提示入 `AppTooltip`(与 `PriceCell` 的浮层同一套词条)。
 */
import { computed } from 'vue'
import { t, type MessageKey } from '@/locales'
import { Badge } from '@/components/ui/badge'

const props = defineProps<{
  mode?: 'per_token' | 'per_request'
}>()

const isPerRequest = computed(() => props.mode === 'per_request')
const shortLabel = computed<MessageKey>(() =>
  isPerRequest.value ? 'virtualModels.pricingModeShortPerRequest' : 'virtualModels.pricingModeShortPerToken',
)
</script>

<template>
  <Badge
    variant="outline"
    class="text-2xs font-normal text-muted-foreground"
    data-testid="pricing-mode-badge"
  >
    {{ t(shortLabel) }}
  </Badge>
</template>
