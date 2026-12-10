<script setup lang="ts">
import type { HTMLAttributes } from 'vue'

import { Loader2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { cn } from '@/lib/utils'
import { t } from '@/locales'

const props = defineProps<{
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <MorphIcon :icon="Loader2" reducedMotion="user" role="status" :aria-label="t('common.loading')" :class="cn('size-4 animate-spin', props.class)" />
</template>
