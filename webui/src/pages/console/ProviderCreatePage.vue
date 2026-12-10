<script setup lang="ts">
/**
 * ACTINIUM_V1 D7:新建提供商(第八十八次业主令①④ + V66「一次导航」)。
 *
 * 两态,**状态住 URL**(不是内存):
 *  * `/console/providers/new`               → 驱动卡片网格(`DriverCard` 整卡可点);
 *  * `/console/providers/new?driver=<name>` → 配置编辑界面
 *    (与「编辑已创建提供商」共用 `ProviderConfigForm`,逐节点一致)。
 *
 * 返回入口**恰一枚**(`PageHeader onBack`):配置态回驱动选择(= 清 `?driver=`),
 * 选择态回提供商列表(走同一枚按钮的 `backTo` 语义之外的分支,见模板)。
 * 旧形态两枚返回 + 卡内「选择此驱动」按钮已物理删除(令①④)。
 */
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { ProviderDriver } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import type { ProviderFormState } from '@/lib/providerForm'
import { initialFormState, toCreateBody, validProviderCapacity } from '@/lib/providerForm'
import { draftErrors, draftFormError } from '@/lib/domain/endpointDraft'
import { driverName, missingRequiredFields } from '@/lib/domain/driverLabels'
import { CardSkeleton, DriverCard, PageHeader, ProviderConfigForm } from '@/lib/components'
import { notifyError, notifySuccess, notifyWarn } from '@/lib/notify'
import { Card, CardContent } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
const route = useRoute()
const router = useRouter()

const driversHandle = useAsyncData(() => providerInstancesApi.drivers(), { staleTime: Infinity, gcTime: Infinity })
const drivers = computed<ProviderDriver[]>(() => driversHandle.data.value ?? [])

/** 选择态来源 = URL 查询参数(可深链、刷新保留、后退回选择面)。 */
const driverParam = computed(() => {
  const raw = route.query.driver
  return typeof raw === 'string' ? raw : ''
})
const selected = computed<ProviderDriver | null>(
  () => drivers.value.find(d => d.name === driverParam.value) ?? null,
)

const form = ref<ProviderFormState>(initialFormState(null))
const submitting = ref(false)

/**
 * 驱动切换(含深链首帧)⇒ 重新按**声明**派生初值(零策略字面量)。
 * 只在**驱动身份变化**时重置:驱动清单重取(`run()`)不得把用户已填内容冲掉
 * (旧形态 watch 数据源 = 每次 refetch 都重置 = 「点了重试,配置全没了」)。
 */
watch(driverParam, () => {
  form.value = initialFormState(selected.value)
}, { immediate: true })
watch(selected, (driver, prev) => {
  if (!driver || driver.name === prev?.name) return
  form.value = initialFormState(driver)
})

function backToDriverList() {
  void router.replace({ path: '/console/providers/new' })
}

async function submit() {
  const driver = selected.value
  if (!driver || !form.value.name.trim()) return
  if (!form.value.id.trim()) {
    notifyWarn('provider.instanceIdRequired')
    return
  }
  const missing = missingRequiredFields(driver.form_schema, form.value.config, driver.i18n ?? null)
  if (missing.length > 0) {
    notifyWarn('provider.requiredMissing', { fields: missing.join(', ') })
    return
  }
  if (draftErrors(form.value.endpoints).some(e => e !== null) || draftFormError(form.value.endpoints) !== null) {
    notifyWarn('provider.endpointInvalid')
    return
  }
  if (!validProviderCapacity(form.value.config)) {
    notifyWarn('provider.capacityInvalid')
    return
  }
  submitting.value = true
  try {
    const created = await providerInstancesApi.create(toCreateBody(driver.name, form.value))
    notifySuccess('common.createSuccess')
    // LAWRENCIUM_V1 D3(令⑥):创建成功回实例列表(高亮新卡),不再跳详情/凭证页
    await router.push({ path: '/console/providers', query: { created: String(created.id) } })
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="selected ? t('provider.create') : t('provider.chooseDriver')"
      :subtitle="selected ? driverName(selected) : t('provider.createSubtitle')"
      :back-to="selected ? undefined : '/console/providers'"
      :on-back="selected ? backToDriverList : undefined"
    />

    <div v-if="driversHandle.phase.value === 'loading'" class="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
      <CardSkeleton v-for="i in 6" :key="i" :rows="2" />
    </div>

    <Card v-else-if="drivers.length === 0">
      <CardContent class="py-12">
        <Empty>
          <EmptyHeader>
            <EmptyTitle>{{ t('provider.noDrivers') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
          </EmptyContent>
        </Empty>
      </CardContent>
    </Card>

    <!-- ① 驱动选择:整卡即链接(令①) -->
    <div v-else-if="!selected" class="grid gap-4 sm:grid-cols-2 xl:grid-cols-3" data-testid="driver-grid">
      <DriverCard v-for="d in drivers" :key="d.name" :driver="d" />
    </div>

    <!-- ② 配置编辑:与编辑态**同一件**(令③) -->
    <template v-else>
      <ProviderConfigForm
        v-model="form"
        mode="create"
        :driver="selected"
        :submitting="submitting"
        @submit="submit"
      />
    </template>
  </div>
</template>
