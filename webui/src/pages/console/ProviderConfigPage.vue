<script setup lang="ts">
/**
 * PROTACTINIUM_V1 D3(令④):提供商**配置编辑**独立界面(WO-90 第九十次)。
 *
 * 三面拆分后的宿主之一:本页**只承载配置表单**(与创建态同一件
 * `ProviderConfigForm`,ACTINIUM 令③「一模一样」契约续存);上游模型与凭证
 * 各有独立路由(`/models`、`/credentials`),Tab 聚合宿主退役。
 * 返回入口恰一枚(`PageHeader back-to`)。
 */
import { ArrowLeft } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { ProviderDriver, ProviderInstance } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { driverName, missingRequiredFields, providerName } from '@/lib/domain/driverLabels'
import { driverTagBadges } from '@/lib/domain/driverTags'
import type { ProviderFormState } from '@/lib/providerForm'
import { formStateFromInstance, toUpdateBody, validProviderCapacity } from '@/lib/providerForm'
import { draftErrors, draftFormError, type EndpointDraft } from '@/lib/domain/endpointDraft'
import { CapacityStatus, CardSkeleton, DriverIcon, PageHeader, ProviderConfigForm } from '@/lib/components'
import { notifyError, notifySuccess, notifyWarn } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'

const route = useRoute()
const router = useRouter()
const id = computed(() => String(route.params.id))

const driversHandle = useAsyncData(() => providerInstancesApi.drivers(), { staleTime: Infinity, gcTime: Infinity })
const drivers = computed<ProviderDriver[]>(() => driversHandle.data.value ?? [])

const detailHandle = useAsyncData(() => providerInstancesApi.get(id.value))
// 状态重取不经过配置水合，不能覆盖正在编辑的草稿。
const capacityHandle = useAsyncData(async () => (await providerInstancesApi.get(id.value)).capacity, {
  refetchInterval: 5000,
})
const instance = computed<ProviderInstance | null>(() => detailHandle.data.value ?? null)
const driver = computed<ProviderDriver | null>(() =>
  drivers.value.find(d => d.name === instance.value?.driver_name) ?? null,
)

const form = ref<ProviderFormState>(formStateFromInstance(null))
const saving = ref(false)
// PROTACTINIUM_V1 D4(令⑤):接入点行内连通测试(busy 单行;结果 toast 含延迟)
const probingKey = ref<string | null>(null)

watch(instance, (row) => {
  form.value = formStateFromInstance(row)
}, { immediate: true })

watch(id, () => {
  // WO-166 令④:同一路由记录参数切换必须清旧快照 ⇒ 首载骨架成立(禁先显旧实例)。
  detailHandle.data.value = null
  capacityHandle.data.value = null
  void detailHandle.run()
  void capacityHandle.run()
})

async function probeEndpoint(row: EndpointDraft) {
  if (!row.id || !instance.value || probingKey.value) return
  probingKey.value = row.key
  try {
    const r = await providerInstancesApi.probeEndpoint(instance.value.id, row.id)
    if (r.ok) notifySuccess('provider.probeOk', { ms: r.latency_ms })
    else notifyError(new Error(r.error ?? 'probe failed'))
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    probingKey.value = null
  }
}

async function save() {
  if (!instance.value) return
  if (driver.value) {
    const missing = missingRequiredFields(driver.value.form_schema, form.value.config, driver.value.i18n ?? null)
    if (missing.length > 0) {
      notifyWarn('provider.requiredMissing', { fields: missing.join(', ') })
      return
    }
  }
  if (draftErrors(form.value.endpoints).some(e => e !== null) || draftFormError(form.value.endpoints) !== null) {
    notifyWarn('provider.endpointInvalid')
    return
  }
  if (!validProviderCapacity(form.value.config)) {
    notifyWarn('provider.capacityInvalid')
    return
  }
  saving.value = true
  try {
    // UNTRIHEXIUM_V1 令⑧(2026-11-19):PATCH 回传整实例快照 ⇒ 直接写缓存
    // (零详情重取);config 变更可能改容量面 ⇒ 容量仍重取(被改变的最小面)
    const saved = await providerInstancesApi.update(instance.value.id, toUpdateBody(form.value))
    detailHandle.data.value = saved
    notifySuccess('provider.configSaved')
    void capacityHandle.run()
    // 保存成功即回提供商列表(最简 push,不携带 query;列表页无参数依赖)。
    void router.push('/console/providers')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="providerName(instance) || t('provider.title')"
      :subtitle="instance ? (driverName(driver) || instance.driver_name) : undefined"
      :loading="detailHandle.phase.value === 'loading' || driversHandle.phase.value === 'loading'"
      back-to="/console/providers"
    >
      <!-- LANTHANUM D10(TG12):页头挂 DriverIcon(同 ProviderModelsPage 范式,
           DESIGN「凡呈现厂商身份处必挂 DriverIcon」呈现律 V248) -->
      <template #icon>
        <DriverIcon :icon-key="driver?.icon_key" :label="driverName(driver)" size="size-6" />
      </template>
      <!-- COPERNICIUM S02(G1-T1,令⑥):驱动标签徽标详情位(单源 driverTagBadges;
           Badge 档不上品牌色;仅驱动已载入且有标签时渲染) -->
      <template v-if="driver?.tags?.length" #meta>
        <Badge
          v-for="b in driverTagBadges(driver.tags)"
          :key="b.key"
          :variant="b.variant"
          :data-testid="`driver-tag-${b.key}`"
        >{{ b.label }}</Badge>
      </template>
      <!-- BERKELIUM_V1 D9(令⑧ / R-05):返回入口唯一 = PageHeader back-to。
           FERMIUM_V1 D4(令⑤):页头跨面入口(ProviderSurfaceNav)按业主令退役 ——
           三面入口单源 = 提供商卡片「更多」菜单(DESIGN V-PROVIDER-IA 改判)。 -->
    </PageHeader>

    <Card v-if="detailHandle.error.value || (!instance && detailHandle.phase.value !== 'loading')">
      <CardContent class="py-12">
        <Empty>
          <EmptyHeader>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button as-child variant="outline" size="sm">
              <RouterLink to="/console/providers">
                <MorphIcon :icon="ArrowLeft" reducedMotion="user" data-icon="inline-start" />
                {{ t('provider.title') }}
              </RouterLink>
            </Button>
          </EmptyContent>
        </Empty>
      </CardContent>
    </Card>

    <div v-else-if="detailHandle.phase.value === 'loading'">
      <CardSkeleton :rows="6" />
    </div>

    <template v-else>
      <Card>
        <CardContent class="py-4">
          <Skeleton v-if="capacityHandle.phase.value === 'loading'" class="h-8 w-full" />
          <CapacityStatus v-else :capacity="capacityHandle.error.value ? null : capacityHandle.data.value" scope="instance" />
        </CardContent>
      </Card>
      <ProviderConfigForm
        v-if="instance"
        v-model="form"
        mode="edit"
        :driver="driver"
        :slug="instance.slug"
        :uid="instance.id"
        :submitting="saving"
        @submit="save"
        @probe="probeEndpoint"
      />
    </template>
  </div>
</template>
