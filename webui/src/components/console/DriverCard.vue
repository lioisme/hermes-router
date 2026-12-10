<script setup lang="ts">
/**
 * ACTINIUM_V1 D7:提供商驱动卡片(第八十八次业主令①「点卡片即进编辑配置」)。
 *
 * 契约:
 *  * **整卡 = 一次导航**(`RouterLink` → `/console/providers/new?driver=<name>`)——
 *    卡内零「选择此驱动」按钮、零 `@click`,与 `docs/DESIGN.md:766-781`(V66
 *    「点击厂商 = 一次导航,不是一次写」)同范式;
 *  * 选择态由 **URL 承载**(可深链、刷新保留、后退回选择面),不落内存态;
 *  * 身份文本只经 `lib/driverLabels.ts` 取名(宪审 `CR6`:禁 manifest 直穿);
 *  * 图标 = `DriverIcon`(未命中落本项目图标,ACTINIUM D8)。
 */
import type { ProviderDriver } from '@/api'
import { computed } from 'vue'
import { driverDescription, driverName } from '@/lib/domain/driverLabels'
import { driverTagBadges } from '@/lib/domain/driverTags'
import { protocolLabel } from '@/lib/domain/protocolLabels'
import { DriverIcon } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'

const props = withDefaults(defineProps<{
  driver: ProviderDriver
  /** 选中态(当前 URL 指向本驱动) */
  selected?: boolean
}>(), {
  selected: false,
})

const name = computed(() => driverName(props.driver))
const description = computed(() => driverDescription(props.driver))
const to = computed(() => ({
  path: '/console/providers/new',
  query: { driver: props.driver.name },
}))
</script>

<template>
  <!-- 整卡即链接:命中区 = 卡面 100%,键盘 Enter/Space 由 `<a>` 语义承担;
       焦点环由 `focus-visible` 显式给出(禁用浏览器缺省描边以免与主题冲突)。 -->
  <RouterLink
    :to="to"
    class="group/driver-card block rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
    :data-testid="`driver-${driver.name}`"
    :data-selected="selected || undefined"
    :aria-current="selected ? 'true' : undefined"
  >
    <Card
      class="flex h-full flex-col transition-colors group-hover/driver-card:border-primary/60"
      :class="selected ? 'border-primary' : undefined"
    >
      <CardHeader>
        <CardTitle class="flex min-w-0 items-center gap-2 text-base">
          <DriverIcon :icon-key="driver.icon_key ?? null" :label="name" size="size-5" />
          <span class="truncate">{{ name }}</span>
        </CardTitle>
      </CardHeader>
      <CardContent class="flex flex-1 flex-col gap-3">
        <p class="line-clamp-2 min-h-8 text-xs text-muted-foreground">{{ description }}</p>
        <div class="mt-auto flex flex-wrap gap-1">
          <!-- COPERNICIUM S02(G1-T1,令⑥):驱动标签徽标(单源 lib/driverTags;
               Badge 档不上品牌色;呈现序 = 开放→私有→匿名→公益) -->
          <Badge
            v-for="b in driverTagBadges(driver.tags)"
            :key="`tag-${b.key}`"
            :variant="b.variant"
            :data-testid="`driver-tag-${b.key}`"
          >{{ b.label }}</Badge>
          <Badge v-for="p in driver.protocols" :key="p" variant="outline">{{ protocolLabel(p) }}</Badge>
          <Badge variant="secondary" class="font-mono">{{ driver.name }}</Badge>
        </div>
      </CardContent>
    </Card>
  </RouterLink>
</template>
