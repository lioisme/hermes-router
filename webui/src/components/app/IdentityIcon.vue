<script setup lang="ts">
/**
 * 识别图标槽（IODINE_V1 D5；令④「图标位置不同」）。
 *
 * 两 domain 同一位置/尺寸；内部按 domain 选 BrandIcon / ModelIcon。
 * 页面与面板不得各自摆图标。
 */
import BrandIcon from '@/components/app/BrandIcon.vue'
import ModelIcon from '@/components/app/ModelIcon.vue'
import { Mail } from 'lucide'
import { MorphIcon } from 'morphicons/vue'

defineProps<{
  domain: 'client' | 'vendor' | 'email'
  name: string
  label: string
}>()
</script>

<template>
  <BrandIcon
    v-if="domain === 'client'"
    :icon-key="name"
    :label="label"
    size="size-4"
  />
  <ModelIcon
    v-else-if="domain === 'vendor'"
    :model-vendor-key="name"
    :label="label"
    size="size-4"
  />
  <MorphIcon
    v-else
    :icon="Mail"
    reducedMotion="user"
    class="size-4 shrink-0 text-muted-foreground"
    aria-hidden="true"
  />
</template>
