<script setup lang="ts">
/**
 * PROTACTINIUM_V1 D3(令④):提供商**凭证管理**独立界面(WO-90 第九十次)。
 *
 * 三面拆分后的宿主之一;入口单源 = 提供商卡片「更多」菜单「凭证管理」项
 * (AMERICIUM D6 改判卡体不可点;FERMIUM_V1 令⑤页头跨面入口退役)。
 * 本页只承载 `ProviderCredentialsPanel`(受控 instanceId,RA-24 语义不变)。
 */
import { computed, watch } from 'vue'
import { useRoute } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { ProviderDriver, ProviderInstance } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { driverName, providerName } from '@/lib/domain/driverLabels'
import { DriverIcon, PageHeader, ProviderCredentialsPanel, TablePanelSkeleton } from '@/lib/components'
import { Card, CardContent } from '@/components/ui/card'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'

const route = useRoute()
const id = computed(() => String(route.params.id))

const driversHandle = useAsyncData(() => providerInstancesApi.drivers(), { staleTime: Infinity, gcTime: Infinity })
const drivers = computed<ProviderDriver[]>(() => driversHandle.data.value ?? [])

const detailHandle = useAsyncData(() => providerInstancesApi.get(id.value))
const instance = computed<ProviderInstance | null>(() => detailHandle.data.value ?? null)
const driver = computed<ProviderDriver | null>(() =>
  drivers.value.find(d => d.name === instance.value?.driver_name) ?? null,
)

watch(id, () => {
  detailHandle.data.value = null
  void detailHandle.run()
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="providerName(instance) || t('provider.tabCredentials')"
      :subtitle="instance ? (driverName(driver) || instance.driver_name) : undefined"
      :loading="detailHandle.phase.value === 'loading' || driversHandle.phase.value === 'loading'"
      back-to="/console/providers"
    >
      <!-- LANTHANUM D10(TG12):页头挂 DriverIcon(同 ProviderModelsPage 范式,呈现律 V248) -->
      <template #icon>
        <DriverIcon :icon-key="driver?.icon_key" :label="driverName(driver)" size="size-6" />
      </template>
      <!-- FERMIUM_V1 D4(令⑤):页头跨面入口退役,三面入口单源 = 卡片「更多」菜单 -->
    </PageHeader>
    <TablePanelSkeleton v-if="detailHandle.phase.value === 'loading'" />
    <ProviderCredentialsPanel v-else-if="instance" :instance-id="instance.id" />
    <Card v-else>
      <CardContent class="py-12">
        <Empty><EmptyHeader><EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle></EmptyHeader></Empty>
      </CardContent>
    </Card>
  </div>
</template>
