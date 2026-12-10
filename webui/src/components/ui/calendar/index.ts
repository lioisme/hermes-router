export { default as Calendar } from './Calendar.vue'
export { default as RangeCalendar } from './RangeCalendar.vue'
export { default as CalendarCell } from './CalendarCell.vue'
export { default as CalendarCellTrigger } from './CalendarCellTrigger.vue'
export { default as CalendarGrid } from './CalendarGrid.vue'
export { default as CalendarGridBody } from './CalendarGridBody.vue'
export { default as CalendarGridHead } from './CalendarGridHead.vue'
export { default as CalendarGridRow } from './CalendarGridRow.vue'
export { default as CalendarHeadCell } from './CalendarHeadCell.vue'
export { default as CalendarHeader } from './CalendarHeader.vue'
export { default as CalendarHeading } from './CalendarHeading.vue'
export { default as CalendarNextButton } from './CalendarNextButton.vue'
export { default as CalendarPrevButton } from './CalendarPrevButton.vue'

export type LayoutTypes = 'month-and-year' | 'month-only' | 'year-only' | undefined

// UNTRINILIUM_V1 D2(R-56):基元库类型唯一出口(同 R-54 select 律)——
// 业务面禁直引 `reka-ui`,日期类型一律经本出口(`shadcn add calendar` 重放后须补回)。
export type { DateRange, DateValue } from 'reka-ui'
