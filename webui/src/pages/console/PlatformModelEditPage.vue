<script setup lang="ts">
import type { AcceptableValue } from '@/components/ui/select'
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { multiplierPayload, pricePayload, tierMultiplierDefault, tierMultiplierSwitch } from '@/forms/platformModelForm'
import { virtualModelSchema } from '@/forms/schemas'
import { modelTagsApi, routingApi, virtualModelsApi } from '@/api'
import type { ModelTier, PricingMode, VirtualModelDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useZodForm } from '@/composables/useZodForm'
import { t, type MessageKey } from '@/locales'
import { modelTierLabel } from '@/lib/domain/modelTier'
import { MultiSelectCombobox, PriceCell } from '@/lib/components'
import { PageHeader } from '@/lib/components'
import { NumberInput } from '@/lib/components'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import {
  Field,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
} from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { Textarea } from '@/components/ui/textarea'
import { notifyError, notifySuccess } from '@/lib/notify'

// NEXUS_V2 D3(REQ-03):平台模型新增/编辑为独立专属页(对话框退役;ProviderEditPage 范式)
// WO-154 令⑤:旧「分流策略」列已物理退役(现状 = 策略注册表挂靠,NULL = priority_weight),
// 本页只保留策略挂靠选择;列表策略徽标由 `routing_policy_kind` 派生。
/** COBALT_V1 D14(V355):平台模型三档(普通/测试/免费) */
const MODEL_TIERS: ModelTier[] = ['normal', 'test', 'free']
/** 15D D02:按量/按次双计价(per_token 缺省;per_request = 按次单价恒算) */
const PRICING_MODES: PricingMode[] = ['per_token', 'per_request']

const route = useRoute()
const router = useRouter()
const modelId = Number(route.params.id)
const isCreate = route.params.id === undefined

const form = useZodForm(virtualModelSchema)
const submitting = ref(false)
// PRASEODYMIUM_V1 D10(ADR-P1):策略注册表行挂靠(null = 跟随旧列)
const routingPolicyId = ref<number | null>(null)
const policyHandle = useAsyncData(async (signal) => routingApi.policies(signal))
/** 公共标签库候选集(唯一来源;不再从各模型自由文本派生)。 */
const tagHandle = useAsyncData(async (signal) => modelTagsApi.list(signal))
const tagOptions = computed(() =>
  (tagHandle.data.value ?? []).filter(tag => tag.is_active).map(tag => tag.name),
)
const selectedTags = ref<string[]>([])
const vendorKey = ref('')
const inputModalities = ref<string[]>([])
const outputModalities = ref<string[]>([])
const MODALITY_OPTIONS = ['text', 'image', 'audio', 'video', 'pdf']

const detailHandle = useAsyncData(async (signal) => {
  if (isCreate) return null
  return virtualModelsApi.virtualModel(modelId, signal)
})

function fillForm(m: VirtualModelDto) {
  form.reset()
  routingPolicyId.value = m.routing_policy_id ?? null
  form.values.name = m.name
  form.values.description = m.description
  form.values.input_price = m.input_price
  form.values.output_price = m.output_price
  form.values.cache_price = m.cache_price
  form.values.context_window = m.context_window ?? undefined
  form.values.max_output_tokens = m.max_output_tokens ?? undefined
  form.values.pricing_mode = m.pricing_mode
  form.values.price_per_request = m.price_per_request
  // 倍率未给时按档位单源缺省，不能把免费/测试回填成 1×。
  form.values.sale_multiplier = m.sale_multiplier ?? tierMultiplierDefault(m.model_tier)
  form.values.purchase_multiplier = m.purchase_multiplier ?? tierMultiplierDefault(m.model_tier)
  form.values.model_tier = m.model_tier
  form.values.is_active = m.is_active
  form.values.price_sync_locked = m.price_sync_locked ?? false
  selectedTags.value = m.tags ?? []
  vendorKey.value = m.vendor_key ?? ''
  inputModalities.value = m.input_modalities ?? []
  outputModalities.value = m.output_modalities ?? []
  form.values.metadata_sync_locked = m.metadata_sync_locked ?? false
}

// 创建态缺省;编辑态回填单次(loadedOnce 后 data 到位即填)
if (isCreate) {
  form.values.input_price = 0
  form.values.output_price = 0
  form.values.cache_price = 0
  form.values.pricing_mode = 'per_token'
  form.values.price_per_request = 0
  form.values.model_tier = 'normal'
  form.values.sale_multiplier = tierMultiplierDefault(form.values.model_tier)
  form.values.purchase_multiplier = tierMultiplierDefault(form.values.model_tier)
  form.values.is_active = true
  form.values.price_sync_locked = false
  selectedTags.value = []
  vendorKey.value = ''
  inputModalities.value = []
  outputModalities.value = []
  form.values.metadata_sync_locked = false
}
watch(detailHandle.data, (m) => {
  if (m) fillForm(m)
}, { immediate: true })

/** 15D D02:per_request 模式显示按次价;per_token 显示三价(两者互斥呈现) */
const isPerRequest = computed(() => form.values.pricing_mode === 'per_request')

/** ROENTGENIUM TG07:倍率空值语义 = 档位缺省(normal 1× / free·test 0×;
 *  单源 = `platformModelForm.tierMultiplierDefault`)。有效价预览 = 基准价 × 倍率
 *  (与后端 quote 同式,仅呈现)。 */
const saleMultiplier = computed(
  () => form.values.sale_multiplier ?? tierMultiplierDefault(form.values.model_tier),
)
const purchaseMultiplier = computed(
  () => form.values.purchase_multiplier ?? tierMultiplierDefault(form.values.model_tier),
)
/** 免费档:售出/收购倍率锁定 0(最终价由倍率实现;输入禁用 + 提示)。 */
const isFreeTier = computed(() => form.values.model_tier === 'free')
/** 切档联动(用户驱动,程序化回填不触发;纯函数单源 = platformModelForm)。 */
function onTierSwitch(prev: ModelTier, next: ModelTier): void {
  const next1 = tierMultiplierSwitch(
    prev,
    next,
    form.values.sale_multiplier,
    form.values.purchase_multiplier,
  )
  form.values.sale_multiplier = next1.sale
  form.values.purchase_multiplier = next1.purchase
}
const effectivePreview = computed(() => {
  const base = isPerRequest.value
    ? { input: 0, output: 0, cache: 0, perRequest: form.values.price_per_request ?? 0 }
    : {
        input: form.values.input_price ?? 0,
        output: form.values.output_price ?? 0,
        cache: form.values.cache_price ?? 0,
        perRequest: 0,
      }
  const mul = (v: number, m: number) => Math.round(v * m * 1e6) / 1e6
  return {
    sale: mul(base.input, saleMultiplier.value),
    saleOutput: mul(base.output, saleMultiplier.value),
    saleCache: mul(base.cache, saleMultiplier.value),
    salePerRequest: mul(base.perRequest, saleMultiplier.value),
    purchase: mul(base.input, purchaseMultiplier.value),
    purchaseOutput: mul(base.output, purchaseMultiplier.value),
    purchaseCache: mul(base.cache, purchaseMultiplier.value),
    purchasePerRequest: mul(base.perRequest, purchaseMultiplier.value),
  }
})
/** 平台毛利率(按主价口径;分母为应付,0 应付 ⇒ 0)。 */
const marginPercent = computed(() => {
  const payable = isPerRequest.value ? effectivePreview.value.salePerRequest : effectivePreview.value.sale
  const cost = isPerRequest.value ? effectivePreview.value.purchasePerRequest : effectivePreview.value.purchase
  return payable > 0 ? ((payable - cost) / payable) * 100 : 0
})

function tierLabel(tier: ModelTier): string {
  return modelTierLabel(tier)
}

function strategyLabel(s: string): string {
  return t(`strategy.${s}` as MessageKey)
}

function pricingModeLabel(mode: PricingMode): string {
  return mode === 'per_token'
    ? t('virtualModels.pricingMode_per_token')
    : t('virtualModels.pricingMode_per_request')
}

async function submit() {
  const result = form.validate()
  if (!result.ok) return
  // ZENITH D2:表单整体拦截仅 toast(VERTEX_V1 D1:模态闭集校验随能力域退役)
  submitting.value = true
  try {
    const body = {
      name: form.values.name ?? '',
      description: form.values.description ?? '',
      input_price: pricePayload(form.values.input_price),
      output_price: pricePayload(form.values.output_price),
      cache_price: pricePayload(form.values.cache_price),
      ...(form.values.context_window !== undefined ? { context_window: form.values.context_window } : {}),
      ...(form.values.max_output_tokens !== undefined ? { max_output_tokens: form.values.max_output_tokens } : {}),
      pricing_mode: form.values.pricing_mode ?? 'per_token',
      price_per_request: pricePayload(form.values.price_per_request),
      // LAWRENCIUM_V1 D5(令⑧):双倍率(1.0 = 1×;收购 ≤ 出售由服务端 400 兜底)。
      // ROENTGENIUM TG07:空值语义分档(normal 1 / free·test 0),免费档倍率锁定 0。
      sale_multiplier: multiplierPayload(form.values.sale_multiplier, form.values.model_tier ?? 'normal'),
      purchase_multiplier: multiplierPayload(form.values.purchase_multiplier, form.values.model_tier ?? 'normal'),
      model_tier: form.values.model_tier ?? 'normal',
      is_active: form.values.is_active!,
      // YTTERBIUM_V1 D5(令⑤):同步锁 —— 置位后「同步价格」不覆写本行三价
      price_sync_locked: form.values.price_sync_locked ?? false,
      // 公共标签库多选(后端校验标签必须 ∈ 启用库项)
      tags: selectedTags.value,
      // 显式厂商键(空 = 后端按名派生;空串不发送,避免把「未改」当「清空」)
      ...(vendorKey.value.trim() ? { vendor_key: vendorKey.value.trim() } : {}),
      input_modalities: inputModalities.value,
      output_modalities: outputModalities.value,
      // WO-164 令④:元数据同步锁(置位后目录同步跳过上下文/模态)
      metadata_sync_locked: form.values.metadata_sync_locked ?? false,
    }
    if (isCreate)
      await virtualModelsApi.createVirtualModel(body)
    else
      await virtualModelsApi.updateVirtualModel(modelId, body)
    // PRASEODYMIUM_V1 D10:策略挂靠随保存提交(null = 解绑回旧列)
    if (!isCreate)
      await routingApi.setVmPolicy(modelId, routingPolicyId.value)
    notifySuccess(isCreate ? 'common.createSuccess' : 'common.updateSuccess')
    void router.push('/console/models/platform')
  }
  catch (e) {
    // ZENITH D2:失败仅 toast,页面保持(输入不丢失)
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
      :title="isCreate ? t('virtualModels.editPageCreateTitle') : t('virtualModels.editPageEditTitle')"
      :back-to="'/console/models/platform'"
      :back-label="t('virtualModels.backToList')"
      :loading="!isCreate && detailHandle.loading.value"
    />

    <!-- 骨架仅首载(编辑态) -->
    <div
      v-if="!isCreate && detailHandle.phase.value === 'loading'"
      class="flex flex-col gap-4"
    >
      <Skeleton class="h-40" />
      <Skeleton class="h-40" />
    </div>

    <!-- ZENITH D2:只读加载失败 → 中性错误空态(UNTRITRIUM 批2 令⑦:禁重试钮;错误细节不上页面) -->
    <Card v-else-if="!isCreate && detailHandle.data.value === null">
      <CardContent class="text-muted-foreground flex flex-col items-center gap-3 py-10 text-sm">
        <span>{{ t('common.loadingError') }}</span>
      </CardContent>
    </Card>

    <Card v-else>
      <CardContent class="pt-6">
        <form
          novalidate
          class="flex flex-col gap-6"
          @submit.prevent="submit"
        >
          <FieldGroup>
            <!-- ① 基本信息 -->
            <section class="flex flex-col gap-4">
              <h4 class="text-sm font-medium">
                {{ t('virtualModels.sectionBasic') }}
              </h4>
              <Field :data-invalid="!!form.errors.name">
                <FieldLabel for="vm-name" required>{{ t('virtualModels.fieldName') }}</FieldLabel>
                <Input
                  id="vm-name"
                  v-model="form.values.name"
                  :aria-invalid="!!form.errors.name"
                  @input="form.change('name')"
                  @blur="form.touch('name')"
                />
                <FieldError v-if="form.showError('name')" :errors="[form.errorMessage('name')]" />
</Field>
              <Field>
                <FieldLabel for="vm-description">{{ t('virtualModels.fieldDescription') }}</FieldLabel>
                <Textarea
                  id="vm-description"
                  :model-value="form.values.description"
                  :placeholder="t('virtualModels.descriptionPlaceholder')"
                  @update:model-value="(v: AcceptableValue) => (form.values.description = String(v))"
                />
              </Field>
              <Field>
                <FieldLabel for="vm-context-window">{{ t('virtualModels.fieldContextWindow') }}</FieldLabel>
                <NumberInput
                  id="vm-context-window"
                  :model-value="form.values.context_window"
                  :min="1"
                  @update:model-value="(v: number | undefined) => { form.values.context_window = v; form.change('context_window') }"
                  @blur="form.touch('context_window')"
                />              </Field>
              <Field>
                <FieldLabel for="vm-max-output">{{ t('virtualModels.fieldMaxOutputTokens') }}</FieldLabel>
                <NumberInput
                  id="vm-max-output"
                  :model-value="form.values.max_output_tokens"
                  :min="1"
                  @update:model-value="(v: number | undefined) => { form.values.max_output_tokens = v; form.change('max_output_tokens') }"
                  @blur="form.touch('max_output_tokens')"
                />
              </Field>
              <Field>
                <FieldLabel for="vm-vendor">{{ t('virtualModels.fieldVendor') }}</FieldLabel>
                <Input
                  id="vm-vendor"
                  v-model="vendorKey"
                  :placeholder="t('virtualModels.vendorPlaceholder')"
                />
              </Field>
              <Field>
                <FieldLabel for="vm-input-modalities">{{ t('virtualModels.fieldInputModalities') }}</FieldLabel>
                <MultiSelectCombobox
                  id="vm-input-modalities"
                  v-model="inputModalities"
                  :options="MODALITY_OPTIONS"
                  :label="t('virtualModels.fieldInputModalities')"
                  :show-icons="false"
                />
              </Field>
              <Field>
                <FieldLabel for="vm-output-modalities">{{ t('virtualModels.fieldOutputModalities') }}</FieldLabel>
                <MultiSelectCombobox
                  id="vm-output-modalities"
                  v-model="outputModalities"
                  :options="MODALITY_OPTIONS"
                  :label="t('virtualModels.fieldOutputModalities')"
                  :show-icons="false"
                />
              </Field>
              <Field>
                <FieldLabel for="vm-tags">{{ t('virtualModels.fieldTags') }}</FieldLabel>
                <MultiSelectCombobox
                  id="vm-tags"
                  v-model="selectedTags"
                  :options="tagOptions"
                  :label="t('virtualModels.fieldTags')"
                  :show-icons="false"
                />
              </Field>
              <!-- PRASEODYMIUM_V1 D10(ADR-P1):策略注册表行挂靠(可空 = 缺省 priority_weight) -->
              <Field v-if="!isCreate">
                <FieldLabel for="vm-policy">{{ t('virtualModels.fieldPolicy') }}</FieldLabel>
                <Select
                  :model-value="routingPolicyId === null ? 'legacy' : String(routingPolicyId)"
                  @update:model-value="(v: AcceptableValue) => { routingPolicyId = v === 'legacy' ? null : Number(v) }"
                >
                  <SelectTrigger
                    id="vm-policy"
                    class="w-full"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="legacy">
                      {{ t('virtualModels.policyLegacy') }}
                    </SelectItem>
                    <SelectItem
                      v-for="p in policyHandle.data.value ?? []"
                      :key="p.id"
                      :value="String(p.id)"
                      :disabled="!p.is_active"
                    >
                      {{ p.name }}（{{ strategyLabel(p.kind) }}）
                    </SelectItem>
                  </SelectContent>
                </Select>
              </Field>
            </section>
            <!-- ② 计价(三价单行横排;窄屏单列) -->
            <section class="flex flex-col gap-3">
              <h4 class="text-sm font-medium">
                {{ t('virtualModels.sectionPricing') }}
              </h4>
              <div class="grid grid-cols-1 gap-4 sm:grid-cols-3">
                <Field :data-invalid="!!form.errors.input_price">
                  <FieldLabel for="vm-input-price">{{ t('virtualModels.fieldInputPrice') }}</FieldLabel>
                  <NumberInput
                    id="vm-input-price"
                    :model-value="form.values.input_price"
                    :min="0"
                    :step="0.0001"
                    :aria-invalid="!!form.errors.input_price"
                    @update:model-value="(v: number | undefined) => { form.values.input_price = v; form.change('input_price') }"
                    @blur="form.touch('input_price')"
                  />
                  <FieldError v-if="form.showError('input_price')" :errors="[form.errorMessage('input_price')]" />
                  <FieldDescription>{{ t('virtualModels.priceUnitPer1m') }}</FieldDescription>
                </Field>
                <Field :data-invalid="!!form.errors.output_price">
                  <FieldLabel for="vm-output-price">{{ t('virtualModels.fieldOutputPrice') }}</FieldLabel>
                  <NumberInput
                    id="vm-output-price"
                    :model-value="form.values.output_price"
                    :min="0"
                    :step="0.0001"
                    :aria-invalid="!!form.errors.output_price"
                    @update:model-value="(v: number | undefined) => { form.values.output_price = v; form.change('output_price') }"
                    @blur="form.touch('output_price')"
                  />
                  <FieldError v-if="form.showError('output_price')" :errors="[form.errorMessage('output_price')]" />
                  <FieldDescription>{{ t('virtualModels.priceUnitPer1m') }}</FieldDescription>
                </Field>
                <Field :data-invalid="!!form.errors.cache_price">
                  <FieldLabel for="vm-cache-price">{{ t('virtualModels.fieldCachePrice') }}</FieldLabel>
                  <NumberInput
                    id="vm-cache-price"
                    :model-value="form.values.cache_price"
                    :min="0"
                    :step="0.0001"
                    :aria-invalid="!!form.errors.cache_price"
                    @update:model-value="(v: number | undefined) => { form.values.cache_price = v; form.change('cache_price') }"
                    @blur="form.touch('cache_price')"
                  />
                  <FieldError v-if="form.showError('cache_price')" :errors="[form.errorMessage('cache_price')]" />
                  <FieldDescription>{{ t('virtualModels.priceUnitPer1m') }}</FieldDescription>
                </Field>
              </div>
              <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <Field>
                  <!-- 15D D02:计价模式(per_token 按量/ per_request 按次) -->
                  <FieldLabel
                    for="vm-pricing-mode"
                    required
                  >{{ t('virtualModels.fieldPricingMode') }}</FieldLabel>
                  <Select
                    :model-value="form.values.pricing_mode"
                    @update:model-value="(v: AcceptableValue) => { form.values.pricing_mode = String(v) as PricingMode; form.change('pricing_mode') }"
                  >
                    <SelectTrigger
                      id="vm-pricing-mode"
                      class="w-full"
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem
                        v-for="mode in PRICING_MODES"
                        :key="mode"
                        :value="mode"
                      >
                        {{ pricingModeLabel(mode) }}
                      </SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
                <Field
                  v-if="isPerRequest"
                  :data-invalid="!!form.errors.price_per_request"
                >
                  <FieldLabel for="vm-price-per-request">{{ t('virtualModels.fieldPricePerRequest') }}</FieldLabel>
                  <NumberInput
                    id="vm-price-per-request"
                    :model-value="form.values.price_per_request"
                    :min="0"
                    :step="0.0001"
                    :aria-invalid="!!form.errors.price_per_request"
                    @update:model-value="(v: number | undefined) => { form.values.price_per_request = v; form.change('price_per_request') }"
                    @blur="form.touch('price_per_request')"
                  />
                  <FieldError v-if="form.showError('price_per_request')" :errors="[form.errorMessage('price_per_request')]" />
                  <FieldDescription>{{ t('virtualModels.priceUnitPerRequest') }}</FieldDescription>
                </Field>
              </div>
              <!-- LAWRENCIUM_V1 D5(令⑧):收购/出售双倍率 —— 有效价 = 基准价 × 倍率;
                   收购 ≤ 出售由服务端 400 兜底(DB CHECK 同尺)。 -->
              <div class="flex flex-col gap-3">
                <div class="flex items-baseline justify-between gap-2">
                  <h5 class="text-sm font-medium">
                    {{ t('virtualModels.sectionMultipliers') }}
                  </h5>
                </div>
                <p
                  v-if="isFreeTier"
                  class="text-xs text-warning-foreground"
                  data-testid="free-multiplier-locked"
                >
                  {{ t('virtualModels.multiplierFreeLocked') }}
                </p>
                <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                  <Field :data-invalid="!!form.errors.sale_multiplier">
                    <FieldLabel for="vm-sale-multiplier">{{ t('virtualModels.fieldSaleMultiplier') }}</FieldLabel>
                    <NumberInput
                      id="vm-sale-multiplier"
                      :model-value="form.values.sale_multiplier"
                      :min="0"
                      :step="0.01"
                      :disabled="isFreeTier"
                      :aria-invalid="!!form.errors.sale_multiplier"
                      @update:model-value="(v: number | undefined) => { form.values.sale_multiplier = v; form.change('sale_multiplier') }"
                      @blur="form.touch('sale_multiplier')"
                    />
                    <FieldError v-if="form.showError('sale_multiplier')" :errors="[form.errorMessage('sale_multiplier')]" />
                    <FieldDescription>{{ t('virtualModels.multiplierUnit') }}</FieldDescription>
                  </Field>
                  <Field :data-invalid="!!form.errors.purchase_multiplier">
                    <FieldLabel for="vm-purchase-multiplier">{{ t('virtualModels.fieldPurchaseMultiplier') }}</FieldLabel>
                    <NumberInput
                      id="vm-purchase-multiplier"
                      :model-value="form.values.purchase_multiplier"
                      :min="0"
                      :step="0.01"
                      :disabled="isFreeTier"
                      :aria-invalid="!!form.errors.purchase_multiplier"
                      @update:model-value="(v: number | undefined) => { form.values.purchase_multiplier = v; form.change('purchase_multiplier') }"
                      @blur="form.touch('purchase_multiplier')"
                    />
                    <FieldError v-if="form.showError('purchase_multiplier')" :errors="[form.errorMessage('purchase_multiplier')]" />
                    <FieldDescription>{{ t('virtualModels.multiplierUnit') }}</FieldDescription>
                  </Field>
                </div>
                <div
                  class="rounded-md border bg-muted p-3 text-xs text-foreground"
                  data-testid="price-book-preview"
                >
                  <div v-for="side in ['sale', 'purchase'] as const" :key="side" class="flex items-center justify-between gap-3" :data-testid="`price-preview-${side}`">
                    <span>{{ t(side === 'sale' ? 'virtualModels.effectiveSale' : 'virtualModels.effectivePurchase') }}</span>
                    <PriceCell
                      :input="side === 'sale' ? effectivePreview.sale : effectivePreview.purchase"
                      :output="side === 'sale' ? effectivePreview.saleOutput : effectivePreview.purchaseOutput"
                      :cache="side === 'sale' ? effectivePreview.saleCache : effectivePreview.purchaseCache"
                      :base-input="form.values.input_price ?? 0"
                      :base-output="form.values.output_price ?? 0"
                      :base-cache="form.values.cache_price ?? 0"
                      :mode="form.values.pricing_mode"
                      :per-request="side === 'sale' ? effectivePreview.salePerRequest : effectivePreview.purchasePerRequest"
                      :base-per-request="form.values.price_per_request ?? 0"
                    />
                  </div>
                  <span>{{ t('virtualModels.platformMargin') }} {{ marginPercent.toFixed(2) }}%</span>
                </div>
              </div>
              <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <Field>
                  <!-- PROMETHIUM_V1 D8(令⑫):类型 = 必选,默认「普通」 -->
                  <FieldLabel
                    for="vm-tier"
                    required
                  >{{ t('virtualModels.fieldTier') }}</FieldLabel>
                  <Select
                    :model-value="form.values.model_tier"
                    @update:model-value="(v: AcceptableValue) => { const prev = form.values.model_tier as ModelTier; form.values.model_tier = String(v) as ModelTier; form.change('model_tier'); onTierSwitch(prev, form.values.model_tier) }"
                  >
                    <SelectTrigger
                      id="vm-tier"
                      class="w-full"
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem
                        v-for="tier in MODEL_TIERS"
                        :key="tier"
                        :value="tier"
                      >
                        {{ tierLabel(tier) }}
                      </SelectItem>
                    </SelectContent>
                  </Select>                </Field>
              </div>
              <!-- LAWRENCIUM D6 + ROENTGENIUM TG07:类型 = payer 选择器(不影响价格设置;
                   免费/测试最终价由售出倍率实现,缺省 0) -->
              <!-- TERBIUM_V1 D4(令⑬):启停开关归「状态」组末尾(分组原则 = 身份 → 描述 →
                   规格/策略 → 计费/价格 → 状态;旧形态夹在策略与计价之间 = 跨表单序不齐) -->
              <Field orientation="horizontal">
                <Switch
                  id="vm-active"
                  :model-value="form.values.is_active"
                  @update:model-value="(val: boolean) => (form.values.is_active = val)"
                />
                <FieldLabel for="vm-active">{{ t('virtualModels.fieldActive') }}</FieldLabel>
              </Field>
              <!-- YTTERBIUM_V1 D5(业主令⑤「同步可管理」):同步锁入口暴露 —— 置位后
                   「同步价格」跳过本行三价(COBALT_V1 D12 语义不变,原缺 UI 出口) -->
              <Field orientation="horizontal">
                <Switch
                  id="vm-price-sync-locked"
                  :model-value="form.values.price_sync_locked"
                  @update:model-value="(val: boolean) => (form.values.price_sync_locked = val)"
                />
                <FieldLabel for="vm-price-sync-locked">
                  {{ t('virtualModels.fieldPriceSyncLocked') }}
                </FieldLabel>
                <FieldDescription>
                </FieldDescription>
              </Field>
              <!-- WO-164 令④:元数据同步锁 -->
              <Field orientation="horizontal">
                <Switch
                  id="vm-metadata-sync-locked"
                  :model-value="form.values.metadata_sync_locked"
                  @update:model-value="(val: boolean) => (form.values.metadata_sync_locked = val)"
                />
                <FieldLabel for="vm-metadata-sync-locked">
                  {{ t('virtualModels.fieldMetadataSyncLocked') }}
                </FieldLabel>
                <FieldDescription>
                </FieldDescription>
              </Field>
            </section>
          </FieldGroup>
          <!-- SUMMIT D4:footer 右侧 CTA(保存成功 → 返回列表;失败保持本页) -->
          <div class="flex items-center justify-end gap-3 border-t pt-4">
            <Button
              type="button"
              variant="outline"
              @click="router.push('/console/models/platform')"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              :disabled="submitting"
            >
              {{ isCreate ? t('common.create') : t('common.save') }}
            </Button>
          </div>
        </form>
      </CardContent>
    </Card>
  </div>
</template>
