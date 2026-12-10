<script setup lang="ts">
import type { DialogContentEmits, DialogContentProps } from 'reka-ui'

import type { HTMLAttributes } from 'vue'
import { X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { reactiveOmit } from '@vueuse/core'
import { ref } from 'vue'
import {
  DialogClose,
  DialogContent,
  DialogPortal,
  useForwardPropsEmits,
} from 'reka-ui'
import { cn, useNoScrollFocusRestore } from '@/lib/utils'
import { t } from '@/locales'
import { Button } from '@/components/ui/button'
import DialogOverlay from './DialogOverlay.vue'

defineOptions({
  inheritAttrs: false,
})

const props = withDefaults(defineProps<DialogContentProps & { class?: HTMLAttributes['class'], showCloseButton?: boolean }>(), {
  showCloseButton: true,
})
const emits = defineEmits<DialogContentEmits>()

const delegatedProps = reactiveOmit(props, 'class')

const forwarded = useForwardPropsEmits(delegatedProps, emits)

const contentRef = ref<{ $el?: HTMLElement } | null>(null)

// STRATUM_V1 D1(业主要求①):关闭时归还焦点但不滚页(根因与判据见 `lib/utils.ts`)
const { onOpenAutoFocus: recordOpener, onCloseAutoFocus } = useNoScrollFocusRestore()

/**
 * UNQUADTRIUM_V1 令③:打开时焦点给**对话框容器自身**(FocusScope 容器 tabindex=-1),
 * 而非首个可聚焦子元素 —— 详情格的 HintIcon/图标钮是可聚焦 span,reka 的
 * TooltipTrigger 对 focus 事件同样开浮层,自动聚焦命中即「未悬停 tooltip 自显」。
 * 容器无提示语义;Tab 仍从容器步入首个子元素,trap 与关闭归还语义不变。
 */
function onOpenAutoFocus(event: Event) {
  recordOpener()
  event.preventDefault()
  contentRef.value?.$el?.focus({ preventScroll: true })
}
</script>

<template>
  <DialogPortal>
    <DialogOverlay />
    <DialogContent
      ref="contentRef"
      data-slot="dialog-content"
      v-bind="{ ...$attrs, ...forwarded }"
      @open-auto-focus="onOpenAutoFocus"
      @close-auto-focus="onCloseAutoFocus"
      :class="cn('bg-popover text-popover-foreground data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 ring-foreground/10 grid max-w-[calc(100%-2rem)] gap-6 rounded-xl p-6 text-sm ring-1 duration-100 sm:max-w-md fixed top-1/2 left-1/2 z-50 w-full -translate-x-1/2 -translate-y-1/2 outline-none max-h-[calc(100dvh-2rem)] overflow-y-auto overflow-x-hidden [&>*]:min-w-0', props.class)"
    >
      <slot />

      <DialogClose
        v-if="showCloseButton"
        data-slot="dialog-close"
        as-child
      >
        <Button variant="ghost" class="absolute top-4 right-4" size="icon-sm">
          <MorphIcon :icon="X" reducedMotion="user" />
          <span class="sr-only">{{ t('common.close') }}</span>
        </Button>
      </DialogClose>
    </DialogContent>
  </DialogPortal>
</template>
