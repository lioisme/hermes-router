<script setup lang="ts">
/**
 * 带忙态的官方 Button 工厂（UNHEXTRIUM W7；令④「按钮加载策略统一」）。
 *
 * 唯一形态：`Loader2` 单实例（`animate-spin`）+ `aria-busy` + 忙时禁用；
 * 业务面禁再自拼 Spinner/v-if 换件（DESIGN busy 单源纪律）。
 */
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'

withDefaults(defineProps<{
  loading?: boolean
  /** 非忙态的业务禁用(表单未就绪等);与 loading 取或 */
  disabled?: boolean
}>(), { loading: false, disabled: false })
</script>

<template>
  <Button
    :disabled="loading || disabled || undefined"
    :aria-busy="loading || undefined"
  >
    <Spinner v-if="loading" data-icon="inline-start" />
    <slot />
  </Button>
</template>
