<script setup lang="ts">
/**
 * 时间档控件唯一实现(SILICON_V1 D10.4;业主要求⑪)。
 *
 * 同一枚 `ToggleGroup` + `RANGE_LABEL` 渲染此前在 `UsageTrendCard` / `RankingsPage` /
 * `BillingPage` 三处各写一遍(连 `px-2.5 py-1 text-xs` 都手抄三遍);本件是单一声明位,
 * 档位定义与词面吃 `lib/ranges.ts`(V274)。
 */
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { RANGE_LABEL, type RangeKey } from '@/lib/ranges'
import { t } from '@/locales'

const props = defineProps<{
  /** 当前档位 */
  modelValue: RangeKey
  /** 档位集合与展示序(声明序 = 展示序;禁重排) */
  ranges: readonly RangeKey[]
  /** testid 前缀:`${prefix}-${key}`(e2e 判据锚) */
  testIdPrefix: string
}>()

const emit = defineEmits<{ 'update:modelValue': [RangeKey] }>()
</script>

<template>
  <ToggleGroup
    type="single"
    size="sm"
    class="flex-wrap gap-1"
    :model-value="props.modelValue"
    @update:model-value="(v) => { if (v) emit('update:modelValue', v as RangeKey) }"
  >
    <ToggleGroupItem
      v-for="key in props.ranges"
      :key="key"
      :value="key"
      :data-testid="`${props.testIdPrefix}-${key}`"
      class="px-2.5 py-1 text-xs"
    >
      {{ t(RANGE_LABEL[key]) }}
    </ToggleGroupItem>
  </ToggleGroup>
</template>
