<script setup lang="ts">
/**
 * OBSIDIAN_V1 D1(业主要求⑤根因):基线补 `min-w-0 overflow-hidden`。
 * 固定布局下无档/零宽列实测塌成 0px,而 `whitespace-nowrap` 的内容不受约束
 * 直接溢出压到相邻列(UsersPage 实测:角色列溢出 66px、Token 版本列 25px、
 * 操作列 24px)= 业主所见「指标重叠显示」。截断能力下沉到组件基线后,
 * 27 张表一次性继承,重叠在结构上不可能再发生。
 * (弹层经 Teleport 挂 body,不受本列裁剪影响;徽标/按钮均在列宽内。)
 * ⚠ 注释必须留在 script 块:写在 `<td>` 开标签的属性列表内会被 SFC 编译器
 * 判为 Illegal '/' in tags,并**静默丢弃 `:class` 绑定**(列宽全线失效)。
 */
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <td
    data-slot="table-cell"
    :class="cn('min-w-0 p-2 align-middle overflow-hidden whitespace-nowrap [&:has([role=checkbox])]:pr-0', props.class)"
  >
    <slot />
  </td>
</template>
