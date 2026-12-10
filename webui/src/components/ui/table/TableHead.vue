<script setup lang="ts">
/**
 * NEPTUNIUM_V1 D3（令② 的结果级兜底）· **R-9 扩面**。
 *
 * 病灶：同族基元 `TableCell.vue` 早在 R-9 期就补了 `min-w-0 overflow-hidden`
 * （固定布局下无档列会塌成 0px，`whitespace-nowrap` 的内容不受约束直接溢出压邻列），
 * 而 `TableHead` **没有** ⇒ 列头一旦长于内容盒（pt/ja 长词，实测 12 处），
 * 溢出的是 `overflow: visible` 的裸文本 —— **看得见地压到相邻列头**（业主令②「文本重叠」）。
 *
 * 语义分工（两件同族，不许再分叉）：
 *  * `TableCell`：值侧的**截断**（`nowrap` + `overflow-hidden`，长值走 `TruncatedText` 挂提示）；
 *  * `TableHead`：列头侧的**硬界**——列头无截断载体（不挂 Tooltip：表头只是名字，
 *    真溢出说明列宽档不足，应由列宽派生或 `header_ink_matrix` 门禁去修，不是在这里塞省略号）。
 *
 * `min-w-0` 同 TableCell：固定布局 + 窄容器下无档列不塌缩的前提。
 * 其余保持上游逐字节（class 串只增两枚工具类）。
 */
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <th
    data-slot="table-head"
    :class="cn('text-foreground h-10 px-2 text-left align-middle font-medium whitespace-nowrap [&:has([role=checkbox])]:pr-0 min-w-0 overflow-hidden', props.class)"
  >
    <slot />
  </th>
</template>
