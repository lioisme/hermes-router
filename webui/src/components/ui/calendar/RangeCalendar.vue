<script lang="ts" setup>
/**
 * AURORA_V1:区间日历原语(reka-ui RangeCalendar 系封装,与单选 Calendar 同一
 * ui 层、同一视觉语言)—— 供 app 层 DateRangePicker 组合。
 */
import type { RangeCalendarRootEmits, RangeCalendarRootProps, DateValue } from 'reka-ui'
import type { HTMLAttributes, Ref } from 'vue'
import { getLocalTimeZone, today } from '@internationalized/date'
import { reactiveOmit, useVModel } from '@vueuse/core'
import { ChevronLeft, ChevronRight } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import {
  RangeCalendarCell,
  RangeCalendarCellTrigger,
  RangeCalendarGrid,
  RangeCalendarGridBody,
  RangeCalendarGridHead,
  RangeCalendarGridRow,
  RangeCalendarHeadCell,
  RangeCalendarHeader,
  RangeCalendarHeading,
  RangeCalendarNext,
  RangeCalendarPrev,
  RangeCalendarRoot,
  useForwardPropsEmits,
} from 'reka-ui'
import { buttonVariants } from '@/components/ui/button'
import { cn } from '@/lib/utils'

const props = withDefaults(defineProps<RangeCalendarRootProps & { class?: HTMLAttributes['class'] }>(), {
  modelValue: undefined,
})
const emits = defineEmits<RangeCalendarRootEmits>()

const delegatedProps = reactiveOmit(props, 'class', 'placeholder')

const placeholder = useVModel(props, 'placeholder', emits, {
  passive: true,
  defaultValue: props.defaultPlaceholder ?? today(getLocalTimeZone()),
}) as Ref<DateValue>

const forwarded = useForwardPropsEmits(delegatedProps, emits)

const cellTriggerClass = cn(
  buttonVariants({ variant: 'ghost' }),
  'size-9 p-0 font-normal aria-selected:opacity-100 cursor-default',
  '[&[data-today]:not([data-selected])]:bg-accent [&[data-today]:not([data-selected])]:text-accent-foreground',
  // 区间选中:首尾圆角、中段高亮
  'data-[selection-start]:rounded-l-md data-[selection-end]:rounded-r-md',
  'data-[selected]:bg-primary data-[selected]:text-primary-foreground data-[selected]:opacity-100',
  'data-[selected]:hover:bg-primary data-[selected]:hover:text-primary-foreground',
  'data-[disabled]:text-muted-foreground data-[disabled]:cursor-not-allowed data-[disabled]:opacity-[var(--disabled-opacity)]',
  'data-[outside-view]:text-muted-foreground data-[unavailable]:text-destructive data-[unavailable]:line-through',
)
</script>

<template>
  <RangeCalendarRoot
    v-slot="{ grid, weekDays }"
    v-bind="forwarded"
    v-model:placeholder="placeholder"
    data-slot="range-calendar"
    :class="cn('p-3 bg-background in-data-[slot=popover-content]:bg-transparent', props.class)"
  >
    <RangeCalendarHeader class="flex justify-center pt-1 relative items-center w-full px-8">
      <RangeCalendarPrev
        :class="cn(buttonVariants({ variant: 'ghost' }), 'absolute left-1 size-7 bg-transparent p-0 opacity-50 hover:opacity-100')"
      >
        <MorphIcon :icon="ChevronLeft" reducedMotion="user" class="size-4" />
      </RangeCalendarPrev>
      <RangeCalendarHeading class="text-sm font-medium" />
      <RangeCalendarNext
        :class="cn(buttonVariants({ variant: 'ghost' }), 'absolute right-1 size-7 bg-transparent p-0 opacity-50 hover:opacity-100')"
      >
        <MorphIcon :icon="ChevronRight" reducedMotion="user" class="size-4" />
      </RangeCalendarNext>
    </RangeCalendarHeader>

    <div class="flex flex-col gap-y-4 mt-4 sm:flex-row sm:gap-x-4 sm:gap-y-0">
      <RangeCalendarGrid
        v-for="month in grid"
        :key="month.value.toString()"
        class="w-full border-collapse space-x-1"
      >
        <RangeCalendarGridHead>
          <RangeCalendarGridRow>
            <RangeCalendarHeadCell
              v-for="day in weekDays"
              :key="day"
              class="w-9 text-[0.6875rem] text-muted-foreground"
            >
              {{ day }}
            </RangeCalendarHeadCell>
          </RangeCalendarGridRow>
        </RangeCalendarGridHead>
        <RangeCalendarGridBody>
          <RangeCalendarGridRow
            v-for="(weekDates, index) in month.rows"
            :key="`week-${index}`"
            class="mt-2 w-full"
          >
            <RangeCalendarCell
              v-for="weekDate in weekDates"
              :key="weekDate.toString()"
              :date="weekDate"
              class="relative p-0 text-center text-sm first:rounded-l-md last:rounded-r-md focus-within:relative focus-within:z-20 [&:has([data-selected])]:bg-accent"
            >
              <RangeCalendarCellTrigger
                :day="weekDate"
                :month="month.value"
                :class="cellTriggerClass"
              />
            </RangeCalendarCell>
          </RangeCalendarGridRow>
        </RangeCalendarGridBody>
      </RangeCalendarGrid>
    </div>
  </RangeCalendarRoot>
</template>
