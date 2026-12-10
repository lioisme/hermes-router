<script setup lang="ts">
/**
 * ACTINIUM_V1 D5:提供商**配置编辑界面唯一实现**(第八十八次业主令③④)。
 *
 * 业主两条硬要求的落点:
 *  ③「添加提供商实例的编辑配置界面和编辑配置已经创建好的编辑配置界面是同一个
 *     配置编辑界面且要求一模一样,禁止是两种实现、两个形态」——
 *     卡壳、字段序、接入点池、驱动声明区、高级兜底、提交位**全部住本件**;
 *     新建态与编辑态的差异只有三处(且都是 V66 允许的):`mode`、提交按钮文案、
 *     驱动选择器的可用性。
 *  ④「同一个界面只允许有一个返回按钮」——**本件不含任何返回入口**:返回由宿主页的
 *     `PageHeader` 单点负责(`onBack` / `backTo` 互斥)。
 *
 * 纪律:字段序 = V49(身份 → 参数 → 关联 → 运行);文案取驱动自带 i18n 或页面词典;
 * 零原生控件;零厂商名分支。
 */
import type { ProviderDriver } from '@/api'
import { computed, ref } from 'vue'
import type { ProviderFormState } from '@/lib/providerForm'
import { accountKindOf, setProviderCapacity, toggleProtocol } from '@/lib/providerForm'
import { draftsFromDefaults } from '@/lib/domain/endpointDraft'
import { driverName } from '@/lib/domain/driverLabels'
import { protocolLabel } from '@/lib/domain/protocolLabels'
import { t } from '@/locales'
import { DriverConfigForm, DriverIcon, EndpointPoolField, NumberInput } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Separator } from '@/components/ui/separator'
import { Switch } from '@/components/ui/switch'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'

const props = withDefaults(defineProps<{
  mode: 'create' | 'edit'
  driver: ProviderDriver | null
  modelValue: ProviderFormState
  submitting?: boolean
  /** 编辑态上下文徽标(实例 slug);新建态为空 */
  slug?: string
  /** UNQUADNILIUM_V1 令⑤:派生唯一 id 锚点徽标(pi_*;不可变) */
  uid?: string
}>(), {
  submitting: false,
  slug: '',
  uid: '',
})

const emit = defineEmits<{
  'update:modelValue': [value: ProviderFormState]
  'submit': []
  /** PROTACTINIUM D4(令⑤):接入点行内连通测试(透传自 EndpointPoolField) */
  probe: [row: import('@/lib/domain/endpointDraft').EndpointDraft]
}>()

/** 驱动身份(取词单源;未命中回落 manifest 原文 —— 宪审 CR6)。 */
const driverLabel = computed(() => driverName(props.driver))
const protocolsOfDriver = computed<string[]>(() => props.driver?.protocols ?? [])
/** UNHEXHEXIUM_V1 W6(令②):底座保留键/容量键已有专属控件,驱动 form_schema 去重。 */
const RESERVED_DRIVER_KEYS = new Set(['website', 'proxy_url'])
const driverFields = computed(() =>
  (props.driver?.form_schema ?? []).filter(f => !RESERVED_DRIVER_KEYS.has(f.key)),
)
const advancedOpen = ref(false)
// WO-156:传输/UA 声明(驱动支持集单源;未下发的旧服务端按最保守档呈现)
const uaStrategies = computed(() => props.driver?.supported_ua_strategies ?? ['built_in'])
const tlsSupported = computed(() => props.driver?.tls_verify_supported !== false)
const uaStrategyLabel = (value: string) =>
  t(`provider.uaStrategy.${value}` as import('@/locales').MessageKey)
function setUaStrategy(value: string) {
  const strategies = uaStrategies.value
  const next = strategies.includes(value as never)
    ? (value as ProviderFormState['user_agent_strategy'])
    : (strategies[0] as ProviderFormState['user_agent_strategy'])
  patch({ user_agent_strategy: next })
}

function patch(next: Partial<ProviderFormState>) {
  emit('update:modelValue', { ...props.modelValue, ...next })
}

/** UNBIQUADIUM D5(WO-122 令④):官网 = 底座参数(实例级自定义;空串 = 清键回落驱动内置)。 */
function withWebsite(config: Record<string, unknown>, v: string): Record<string, unknown> {
  const next = { ...config }
  const trimmed = v.trim()
  if (trimmed === '')
    delete next.website
  else next.website = trimmed
  return next
}

/** `account_kind` 变更 ⇒ 内置接入点按声明重新派生(仅影响仍是声明原样的行)。 */
function onConfigChange(next: Record<string, unknown>) {
  const before = accountKindOf(props.modelValue)
  const draft: ProviderFormState = { ...props.modelValue, config: next }
  const after = accountKindOf(draft)
  if (before === after || props.mode === 'edit') {
    patch({ config: next })
    return
  }
  const declared = draftsFromDefaults(props.driver?.defaults, after)
  // 只替换「未被人工改动」的内置行:人工新增行(或已改址行)一律保留
  const manual = props.modelValue.endpoints.filter(row => !row.built_in || row.base_url.trim() === '' || !declared.some(d => d.base_url === row.base_url))
  patch({
    config: next,
    protocols: [...(props.driver?.defaults?.protocols ?? props.modelValue.protocols)],
    endpoints: [...declared, ...manual.filter(row => row.base_url.trim() !== '')],
  })
}


const submitLabel = computed(() => (props.mode === 'create' ? t('common.create') : t('common.save')))
</script>

<template>
  <!-- AMERICIUM D5(第九十二次业主令⑤):**一个卡片板块包含所有内容**。
       旧 V-FORM-LAYOUT 的「分区卡片 + 独立提交卡」改判为「单卡内分区 + 卡内页脚」;
       分区序、字段 id、接入点池、驱动声明区、高级 JSON 全部不变。 -->
  <div data-testid="provider-config-form" :data-mode="mode" class="flex flex-col gap-6">
    <!-- overflow-visible:CSS sticky 的滚动祖先必须是页面,不能被 Card 默认 overflow-hidden 关进卡片盒 -->
    <Card class="overflow-visible">
      <CardHeader>
        <CardTitle class="flex min-w-0 items-center gap-2 text-base">
          <DriverIcon :icon-key="driver?.icon_key ?? null" :label="driverLabel" size="size-5" />
          <span class="truncate">{{ t('provider.sectionIdentity') }}</span>
        </CardTitle>
      </CardHeader>
      <CardContent class="flex flex-col gap-6">
        <!-- V49 字段序:身份 → 参数 → 关联 → 运行 -->
        <FieldGroup data-testid="provider-section-identity">
          <Field>
            <FieldLabel for="provider-display-name" required>{{ t('provider.displayName') }}</FieldLabel>
            <Input
              id="provider-display-name"
              :model-value="modelValue.name"
              maxlength="128"
              @update:model-value="(v: string | number) => patch({ name: String(v) })"
            />
          </Field>
          <!-- 令⑥:业务 ID = 路由/映射命名空间(`id/上游模型`);创建必填。
               UNQUADNILIUM_V1 令⑤:slug 可编辑(锚点 = 派生 uid,见身份徽标)。 -->
          <Field>
            <FieldLabel for="provider-instance-id" required>
              {{ t('provider.instanceId') }}
            </FieldLabel>
            <Input
              id="provider-instance-id"
              :model-value="modelValue.id"
              :disabled="submitting"
              maxlength="32"
              :placeholder="t('provider.instanceIdPlaceholder')"
              class="font-mono"
              @update:model-value="(v: string | number) => patch({ id: String(v) })"
            />
          </Field>
          <Field>
            <p class="text-sm font-medium">{{ t('provider.protocols') }}</p>
            <div class="flex flex-wrap gap-4">
              <span v-for="p in protocolsOfDriver" :key="p" class="flex items-center gap-2">
                <Checkbox
                  :id="`provider-protocol-${p}`"
                  :model-value="modelValue.protocols.includes(p)"
                  @update:model-value="(v: boolean | 'indeterminate') => patch({ protocols: toggleProtocol(modelValue, p, v === true) })"
                />
                <FieldLabel :for="`provider-protocol-${p}`" class="text-xs font-normal">{{ protocolLabel(p) }}</FieldLabel>
              </span>
            </div>
          </Field>
          <Field orientation="horizontal">
            <FieldLabel for="provider-active">{{ t('provider.active') }}</FieldLabel>
            <Switch
              id="provider-active"
              :model-value="modelValue.is_active"
              :disabled="submitting"
              @update:model-value="(v: boolean) => patch({ is_active: v })"
            />
          </Field>
          <!-- UNHEXHEXIUM_V1 W5(令①):实例可见性(公开/私有;与凭证词面统一)。
               语义 = 发现 + 新提交;私有仅管理员经管理面提交。 -->
          <Field orientation="horizontal">
            <FieldLabel for="provider-public-access">{{ t('provider.visibility') }}</FieldLabel>
            <Switch
              id="provider-public-access"
              :model-value="modelValue.is_public"
              :disabled="submitting"
              @update:model-value="(v: boolean) => patch({ is_public: v })"
            />
          </Field>
        </FieldGroup>
        <!-- URANIUM D1(令①):驱动/实例徽标随身份事实呈现;UNQUADNILIUM_V1 令⑤
             增派生 uid 锚点徽标(不可变专业 id) -->
        <div class="flex flex-wrap gap-1">
          <Badge variant="outline">{{ driverLabel }}</Badge>
          <Badge v-if="slug" variant="outline">{{ slug }}</Badge>
          <Badge
            v-if="uid"
            variant="outline"
            class="font-mono"
          >{{ uid }}</Badge>
        </div>

        <Separator />
        <!-- ② 接入点 -->
        <!-- WO-156 D8/D9:传输与 UA —— 驱动能力声明驱动;不支持档置灰并说明原因 -->
      <FieldGroup data-testid="provider-section-transport">
        <Field orientation="horizontal">
          <FieldLabel for="provider-tls-verify">{{ t('provider.tlsVerify') }}</FieldLabel>
          <Switch
            id="provider-tls-verify"
            :model-value="modelValue.tls_verify"
            :disabled="!tlsSupported"
            data-testid="provider-tls-verify"
            @update:model-value="(v: boolean) => patch({ tls_verify: v })"
          />
        </Field>
        <FieldDescription v-if="!tlsSupported">
          {{ t('provider.tlsVerifyUnsupported') }}
        </FieldDescription>
        <Field>
          <FieldLabel for="provider-ua-strategy">{{ t('provider.uaStrategyLabel') }}</FieldLabel>
          <Select
            :model-value="modelValue.user_agent_strategy"
            :disabled="uaStrategies.length <= 1"
            @update:model-value="(v) => setUaStrategy(String(v ?? 'built_in'))"
          >
            <SelectTrigger id="provider-ua-strategy" data-testid="provider-ua-strategy" class="max-w-64">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="value in uaStrategies"
                :key="value"
                :value="value"
              >
                {{ uaStrategyLabel(value) }}
              </SelectItem>
            </SelectContent>
          </Select>
          <FieldDescription v-if="uaStrategies.length <= 1">
            {{ t('provider.uaStrategyLockedWarning') }}
          </FieldDescription>
        </Field>
        <Field v-if="modelValue.user_agent_strategy === 'custom'">
          <FieldLabel for="provider-user-agent">{{ t('provider.uaCustomLabel') }}</FieldLabel>
          <Input
            id="provider-user-agent"
            :model-value="modelValue.user_agent"
            maxlength="256"
            class="font-mono text-xs"
            data-testid="provider-user-agent"
            @update:model-value="(v) => patch({ user_agent: String(v ?? '') })"
          />
        </Field>
      </FieldGroup>

      <section data-testid="provider-section-endpoints" class="flex flex-col gap-3">
          <h3 class="text-sm font-medium">{{ t('provider.endpointsTitle') }}</h3>
          <EndpointPoolField
            :model-value="modelValue.endpoints"
            :disabled="submitting"
            @update:model-value="(rows) => patch({ endpoints: rows })"
            @probe="(row) => emit('probe', row)"
          />
          <!-- URANIUM D2(令②):默认停用驱动创建态显式说明,替掉裸 noActive 拦截 -->
          <!-- UNBIQUADIUM D5(WO-122 令④):官网 = 驱动类 Base URL 底座参数(实例级
               自定义;空 = 驱动内置;凭证面「前往获取凭证」数据源,S06 Q-S06-1 词面)。并入接入点
               分区 = ACTINIUM D5 分区序契约(身份→接入点→驱动参数→容量→高级)不破。 -->
          <Field>
            <FieldLabel for="provider-website">{{ t('provider.websiteTitle') }}</FieldLabel>
            <Input
              id="provider-website"
              :model-value="(modelValue.config.website as string | undefined) ?? ''"
              :placeholder="driver?.website ?? t('provider.websiteNone')"
              autocomplete="off"
              :disabled="submitting"
              @update:model-value="(v: string | number) => patch({ config: withWebsite(modelValue.config, String(v)) })"
            />
          </Field>
        </section>

        <!-- ③ 驱动参数(form_schema 泛化渲染;未声明键不可产生) -->
        <template v-if="driver && driverFields.length > 0">
          <Separator />
          <section data-testid="provider-section-driver-params" class="flex flex-col gap-3">
            <h3 class="text-sm font-medium">{{ t('provider.sectionDriverParams') }}</h3>
            <DriverConfigForm
              :model-value="modelValue.config"
              :fields="driverFields"
              :i18n-raw="driver.i18n ?? null"
              :disabled="submitting"
              @update:model-value="onConfigChange"
            />
          </section>
        </template>

        <Separator />
        <!-- 容量是平台经营配置,不从驱动 manifest 派生。 -->
        <section data-testid="provider-section-capacity" class="flex flex-col gap-3">
          <h3 class="text-sm font-medium">{{ t('provider.capacityTitle') }}</h3>
          <!-- 不设 min/max:官方输入会钳值;非法值留给保存校验,禁静默改数。 -->
          <FieldGroup class="grid gap-4 md:grid-cols-3">
            <Field>
              <FieldLabel for="provider-max-concurrency">{{ t('provider.capacityMaxConcurrency') }}</FieldLabel>
              <NumberInput
                id="provider-max-concurrency"
                :model-value="modelValue.config.max_concurrency as number | undefined"
                :step="1"
                :disabled="submitting"
                :aria-label="t('provider.capacityMaxConcurrency')"
                @update:model-value="(v: number | undefined) => patch({ config: setProviderCapacity(modelValue.config, 'max_concurrency', v) })"
              />
            </Field>
            <Field>
              <FieldLabel for="provider-max-concurrency-per-credential">{{ t('provider.capacityPerCredential') }}</FieldLabel>
              <NumberInput
                id="provider-max-concurrency-per-credential"
                :model-value="modelValue.config.max_concurrency_per_credential as number | undefined"
                :step="1"
                :disabled="submitting"
                :aria-label="t('provider.capacityPerCredential')"
                @update:model-value="(v: number | undefined) => patch({ config: setProviderCapacity(modelValue.config, 'max_concurrency_per_credential', v) })"
              />
            </Field>
            <Field>
              <FieldLabel for="provider-credential-cooldown-secs">{{ t('provider.capacityCooldownSecs') }}</FieldLabel>
              <NumberInput
                id="provider-credential-cooldown-secs"
                :model-value="modelValue.config.credential_cooldown_secs as number | undefined"
                :step="1"
                :disabled="submitting"
                :aria-label="t('provider.capacityCooldownSecs')"
                @update:model-value="(v: number | undefined) => patch({ config: setProviderCapacity(modelValue.config, 'credential_cooldown_secs', v) })"
              />            </Field>
          </FieldGroup>
        </section>

        <!-- ④ 高级(只读 JSON):两形态共有(令③「一模一样」) -->
        <template v-if="Object.keys(modelValue.config).length > 0">
          <Separator />
          <section data-testid="provider-section-advanced">
            <Collapsible v-model:open="advancedOpen">
              <CollapsibleTrigger as-child>
                <Button variant="ghost" size="sm" class="justify-start px-0 text-xs text-muted-foreground">
                  {{ t('provider.advancedConfig') }}
                </Button>
              </CollapsibleTrigger>
              <CollapsibleContent>
                <pre class="mt-2 overflow-auto rounded-md border p-3 text-xs whitespace-pre-wrap">{{ JSON.stringify(modelValue.config, null, 2) }}</pre>
              </CollapsibleContent>
            </Collapsible>
          </section>
        </template>
      </CardContent>
      <!-- 表单尾操作位:同一 Card 的页脚(V-FORM-LAYOUT ② 粘性语义续用) -->
      <CardFooter class="sticky bottom-0 z-10 justify-end gap-2 border-t bg-card/95 py-3 backdrop-blur">
        <Button
          size="sm"
          :disabled="submitting"
          data-testid="provider-config-submit"
          @click="emit('submit')"
        >
          {{ submitLabel }}
        </Button>
      </CardFooter>
    </Card>
  </div>
</template>
