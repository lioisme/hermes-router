<script setup lang="ts">
import type { HTMLAttributes } from 'vue'

import { PanelLeft } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { cn } from '@/lib/utils'
import { Button } from '@/components/ui/button'
import { useSidebar } from './utils'
import { t } from '@/locales'

const props = defineProps<{
  class?: HTMLAttributes['class']
}>()

const { toggleSidebar } = useSidebar()
</script>

<template>
  <Button
    data-sidebar="trigger"
    data-slot="sidebar-trigger"
    variant="ghost"
    size="icon-sm"
    :class="cn('', props.class)"
    @click="toggleSidebar"
  >
    <MorphIcon :icon="PanelLeft" reducedMotion="user" class="cn-rtl-flip" />
    <span class="sr-only">{{ t('common.toggleSidebar') }}</span>
  </Button>
</template>
