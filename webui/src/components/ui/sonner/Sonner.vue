<script lang="ts" setup>
import type { ToasterProps } from 'vue-sonner'

import { CircleCheck, Info, Loader2, OctagonX, TriangleAlert, X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { reactiveOmit } from '@vueuse/core'
import { Toaster as Sonner } from 'vue-sonner'
import { cn } from '@/lib/utils'

const props = defineProps<ToasterProps>()
const delegatedProps = reactiveOmit(props, 'class', 'toastOptions')
/**
 * STACK_V1 HS-06 · 与上游唯一的差异是模板里 `--gray2` 一行(EXCEPTIONS **R-34**)。
 * 上游那行写的是 `hsl(var(--popover) / 0.9)`,**假定令牌是 hsl 通道三元组**;本站走
 * shadcn v4 官方 oklch 轨道(`--popover: oklch(1 0 0)`)⇒ `hsl(oklch(…) / 0.9)` 非法,
 * 整条声明被 CSS 丢弃,`--gray2` 静默回落到 vue-sonner 自带缺省灰 —— 不报错、不红,
 * 只"吐司次级色不太对"。正解 = 与令牌同色空间的 `color-mix`。真机判据 = e2e `j20`。
 */
</script>

<template>
  <Sonner
    :class="cn('toaster group', props.class)"
    :style="{
      '--normal-bg': 'var(--popover)',
      '--normal-text': 'var(--popover-foreground)',
      '--normal-border': 'var(--border)',
      '--border-radius': 'var(--radius)',
      '--gray2': 'color-mix(in oklch, var(--popover) 90%, transparent)',
      '--gray3': 'var(--border)',
      '--gray4': 'var(--border)',
      '--gray5': 'var(--border)',
      '--gray12': 'var(--popover-foreground)',
    }"
    :toast-options="props.toastOptions ?? {
      classes: {
        toast: 'rounded-2xl',
      },
    }"
    v-bind="delegatedProps"
  >
    <template #success-icon>
      <MorphIcon :icon="CircleCheck" reducedMotion="user" class="size-4" />
    </template>
    <template #info-icon>
      <MorphIcon :icon="Info" reducedMotion="user" class="size-4" />
    </template>
    <template #warning-icon>
      <MorphIcon :icon="TriangleAlert" reducedMotion="user" class="size-4" />
    </template>
    <template #error-icon>
      <MorphIcon :icon="OctagonX" reducedMotion="user" class="size-4" />
    </template>
    <template #loading-icon>
      <div>
        <MorphIcon :icon="Loader2" reducedMotion="user" class="size-4 animate-spin" />
      </div>
    </template>
    <template #close-icon>
      <MorphIcon :icon="X" reducedMotion="user" class="size-4" />
    </template>
  </Sonner>
</template>
