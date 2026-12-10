<script setup lang="ts">
/**
 * 图表卡壳唯一实现(SILICON_V1 D10.4;业主要求⑪)。
 *
 * 「卡 + 卡头(题 + 右侧控件)+ 卡体(图)」此前在 `RankingBoard` /
 * `UsageTrendCard` / `UsageAdminPage` 各写一份 `Card/CardHeader/CardTitle/CardAction/
 * CardContent` 装配;本件收成单一声明位,三处改吃。
 *
 * 槽位:
 *  * `title`(缺省 = `title` prop 文本)—— 需要把控件嵌进题行时用;
 *  * `action` —— 卡头右侧(CardAction);
 *  * `header-extra` —— 卡头与卡体之间的附加行(如 UsageTrendCard 的自定义区间选择器);
 *  * default —— 卡体(CardContent)。
 */
import { Card, CardAction, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { cn } from '@/lib/utils'

const props = withDefaults(defineProps<{
  /** 卡题(纯文本;需要控件同行时改用 `title` 槽) */
  title?: string
  /** 题行附加类(如把控件排进题行时的 `flex flex-wrap items-center gap-x-4`) */
  titleClass?: string
  /** 卡体附加类(如 `flex flex-col gap-3`) */
  contentClass?: string
  testId?: string
  /** 卡根附加类(如离屏 `cv-auto`) */
  class?: string
}>(), { title: undefined, titleClass: undefined, contentClass: undefined, testId: undefined, class: undefined })
</script>

<template>
  <Card :class="props.class" :data-testid="props.testId">
    <CardHeader>
      <CardTitle :class="cn('text-base', props.titleClass)">
        <slot name="title">{{ props.title }}</slot>
      </CardTitle>
      <CardAction v-if="$slots.action">
        <slot name="action" />
      </CardAction>
    </CardHeader>
    <!-- TOPAZ_V1 D13(令⑭):`header-extra` 槽自带**板块级间距 + 与表头同内距**,
         调用方零 `mt-*`(旧形态裸槽 ⇒ 日期选择器贴边)。 -->
    <div v-if="$slots['header-extra']" class="px-6 pt-3">
      <slot name="header-extra" />
    </div>
    <CardContent :class="props.contentClass">
      <slot />
    </CardContent>
  </Card>
</template>
