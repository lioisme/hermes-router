<script setup lang="ts">
/**
 * CREST_V1 D1(业主要求①):趋势指标选择菜单 —— 替代平铺按钮。
 * 下拉单选(RadioGroup 语义,命中项带勾选指示),触发钮回显当前指标名。
 * 消费方:UsageTrendCard(门户/管理台共用)与提供商用量独立页(D8)。
 * 选项与文案由调用方传入(lib/trend.ts 单源的 TREND_VIEW_LABEL 派生),
 * 本组件零指标语义,纯呈现层。
 */
import { ChevronDown, ChevronUp } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref } from 'vue'
import { t, type MessageKey } from '@/locales'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

const props = defineProps<{
  options: Array<{ value: string, label: MessageKey }>
  ariaLabel?: string
}>()
/** CLARITY D9(Vue3 规范):官方 `defineModel` 宏取代 `modelValue` + 手写 emit */
const model = defineModel<string>({ required: true })

const currentLabel = computed<MessageKey>(
  () => props.options.find(o => o.value === model.value)?.label ?? props.options[0]!.label,
)

/** ERBIUM_V1 D6(令③扩面):弹层开合 chevron 单实例动态变形(ChevronDown ⇄ ChevronUp,
 *  morphicons 自动识别旋转 θ=180°;旧静态箭头 = 未用动态变形渲染能力的反例位)。 */
const open = ref(false)
</script>

<template>
  <DropdownMenu v-model:open="open">
    <DropdownMenuTrigger as-child>
      <!-- CALIFORNIUM_V1 D5(CF-15):官方 size 档(size-sm 自带内边距),层级靠
           muted 色,不靠透明度/私设内边距(DESIGN 尺寸档制) -->
      <Button
        variant="outline"
        size="sm"
        class="gap-1"
        data-testid="trend-metric-menu"
        :aria-label="ariaLabel"
      >
        {{ t(currentLabel) }}
        <MorphIcon
          :icon="open ? ChevronUp : ChevronDown"
          reducedMotion="user"
          class="size-4 text-muted-foreground"
        />
      </Button>
    </DropdownMenuTrigger>
    <DropdownMenuContent
      align="end"
      class="w-40"
    >
      <DropdownMenuRadioGroup v-model="model">
        <DropdownMenuRadioItem
          v-for="opt in props.options"
          :key="opt.value"
          :value="opt.value"
        >
          <!-- ZINC_V1 D7（第八十一次业主令⑦）：选项**零图标** —— 单选语义已由
               `DropdownMenuRadioItem` 的勾选指示承载，前置 `Activity` 是冗余通道
               （旧形态每个选项都带一枚同样的折线图，视觉噪声且不区分任何东西）。
               判据：`usage-trend-card.spec` 的「选项零图标」断言 + e2e `j25`。 -->
          {{ t(opt.label) }}
        </DropdownMenuRadioItem>
      </DropdownMenuRadioGroup>
    </DropdownMenuContent>
  </DropdownMenu>
</template>
