<script setup lang="ts">
/**
 * 设置页二级板块。
 *
 * 七分区是领域一级分类,分区内的二级板块恒为静态展开 —— 业主 2026-12-09
 * 要求删除板块折叠,避免同一屏出现多套开合状态。`ReservedUsernamesCard`
 * 的“新建组”是表单披露,不是板块折叠,不属本件。
 *
 * 业主 2026-12-12:板块标题此前是 `text-sm`，比其下 `CardTitle` 的 `text-base`
 * 还小（层级倒置）。标题升为 `text-base font-semibold`，并用 `aria-labelledby`
 * 把 section 与标题关联。
 */
import { useId } from 'vue'

defineProps<{
  title: string
}>()

const titleId = useId()
</script>

<template>
  <section
    data-slot="settings-group"
    class="flex flex-col gap-3"
    :aria-labelledby="titleId"
  >
    <h2 :id="titleId" class="text-base font-semibold">{{ title }}</h2>
    <div class="flex flex-col gap-6">
      <slot />
    </div>
  </section>
</template>
