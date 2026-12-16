<script setup lang="ts">
/**
 * 单日期选择器(SPECTRUM_V1 D6 要求⑥:shadcn 原语组合):Popover + Calendar,
 * 取代「Input 的原生日期档」双轨(与 AURORA D6 DateRangePicker 同族)。
 * 值轨道 = 'YYYY-MM-DD' 字符串(null = 未选),与既有表单/筛选参数同形;
 * 选中即收起,右侧清除键(兄弟独立 Button,非法嵌套禁绝)。
 */
import type { DateValue } from '@/components/ui/calendar'
import { getLocalTimeZone, today } from '@internationalized/date'
import { parseStringToDateValue } from 'reka-ui/date'
import { computed, ref } from 'vue'
import { Calendar as CalendarGlyph, X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import { formatDateOnly } from '@/lib/format'
import { Button } from '@/components/ui/button'
import { Calendar } from '@/components/ui/calendar'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { cn } from '@/lib/utils'

const props = defineProps<{
  /** 未选时展示文案(调用方解析 i18n 后传入) */
  placeholder?: string
  disabled?: boolean
  /** 表单校验失败态视觉 */
  invalid?: boolean
  /** 触发器 id(供 FieldLabel for 关联) */
  id?: string
}>()

/** CLARITY D9(Vue3 规范):`modelValue` + 手写 `update:modelValue` → 官方 `defineModel` 宏 */
const model = defineModel<string | null>({ default: null })

const open = ref(false)

/** 字符串轨道 → reka DateValue(坏串防御:解析失败按未选) */
const selected = computed<DateValue | undefined>(() => {
  if (!model.value) return undefined
  try {
    return parseStringToDateValue(model.value, today(getLocalTimeZone()))
  }
  catch {
    return undefined
  }
})

function onSelect(d: DateValue | undefined) {
  model.value = d ? d.toString() : null
  // 单日选择即完成 → 收起
  if (d) open.value = false
}

function clear() {
  model.value = null
}

const label = computed(() =>
  // DP-01:显示轨走 `formatDateOnly`(日历日原样,零时区换算)⇒ 与表内日期列同字形;
  // 值轨仍是 'YYYY-MM-DD' 字符串(合 V2 与 R-2)。刻意不走 `formatDate`(时间戳轨,
  // 负偏移时区会把 '2026-09-25' 显示成 '2026-09-24')。
  (model.value ? formatDateOnly(model.value) : '') || props.placeholder || t('common.datePlaceholder'),
)
const hasValue = computed(() => Boolean(model.value))
</script>

<template>
  <Popover v-model:open="open">
    <!-- **PLUMBUM_V1 D6(第七十一次业主令④⑥ / 审计 PB-27/PB-31)**:与
         `DateRangePicker` 同形 —— ① 宽度档与 `w-full` **同层**(窄档整行、宽档
         固有宽,消除 ≥640px 无上界导致的整行拉长);② 清除 ✕ 回到触发器容器内、
         作为触发器的**兄弟**(令⑥「在日期选择器的按钮中」;DOM 合法:禁 button
         内嵌交互内容),触发器补 `pr-8` 让位。 -->
    <div class="relative w-full sm:w-auto">
      <PopoverTrigger as-child>
      <!-- eslint-disable-next-line vuejs-accessibility/role-has-required-aria-props -- aria-controls 由 reka PopoverContent 在运行期接线;aria-expanded 已绑定 -->
      <Button
        :id="id"
        type="button"
        variant="outline"
        role="combobox"
        :aria-expanded="open"
        :aria-invalid="invalid || undefined"
        :disabled="disabled"
        :class="cn(
          'w-full justify-start gap-2 pr-8 font-normal',
          hasValue ? '' : 'text-muted-foreground',
          invalid && 'border-destructive focus-visible:ring-destructive',
        )"
        :aria-label="label"
        :title="label"
      >
        <MorphIcon :icon="CalendarGlyph" reducedMotion="user" class="size-4 shrink-0 text-muted-foreground" />
        <span class="truncate">{{ label }}</span>
      </Button>
    </PopoverTrigger>
      <Button
        v-if="hasValue"
        type="button"
        variant="ghost"
        size="icon-xs"
        class="absolute inset-y-0 right-1 my-auto text-muted-foreground"
        data-testid="date-picker-clear"
        :aria-label="t('common.clear')"
        :disabled="disabled"
        @click.stop="clear"
      >
        <MorphIcon :icon="X" reducedMotion="user" class="size-3.5" />
      </Button>
    </div>
    <PopoverContent
      align="start"
      class="w-auto p-0"
    >
      <Calendar
        :model-value="selected"
        initial-focus
        :number-of-months="1"
        @update:model-value="onSelect"
      />
      <!-- 完成键留在弹层页脚(弹层的收束动作,不属于触发器控件);清除键已按
           令⑥ 回到触发器容器内(PB-31)。 -->
      <div class="flex items-center justify-end gap-2 border-t px-3 py-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          data-testid="date-picker-done"
          @click="open = false"
        >
          {{ t('common.done') }}
        </Button>
      </div>
    </PopoverContent>
  </Popover>
</template>
