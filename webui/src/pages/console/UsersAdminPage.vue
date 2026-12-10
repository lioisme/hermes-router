<script setup lang="ts">
/**
 * 用户管理宿主（RUBIDIUM_V1 D1；**BROMINE_V1 D8 改判**：第八十二次业主令⑨）。
 *
 * Tab = 同界面视图（`Tabs v-model` + `?view=list|invites|email` 镜像）；旧路径
 * `/console/users/invites`、`/console/invite-relations` 只作 redirect 书签腿。
 * **UNTRIENNIUM_V1 令⑨（第一百三十七次业主令）**:新增「邮箱分布」Tab ——
 * 邮箱域名分布图自识别管理迁入(提供商聚合 ≤11 桶为宜)。
 * **UNQUADQUADIUM_V1 令⑥**:图表类型 = 扇形图(`PieChart`,逐扇数据由内嵌
 * 图例承载;原「环形分段」意图落位,下方明细表退役)。
 */
import { PageHeader, UsersAnalyticsPanel } from '@/lib/components'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { t } from '@/locales'
import { useTabView } from '@/composables/useTabView'
import { InviteRelationsPanel, UsersPanel } from '@/lib/components'

const TABS = ['list', 'invites', 'email'] as const
const { tab } = useTabView(TABS, 'list')
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- 页题 ≡ 侧栏键「用户管理」(V330 族:页题与侧栏条目同源) -->
    <PageHeader :title="t('nav.adminUsers')" />

    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger value="list">
          {{ t('nav.adminUsersList') }}
        </TabsTrigger>
        <TabsTrigger value="invites">
          {{ t('nav.adminInviteRelations') }}
        </TabsTrigger>
        <TabsTrigger value="email">
          {{ t('mailHub.domainDistTitle') }}
        </TabsTrigger>
      </TabsList>
      <TabsContent value="list">
        <UsersPanel />
      </TabsContent>
      <TabsContent value="invites">
        <InviteRelationsPanel />
      </TabsContent>
      <TabsContent value="email">
        <UsersAnalyticsPanel />
      </TabsContent>
    </Tabs>
  </div>
</template>
