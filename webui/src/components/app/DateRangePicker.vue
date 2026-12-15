<script setup lang="ts">
/**
 * 日期区间选择器(AURORA_V1):一整个区间日历(Popover + RangeCalendar),
 * 取代「拆成两个 date input」的历史形态 —— 桌面/移动端同一交互,双端一等。
 * 值轨道 = 'YYYY-MM-DD' 字符串(空串/null = 未选,与既有筛选参数同形)。
 */
import type { DateRange, DateValue } from '@/components/ui/calendar'
import { getLocalTimeZone, today } from '@internationalized/date'
import { parseStringToDateValue } from 'reka-ui/date'
import { computed, ref } from 'vue'
import { t } from '@/locales'
import { formatDateOnly } from '@/lib/format'
import { Calendar, X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { RangeCalendar } from '@/components/ui/calendar'
import { cn } from '@/lib/utils'

const props = defineProps<{
  /** 起始日 'YYYY-MM-DD'(空 = 未选) */
  from?: string | null
  /** 结束日 'YYYY-MM-DD'(空 = 未选) */
  to?: string | null
  /** 未选时展示文案(i18n key 由调用方解析后传入) */
  placeholder?: string
  disabled?: boolean
}>()

const emit = defineEmits<{
  'update:from': [value: string | null]
  'update:to': [value: string | null]
}>()

const open = ref(false)

/** 字符串轨道 → reka DateRange(坏串防御:解析失败按未选) */
const range = computed<DateRange>(() => {
  const anchor = today(getLocalTimeZone())
  const parse = (s: string | null | undefined): DateValue | undefined => {
    if (!s) return undefined
    try {
      return parseStringToDateValue(s, anchor)
    }
    catch {
      return undefined
    }
  }
  return { start: parse(props.from), end: parse(props.to) }
})

function onRangeChange(next: DateRange | undefined) {
  const start = next?.start ? next.start.toString() : null
  const end = next?.end ? next.end.toString() : null
  emit('update:from', start)
  emit('update:to', end)
  // 区间完整(起止都有且起 ≤ 止)即收起 —— 单次选择动作即完成
  if (start && end) open.value = false
}

function clear() {
  emit('update:from', null)
  emit('update:to', null)
}

const label = computed(() => {
  // DP-01:显示轨走 `lib/format::formatDateOnly`(日历日原样,零时区换算)
  // ⇒ 与表内日期列同字形。刻意**不**走 `formatDate`:那枚吃 RFC3339 时间戳,
  // 把 '2026-09-25' 当 UTC 零点再做本地化 ⇒ 负偏移时区整屏少一天。
  if (props.from && props.to) return `${formatDateOnly(props.from)} ~ ${formatDateOnly(props.to)}`
  if (props.from || props.to) return `${formatDateOnly(props.from ?? props.to)} ~ …`
  return props.placeholder ?? t('common.dateRangePlaceholder')
})

const hasValue = computed(() => Boolean(props.from || props.to))
</script>

<template>
  <Popover v-model:open="open">
    <!-- **PLUMBUM_V1 D6(第七十一次业主令④⑥ / 审计 PB-27/PB-31)**:
         ① 宽度档与 `w-full` **同层** —— 包裹层承担「窄档整行、宽档固有宽」
            (旧形态把 `w-full` 留在触发器上、`max-sm:max-w-64` 也只封 <640px ⇒
            ≥640px 无上界,遇 `flex flex-wrap` 父容器即独占整行 = 业主所见
            「被无限拉长」;而 `07a5f56` 删掉的正是这个包裹层 ⇒ 本次为回归修复);
         ② 清除 ✕ 回到**触发器容器内**(令⑥「在日期选择器的按钮中」,而不是在
            弹层里)。**DOM 合法性**:✕ 是触发器的**兄弟**节点(绝对定位覆盖在
            控件右端),不是 button 元素的子元素 —— HTML 内容模型禁交互内容嵌套
            (SPECTRUM D6 已因非法嵌套拆除过旧形态);视觉上「在按钮中」、结构上
            合法,a11y 上 ✕ 是独立可聚焦控件(带 aria-label)。
         ③ 触发器补 `pr-8` 给 ✕ 让位(该 class 在被删行里存在过)。 -->
    <div class="relative w-full sm:w-auto">
      <PopoverTrigger as-child>
        <Button
          type="button"
          variant="outline"
          size="sm"
          :disabled="disabled"
          class="w-full justify-start gap-2 pr-8 font-normal"
          :aria-label="label"
          :title="label"
        >
          <MorphIcon :icon="Calendar" reducedMotion="user" class="size-4 text-muted-foreground" />
          <span :class="cn('truncate', !hasValue && 'text-muted-foreground')">{{ label }}</span>
        </Button>
      </PopoverTrigger>
      <Button
        v-if="hasValue"
        type="button"
        variant="ghost"
        size="icon-xs"
        class="absolute inset-y-0 right-1 my-auto text-muted-foreground"
        data-testid="date-range-clear"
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
      <RangeCalendar
        :model-value="range"
        initial-focus
        :number-of-months="1"
        @update:model-value="onRangeChange"
      />
      <!-- 完成键留在弹层页脚(它是弹层的收束动作,不属于触发器控件)。 -->
      <div class="flex items-center justify-end gap-2 border-t px-3 py-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          data-testid="date-range-done"
          @click="open = false"
        >
          {{ t('common.done') }}
        </Button>
      </div>
    </PopoverContent>
  </Popover>
</template>
