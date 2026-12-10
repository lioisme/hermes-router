<script setup lang="ts">
/**
 * 设置页二级板块。
 *
 * 七分区是领域一级分类,分区内的二级板块恒为静态展开 —— 业主 2026-12-09
 * 要求删除板块折叠,避免同一屏出现多套开合状态。`ReservedUsernamesCard`
 * 的“新建组”是表单披露,不是板块折叠,不属本件。
 */
defineProps<{
  title: string
  description?: string
}>()
</script>

<template>
  <section data-slot="settings-group" class="flex flex-col gap-3">
    <div class="flex min-w-0 flex-col gap-1">
      <h2 class="text-sm font-medium">{{ title }}</h2>
      <p v-if="description" class="text-xs text-muted-foreground">
        {{ description }}
      </p>
    </div>
    <div class="flex flex-col gap-6">
      <slot />
    </div>
  </section>
</template>
