<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <main
    data-slot="sidebar-inset"
    :class="cn(
      // 官方 registry 形态(unovue/shadcn-vue new-york-v4)逐串回归 + 本仓一条既有增项:
      //  `min-w-0` = V50 滚动宿主链的收缩前提(CAESIUM D8 判据 f02 依赖),
      //  官方件无此串 ⇒ `w-full` 的 flex 子项会被长内容撑破宿主(f02 ②必红)。
      //  CERIUM_V1 D5(业主令⑤「和最开始的不一样」):`size-full`/`w-full flex-1`
      //  的非官方换写与字符串序整体退役,除 `min-w-0` 外逐字对齐上游。
      'bg-background relative flex w-full min-w-0 flex-1 flex-col',
      'md:peer-data-[variant=inset]:m-2 md:peer-data-[variant=inset]:ml-0 md:peer-data-[variant=inset]:rounded-xl md:peer-data-[variant=inset]:shadow-sm md:peer-data-[variant=inset]:peer-data-[state=collapsed]:ml-2',
      props.class,
    )"
  >
    <slot />
  </main>
</template>
