<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from '@/components/ui/breadcrumb'
import { t } from '@/locales'
import { resolveTitleKey } from '@/lib/pageTitle'

const route = useRoute()

interface Crumb {
  label: string
  to?: string
}

const crumbs = computed<Crumb[]>(() => {
  const inAdmin = route.path.startsWith('/console')
  const list: Crumb[] = [
    { label: inAdmin ? t('nav.adminSection') : t('nav.workspace'), to: inAdmin ? '/console/models' : '/usage' },
  ]
  // CHROMA D6(V41):页题键经单源解引用取(旧形态把 `meta.titleKey` 强转成键类型后直喂 `t()`
  // ⇒ 设置分区的函数形态取键器被当译文渲染成其源码)
  const key = resolveTitleKey(route)
  // 详情页：插入父级列表，再以 meta 标题收尾
  // RUBIDIUM_V1 D1:父级列表 = 合并页宿主(模型管理 / 商业治理;Tab 身份在路径段)
  if (route.path.startsWith('/console/models/platform/') && route.params.id) {
    list.push({ label: t('nav.adminModels'), to: '/console/models/platform' })
    if (key) list.push({ label: t(key, { name: String(route.params.id) }) })
  }
  else if (key) {
    list.push({ label: t(key) })
  }
  return list
})
</script>

<template>
  <!-- STACK_V1 OR-02:官方 `ui/breadcrumb` 八件此前零消费而本件手写同能力
       (nav/ol/li + 手绘分隔符)⇒ 改吃官方件。分隔符、aria-current 全由官方件承担。
       MAGNESIUM_V1(业主令③):顶栏标题**恒单行省略** —— `flex-nowrap` + 当前页
       `truncate`;官方缺省的 `flex-wrap + wrap-break-word` 会让长页题换行撑破 48px 栏高。
       完整标题由页头/详情正文承载,顶栏只做定位。 -->
  <Breadcrumb data-testid="breadcrumbs" class="flex min-w-0 items-center overflow-hidden">
    <BreadcrumbList class="min-w-0 flex-nowrap">
      <BreadcrumbItem
        v-for="(crumb, i) in crumbs"
        :key="crumb.to ?? crumb.label"
        :data-testid="i === crumbs.length - 1 ? 'breadcrumb-current' : undefined"
        class="min-w-0"
      >
        <BreadcrumbSeparator v-if="i > 0" class="shrink-0" />
        <BreadcrumbLink
          v-if="crumb.to && i < crumbs.length - 1"
          :as="RouterLink"
          :to="crumb.to"
          class="min-w-0 truncate"
        >
          {{ crumb.label }}
        </BreadcrumbLink>
        <BreadcrumbPage v-else class="min-w-0 truncate font-medium">
          {{ crumb.label }}
        </BreadcrumbPage>
      </BreadcrumbItem>
    </BreadcrumbList>
  </Breadcrumb>
</template>
