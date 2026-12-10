<script setup lang="ts">
/**
 * FilterBar(UNPENTENNIUM D3,业主令③;UNHEXBIUM W1 扩槽):页级/Tab 级/卡级筛选行**唯一容器**。
 *
 * 排版标准(作用域跟随档,DESIGN.md「页面骨架与列表状态」):
 *  * 筛选行一律本件 —— 页级置于 `PageHeader` 之下、内容卡之上;卡级置于 `CardContent` 首行;
 *  * 动作件(创建/同步/清理)一律进 `#actions` 槽:右对齐 `ml-auto`、`gap-2`、禁住默认槽;
 *  * 清除筛选进 `#reset` 槽:留在筛选流内(不右推),与筛选器/搜索相邻;
 *  * 子件用 shadcn 官方缺省尺寸档(禁逐点手写 `h-8/h-9`,禁 `size="sm"`);
 *  * 顺序 = 筛选 → 搜索 → 清除(`#reset`)→ 动作(`#actions`);
 *  * 移动档(`<sm`)= 单列满宽,`sm` 起横排;筛选控件宽度一律 `w-full sm:w-N`。
 * 门禁 = `ui_discipline.mjs`(筛选行唯一容器 / 页头 actions 禁筛选器)。
 */
</script>

<template>
  <div
    class="flex flex-col items-start gap-2 sm:flex-row sm:flex-wrap sm:items-center"
    data-testid="filter-bar"
  >
    <slot />
    <slot name="reset" />
    <div
      v-if="$slots.actions"
      class="flex w-full flex-col gap-2 sm:ml-auto sm:w-auto sm:flex-row sm:flex-wrap sm:items-center sm:justify-end"
      data-testid="filter-bar-actions"
    >
      <slot name="actions" />
    </div>
  </div>
</template>
