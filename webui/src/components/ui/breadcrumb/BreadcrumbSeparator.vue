<script lang="ts" setup>
import type { HTMLAttributes } from 'vue'

import { ChevronRight } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <li
    data-slot="breadcrumb-separator"
    role="presentation"
    aria-hidden="true"
    :class="cn('[&>svg]:size-3.5', props.class)"
  >
    <slot>
      <MorphIcon :icon="ChevronRight" reducedMotion="user" class="cn-rtl-flip" />
    </slot>
  </li>
</template>
