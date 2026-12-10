<script setup lang="ts">
/**
 * 法务文档呈现件(WO-164 令⑦):隐私政策/服务条款共用。
 * 内容由管理员按语言配置(Markdown);禁用/未配置态给明确空态。
 */
import { computed } from 'vue'
import { t } from '@/locales'
import { renderMarkdownHtml } from '@/lib/markdown'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import HScroll from '@/components/app/HScroll.vue'
import { FileText } from 'lucide'
import { MorphIcon } from 'morphicons/vue'

const props = defineProps<{
  title: string
  content: string
  disabled?: boolean
  loading?: boolean
}>()

const html = computed(() => (props.content ? renderMarkdownHtml(props.content) : ''))
</script>

<template>
  <Card>
    <CardHeader>
      <h1 class="sr-only">{{ props.title }}</h1>
      <CardTitle>{{ props.title }}</CardTitle>
    </CardHeader>
    <CardContent>
      <div
        v-if="props.loading"
        class="flex flex-col gap-3"
      >
        <Skeleton class="h-5 w-48" />
        <Skeleton class="h-4 w-full" />
        <Skeleton class="h-4 w-5/6" />
        <Skeleton class="h-4 w-2/3" />
      </div>
      <Empty
        v-else-if="props.disabled || !props.content"
        class="py-12"
      >
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="FileText" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ props.disabled ? t('legal.disabled') : t('legal.empty') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <!-- 复杂 Markdown 表在窄屏可横向滚动;整篇文档仍按容器宽排版(只有表格撑宽) -->
      <HScroll v-else>
        <!-- eslint-disable-next-line vue/no-v-html -- 经 lib/markdown DOMPurify 净化(script/事件属性剥离) -->
        <!-- eslint-disable vue/no-v-html -- 经 lib/markdown DOMPurify 净化(script/事件属性剥离) -->
        <div
          class="flex min-w-0 flex-col gap-3 text-sm leading-relaxed [&_a]:text-primary [&_a]:underline [&_blockquote]:border-l-2 [&_blockquote]:border-border [&_blockquote]:pl-4 [&_h1]:text-xl [&_h1]:font-semibold [&_h2]:mt-2 [&_h2]:text-lg [&_h2]:font-semibold [&_h3]:text-base [&_h3]:font-semibold [&_li]:ml-5 [&_li]:list-disc [&_ol_li]:list-decimal [&_pre]:overflow-auto [&_pre]:rounded [&_pre]:bg-muted [&_pre]:p-3 [&_table]:w-full [&_table]:border-collapse [&_td]:border [&_td]:border-border [&_td]:p-2 [&_th]:border [&_th]:border-border [&_th]:p-2"
          v-html="html"
        />
        <!-- eslint-enable vue/no-v-html -->
      </HScroll>
    </CardContent>
  </Card>
</template>
