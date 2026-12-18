<script setup lang="ts">
/**
 * 添加凭证(2026-12-15 令⑤):独立创建页,不再使用对话框。
 *
 * 结构与提供商创建页同构:PageHeader(返回 /credentials)→ 提供商/备注/可见性卡
 * → 凭证材料卡(授权主位 + 手贴兜底 + 驱动声明字段)→ 提交。提交成功回列表。
 * `?instance=<id>` 由列表筛选上下文预选实例。
 */
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { providerInstancesApi } from '@/api'
import type { ProviderInstanceUserView } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { newIdempotencyKey } from '@/lib/idempotency'
import { providerName } from '@/lib/domain/driverLabels'
import {
  credentialAcquisitionLabel,
  credentialAcquisitionVisual,
} from '@/lib/domain/credentialAcquisition'
import { DriverConfigForm, DriverIcon, DriverWebsiteLink, PageHeader, PasswordInput, UpstreamOAuthFlowPanel } from '@/lib/components'
import { notifyError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyContent, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Textarea } from '@/components/ui/textarea'
import { MorphIcon } from 'morphicons/vue'
import { KeyRound } from 'lucide'

const route = useRoute()
const router = useRouter()
const instancesHandle = useAsyncData(() => providerInstancesApi.userInstances(), {
  queryKey: ['radium-user-providers'],
})
const instances = computed<ProviderInstanceUserView[]>(() => instancesHandle.data.value ?? [])

const requestedInstance = computed(() => {
  const value = route.query.instance
  return typeof value === 'string' ? value : ''
})

const form = ref({
  instance_id: '',
  label: '',
  api_key: '',
  visibility: 'public' as 'public' | 'private',
})
const fields = ref<Record<string, unknown>>({})
const selectedPasteKind = ref('')
const submitting = ref(false)

const selectedInstance = computed(() => instances.value.find(i => String(i.id) === form.value.instance_id))
const oauthProviders = computed(() => selectedInstance.value?.oauth ?? null)
const flows = computed<string[]>(() => oauthProviders.value?.flows ?? [])
const pasteKinds = computed(() =>
  (selectedInstance.value?.credential_acquisition_detail ?? []).filter(a => a.paste).map(a => a.kind),
)
const formUsable = computed(() =>
  !!selectedInstance.value && selectedInstance.value.is_active !== false,
)
/** 驱动已链接但既无 OAuth 流也无手贴面:必须显式诊断,不能静默空白。 */
const noCredentialMethod = computed(() =>
  formUsable.value && flows.value.length === 0 && pasteKinds.value.length === 0,
)
const captchaGated = computed(() =>
  (selectedInstance.value?.credential_acquisition_detail ?? []).some(a => a.kind === 'captcha_gated'),
)
const credentialFields = computed(() => selectedInstance.value?.credential_schema ?? [])

watch(instances, (list) => {
  if (form.value.instance_id || list.length === 0) return
  const preferred = list.find(i => String(i.id) === requestedInstance.value) ?? list[0]
  form.value.instance_id = preferred ? String(preferred.id) : ''
  selectedPasteKind.value =
    (preferred?.credential_acquisition_detail ?? []).filter(a => a.paste)[0]?.kind ?? ''
}, { immediate: true })

watch(() => form.value.instance_id, () => {
  selectedPasteKind.value = pasteKinds.value[0] ?? ''
  fields.value = {}
})

async function submitPaste(): Promise<void> {
  const kind = selectedPasteKind.value || pasteKinds.value[0] || ''
  if (!form.value.instance_id || !kind || submitting.value) return
  const isCookie = kind === 'cookie'
  if (isCookie ? form.value.api_key.length === 0 : !form.value.api_key.trim()) return
  submitting.value = true
  try {
    await providerInstancesApi.submitCredential(
      form.value.instance_id,
      {
        label: form.value.label.trim() || undefined,
        api_key: isCookie ? form.value.api_key : form.value.api_key.trim(),
        auth_method: kind,
        fields: Object.keys(fields.value).length > 0 ? fields.value : undefined,
        visibility: form.value.visibility,
      },
      newIdempotencyKey(),
    )
    notifySuccess('common.createSuccess')
    await router.push('/credentials')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    submitting.value = false
  }
}

async function onOAuthCreated(): Promise<void> {
  await router.push('/credentials')
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('provider.addCredential')"
      :subtitle="t('provider.addCredentialSubtitle')"
      back-to="/credentials"
    />

    <Empty v-if="instancesHandle.phase.value === 'error'" class="py-10">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="KeyRound" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
      </EmptyHeader>
      <EmptyContent>
        <Button variant="ghost" size="sm" @click="instancesHandle.run">
          {{ t('common.retry') }}
        </Button>
      </EmptyContent>
    </Empty>

    <Empty v-else-if="instancesHandle.phase.value === 'empty'" class="py-10">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="KeyRound" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t('provider.myCredentialsEmpty') }}</EmptyTitle>
      </EmptyHeader>
    </Empty>

    <template v-else>
      <Card>
        <CardHeader>
          <CardTitle>{{ t('provider.credentialTarget') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <Field>
              <FieldLabel for="pc-provider">{{ t('provider.providerFilter') }}</FieldLabel>
              <Select
                :model-value="form.instance_id"
                @update:model-value="(v: unknown) => { form.instance_id = String(v) }"
              >
                <SelectTrigger id="pc-provider" class="w-full">
                  <SelectValue :placeholder="t('provider.selectProvider')" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem
                    v-for="i in instances"
                    :key="i.id"
                    :value="i.id"
                  >
                    <span class="inline-flex items-center gap-2">
                      <DriverIcon
                        :icon-key="i.icon_key ?? null"
                        :label="providerName(i)"
                        size="size-4"
                      />
                      {{ providerName(i) }}
                      <Badge
                        v-if="i.is_active === false"
                        variant="secondary"
                        class="text-muted-foreground"
                      >
                        {{ t('status.inactive') }}
                      </Badge>
                    </span>
                  </SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel for="pc-label">{{ t('provider.label') }}</FieldLabel>
              <Input
                id="pc-label"
                v-model="form.label"
                maxlength="128"
                :placeholder="t('provider.labelPlaceholder')"
              />
            </Field>
            <Field>
              <FieldLabel for="pc-visibility">{{ t('provider.visibility') }}</FieldLabel>
              <Select v-model="form.visibility">
                <SelectTrigger id="pc-visibility" :aria-label="t('provider.visibility')">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="public">{{ t('provider.visibilityPublic') }}</SelectItem>
                  <SelectItem value="private">{{ t('provider.visibilityPrivate') }}</SelectItem>
                </SelectContent>
              </Select>
            </Field>
          </FieldGroup>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{{ t('provider.credentialMaterial') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <p
            v-if="selectedInstance && selectedInstance.is_active === false"
            class="text-sm text-muted-foreground"
            data-testid="credential-instance-stopped"
          >
            {{ t('provider.instanceStopped') }}
          </p>
          <template v-else-if="formUsable">
            <Alert v-if="noCredentialMethod" variant="destructive" data-testid="credential-method-missing">
              <AlertDescription>
                {{ t('provider.credentialMethodMissing', { driver: selectedInstance?.driver_name ?? '' }) }}
              </AlertDescription>
            </Alert>
            <div v-if="flows.length > 0 || pasteKinds.length > 0" class="mb-4">
              <DriverWebsiteLink :website="selectedInstance?.website ?? null" />
            </div>
            <UpstreamOAuthFlowPanel
              v-if="flows.length > 0"
              :instance-uid="form.instance_id"
              :oauth="oauthProviders"
              :captcha-gated="captchaGated"
              :label="form.label"
              :active="true"
              @created="onOAuthCreated"
            />
            <form v-if="pasteKinds.length > 0" class="mt-4" @submit.prevent="submitPaste">
              <FieldGroup>
                <Field v-if="pasteKinds.length > 1">
                  <FieldLabel for="pc-kind">{{ t('provider.submissionType') }}</FieldLabel>
                  <Select v-model="selectedPasteKind">
                    <SelectTrigger id="pc-kind" class="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem v-for="k in pasteKinds" :key="k" :value="k">
                        <span class="inline-flex items-center gap-2">
                          <MorphIcon :icon="credentialAcquisitionVisual(k)?.icon" reducedMotion="user" class="size-4" />
                          {{ credentialAcquisitionLabel(k) }}
                        </span>
                      </SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
                <Field v-if="selectedPasteKind === 'cookie'">
                  <FieldLabel for="pc-cookie" required>{{ t('provider.cookie') }}</FieldLabel>
                  <Textarea
                    id="pc-cookie"
                    v-model="form.api_key"
                    rows="4"
                    autocomplete="off"
                    data-testid="credential-cookie-input"
                  />
                </Field>
                <Field v-else>
                  <FieldLabel for="pc-key" required>
                    {{ credentialAcquisitionLabel(selectedPasteKind) }}
                  </FieldLabel>
                  <PasswordInput id="pc-key" v-model="form.api_key" autocomplete="off" />
                </Field>
                <DriverConfigForm
                  v-if="credentialFields.length > 0"
                  :fields="credentialFields"
                  :model-value="fields"
                  :i18n-raw="selectedInstance?.driver_i18n ?? null"
                  :disabled="submitting"
                  @update:model-value="(v: Record<string, unknown>) => (fields = v)"
                />
                <div>
                  <Button type="submit" :disabled="submitting" data-testid="credential-submit">
                    {{ t('provider.submitCredential') }}
                  </Button>
                </div>
              </FieldGroup>
            </form>
          </template>
        </CardContent>
      </Card>
    </template>
  </div>
</template>
