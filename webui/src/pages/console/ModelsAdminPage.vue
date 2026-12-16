<script setup lang="ts">
/**
 * 模型管理宿主（RUBIDIUM_V1 D1；**BROMINE_V1 D8 改判**：第八十二次业主令⑨；
 * **RADIUM_V1 D7**：第八十七次业主令③ —— Tab = 平台模型 / 上游模型）。
 *
 * 令⑨ 逐字：「所有 Tab 只能做同界面视图切换，禁止作为进入其它界面的入口」。
 * 因此 Tab 身份是宿主视图状态：`Tabs v-model` + `?view=platform|upstream` 同页镜像
 * （`replace` 不产生历史）；旧路径只作 redirect 书签腿。
 *
 * **UNBIOCTIUM_V1 批4 U4-2（第一百二十七次业主令⑥）**：本页仅存**平台模型 / 上游模型**
 * 两个表格板块；别名功能全链删除；价格同步面已并入统一「模型数据同步器」（批5 U5-1，令⑦）。
 * **UNTRISEPTIUM_V1 令⑩**：模型数据同步器是应用功能，自系统设置「数据与维护」分区迁入
 * 本页第三 Tab（`?view=sync`；宿主页侧栏条即一级入口，零新增路由）。
 */
import { ModelMetadataSyncCard, ModelSyncCard, PageHeader, PlatformModelsPanel, UpstreamModelsPanel } from '@/lib/components'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { t } from '@/locales'
import { useTabView } from '@/composables/useTabView'

const TABS = ['platform', 'upstream', 'sync'] as const
const { tab } = useTabView(TABS, 'platform')

const TAB_KEYS: Record<(typeof TABS)[number], 'nav.adminVirtualModels' | 'nav.adminUpstreamModels' | 'nav.adminModelSync'> = {
  platform: 'nav.adminVirtualModels',
  upstream: 'nav.adminUpstreamModels',
  sync: 'nav.adminModelSync',
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- 页题 ≡ 侧栏键「模型管理」(V330 族:页题与侧栏条目同源) -->
    <PageHeader :title="t('nav.adminModels')" />

    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger class="h-9!"
          v-for="item in TABS"
          :key="item"
          :value="item"
        >
          {{ t(TAB_KEYS[item]) }}
        </TabsTrigger>
      </TabsList>
      <TabsContent value="platform">
        <PlatformModelsPanel />
      </TabsContent>
      <TabsContent value="upstream">
        <UpstreamModelsPanel />
      </TabsContent>
      <TabsContent value="sync">
        <div class="flex flex-col gap-6">
          <ModelSyncCard />
          <ModelMetadataSyncCard />
        </div>
      </TabsContent>
    </Tabs>
  </div>
</template>
