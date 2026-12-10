<script setup lang="ts">
import type { AcceptableValue } from '@/components/ui/select'
import { ChevronFirst, ChevronLast, ChevronLeft, ChevronRight } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, watch } from 'vue'
import { useUiStore } from '@/stores/ui'
import { t } from '@/locales'
import { formatNumber } from '@/lib/money'
import { MAX_PAGE_SIZE, PAGE_SIZE_OPTIONS } from '@/lib/list'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
// OBSIDIAN_V2 D10(要求⑪):分页改吃官方 ui/pagination 原语(本组件曾是唯一手搓分页,
// 而 ui/pagination 全家零消费 = 孤儿组件)。对外 props/emit 契约不变,13 处调用点零改动。
// WO-131 批3 C2(令⑥):单页态翻页臂隐藏,消灭死控件;每页条数选择器恒可用。
import {
  Pagination,
  PaginationContent,
  PaginationEllipsis,
  PaginationFirst,
  PaginationItem,
  PaginationLast,
  PaginationNext,
  PaginationPrevious,
} from '@/components/ui/pagination'

const props = withDefaults(defineProps<{
  page: number
  pageSize: number
  total: number
  pageSizeOptions?: number[]
  /**
   * CAESIUM_V1 D10(业主要求⑩):本表选中的每页条数是否写回**全局偏好**。
   * 缺省 true(13 张主列表共享一份偏好 = 与主题/语言同级的纯前端设置);
   * 弹窗/详情页内的嵌入式小表传 false(改它不该把全站主表翻页尺寸一起改掉)。
   */
  persistPageSize?: boolean
}>(), {
  pageSizeOptions: () => [...PAGE_SIZE_OPTIONS],
  persistPageSize: true,
})

const ui = useUiStore()
const emit = defineEmits<{
  'update:page': [page: number]
  'update:pageSize': [size: number]
}>()

// NEXUS_V2 D7(REQ-07):前端硬钳页大小 —— 大页全表渲染是卡顿/掉帧源,
// 后端 page_size_max 调大不放大前端渲染面(结构性 clamp,选项与回发双封口)。
// 常量单源 `lib/list.ts`(与偏好归一、域校验同一处)。
const emitOptions = computed(() => props.pageSizeOptions.filter(n => n <= MAX_PAGE_SIZE))

/** 选择即全局偏好(D10,业主要求⑩)+ 页内即时生效。
 * UNHEXBIUM W2(令②):仍写偏好(⑩ 契约),同时**发射**供父级补「回第 1 页」——
 * 旧形态父级若只绑 `:page-size`(computed setter 被绕过),页码停在越界页。 */
function choosePageSize(value: number) {
  const size = Math.min(value, MAX_PAGE_SIZE)
  if (props.persistPageSize) ui.listPageSize = size
  if (size !== props.pageSize) emit('update:pageSize', size)
}

const pageCount = computed(() => Math.max(1, Math.ceil(props.total / props.pageSize)))

/** UNHEXBIUM W2(令②):总数缩小(删单/筛选)时当前页越界 ⇒ 单点回退末页 ——
 * 父级只绑 `update:page` 即可(旧形态由各页自制 maybeBackpage,多数页面没有)。 */
watch(pageCount, (n) => {
  if (props.page > n) emit('update:page', n)
})

/** 官方分页臂在第一页/末页自行置灰,单页态整组隐藏(令⑥);此处只兜越界值(总数变动后的当前页)。 */
function go(page: number) {
  const clamped = Math.min(Math.max(1, page), pageCount.value)
  if (clamped !== props.page) emit('update:page', clamped)
}
</script>

<template>
  <!-- CRAFT_V1 D13(G-V11a):分层 wrap + min-w-0 + 触控目标;窄屏不挤压错位 -->
  <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
    <div class="min-w-0 truncate text-sm text-muted-foreground tabular-nums">
      {{ t('common.total', { n: formatNumber(props.total) }) }}
    </div>
    <div class="flex min-w-0 flex-wrap items-center justify-end gap-x-3 gap-y-2">
      <Select
        v-if="emitOptions.length > 1"
        :model-value="String(props.pageSize)"
        @update:model-value="(v: AcceptableValue) => choosePageSize(Number(v))"
      >
        <SelectTrigger
          size="sm"
          class="min-w-24 shrink-0 sm:min-w-28"
          :aria-label="t('common.rowsPerPage', { n: props.pageSize })"
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent align="end">
          <SelectItem
            v-for="n in emitOptions"
            :key="n"
            :value="String(n)"
          >
            {{ t('common.rowsPerPage', { n }) }}
          </SelectItem>
        </SelectContent>
      </Select>
      <Pagination
        v-if="pageCount > 1"
        class="w-auto min-w-0 justify-end"
        :page="props.page"
        :total="props.total"
        :items-per-page="props.pageSize"
        :sibling-count="1"
        @update:page="go"
      >
        <!-- 页码直达(sibling-count=1 + 省略号)取代旧「x / y」文本:
             当前页码即信息,零重复(要求⑧),且长表可一跳到达。
             `flex-wrap` = 要求①硬约束:导航条自身不得成为横滚源(375px 视口下换行)。 -->
        <PaginationContent v-slot="{ items }" class="flex-wrap justify-end gap-1">
          <!-- 首/末在窄档隐藏:省略号档恒显「1」与末页码,信息零损失(hz-01 触屏热区优先);
               上/下一页保留 = 翻页是主通路。 -->
          <PaginationFirst
            class="hidden sm:inline-flex"
            size="icon-sm"
            :aria-label="t('common.firstPage')"
          >
            <MorphIcon :icon="ChevronFirst" reducedMotion="user" />
          </PaginationFirst>
          <PaginationPrevious
            size="icon-sm"
            :aria-label="t('common.prevPage')"
          >
            <MorphIcon :icon="ChevronLeft" reducedMotion="user" />
          </PaginationPrevious>
          <template v-for="(item, index) in items" :key="`${item.type}-${index}`">
            <PaginationItem
              v-if="item.type === 'page'"
              :value="item.value"
              size="icon-sm"
              :is-active="item.value === props.page"
              :aria-label="t('common.goToPage', { n: item.value })"
            />
            <PaginationEllipsis
              v-else
              class="size-8 text-muted-foreground"
            />
          </template>
          <PaginationNext
            size="icon-sm"
            :aria-label="t('common.nextPage')"
          >
            <MorphIcon :icon="ChevronRight" reducedMotion="user" />
          </PaginationNext>
          <PaginationLast
            class="hidden sm:inline-flex"
            size="icon-sm"
            :aria-label="t('common.lastPage')"
          >
            <MorphIcon :icon="ChevronLast" reducedMotion="user" />
          </PaginationLast>
        </PaginationContent>
      </Pagination>
    </div>
  </div>
</template>
