<script setup lang="ts">
/**
 * 营销条件编辑器(WO-165 令②⑥;v25 单条件门槛)。
 *
 * 一个门槛 = 一个驱动 + 一组参数(集合字段在同一条件内存数组,不再笛卡尔展开)。
 * 选项源为空时显示具体前置配置提示并禁止提交空值。
 */
import { computed, reactive, ref } from 'vue'
import { Pencil, Plus, Trash2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import {
  conditionSummary,
  optionsOfField,
  tKey,
  type MarketingSources,
} from '@/lib/domain/marketing'
import { buildConditionParams, isSetField } from '@/lib/domain/marketingCondition'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { FieldLabel } from '@/components/ui/field'
import { Switch } from '@/components/ui/switch'
import {
  MultiSelectCombobox,
  NumberInput,
} from '@/lib/components'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { DIALOG_WIDTH } from '@/lib/dialog'
import type {
  MarketingDriverManifestDto,
  MarketingFieldDto,
  RewardConditionWriteDto,
} from '@/api'

interface Option { value: string, label: string }

const props = defineProps<{
  drivers: MarketingDriverManifestDto[]
  providers: Option[]
  clients: Option[]
  instances: Option[]
  models: Option[]
  /** 打开编辑器时的按钮文案 */
  addLabel: string
}>()

const model = defineModel<RewardConditionWriteDto | null>({ required: true })

const open = ref(false)
const driverKind = ref('')
const single = reactive<Record<string, unknown>>({})
const repeats = reactive<Record<string, string[]>>({})
const formError = ref('')

const driver = computed(() => props.drivers.find(d => d.kind === driverKind.value) ?? null)

const sources = computed<MarketingSources>(() => ({
  providers: props.providers,
  clients: props.clients,
  instances: props.instances,
  models: props.models,
}))

function optionsOf(field: MarketingFieldDto): Option[] {
  return optionsOfField(field, sources.value)
}

function initialSingle(field: MarketingFieldDto): unknown {
  if (field.input === 'boolean') return field.default_bool ?? false
  if (field.input === 'integer') return field.required ? (field.default_int ?? field.min ?? 0) : undefined
  return ''
}

function asText(value: unknown): string {
  return typeof value === 'string' ? value : typeof value === 'number' ? String(value) : ''
}

function resetFor(kind: string, params?: Record<string, unknown>) {
  driverKind.value = kind
  formError.value = ''
  for (const key of Object.keys(single)) delete single[key]
  for (const key of Object.keys(repeats)) delete repeats[key]
  const d = props.drivers.find(x => x.kind === kind)
  if (!d) return
  for (const f of d.fields) {
    const value = params?.[f.key]
    if (isSetField(f)) {
      repeats[f.key] = Array.isArray(value)
        ? value.map(asText).filter(Boolean)
        : [asText(value)].filter(Boolean)
      continue
    }
    single[f.key] = value === undefined ? initialSingle(f) : value
  }
}

/** 选项源未配置时的具体前置提示(供应商/客户端/实例/模型)。 */
function prereqHint(field: MarketingFieldDto): string {
  if (!field.options || optionsOf(field).length > 0) return ''
  switch (field.options) {
    case 'providers': return t('marketing.prereqProviders')
    case 'clients': return t('marketing.prereqClients')
    case 'instances': return t('marketing.prereqInstances')
    case 'models': return t('marketing.prereqModels')
    default: return t('marketing.prereqGeneric')
  }
}

function scalar(field: MarketingFieldDto, raw: unknown): unknown {
  if (raw === '' || raw === undefined || raw === null) return null
  if (field.input === 'integer' || field.numeric) return Number(raw)
  if (field.input === 'boolean') return Boolean(raw)
  return raw
}

function valuesOf(field: MarketingFieldDto): string[] {
  return (repeats[field.key] ?? []).filter(Boolean)
}

/** 表单当前不可提交的原因(空 = 可提交)。 */
const invalidReason = computed(() => {
  const d = driver.value
  if (!d) return t('marketing.prereqGeneric')
  for (const f of d.fields) {
    const hint = prereqHint(f)
    if (hint && f.required) return `${tKey(f.label_key)}: ${hint}`
    if (!f.required) continue
    if (isSetField(f)) {
      if (valuesOf(f).length === 0) return `${tKey(f.label_key)}: ${hint || t('validation.required')}`
      continue
    }
    const value = scalar(f, single[f.key])
    if (value === null || value === undefined || value === '') {
      return `${tKey(f.label_key)}: ${hint || t('validation.required')}`
    }
  }
  return ''
})

function openAdd() {
  resetFor(model.value?.driver ?? props.drivers[0]?.kind ?? '', model.value?.params)
  open.value = true
}

function commit() {
  const d = driver.value
  if (!d) return
  if (invalidReason.value) {
    formError.value = invalidReason.value
    return
  }
  const params = buildConditionParams(d, single, repeats)
  model.value = { driver: d.kind, params }
  open.value = false
}

function clear() {
  model.value = null
}

function summary(condition: RewardConditionWriteDto): string {
  return conditionSummary(condition, props.drivers, sources.value)
}
</script>

<template>
  <div class="flex flex-col gap-2">
    <div
      v-if="model"
      class="flex items-center justify-between gap-2 rounded-md border px-3 py-2 text-sm"
    >
      <span class="min-w-0 truncate">{{ summary(model) }}</span>
      <span class="flex shrink-0 items-center gap-1">
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          :aria-label="t('marketing.editCondition')"
          @click="openAdd"
        >
          <MorphIcon :icon="Pencil" reducedMotion="user" class="size-4" />
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          :aria-label="t('common.delete')"
          @click="clear"
        >
          <MorphIcon :icon="Trash2" reducedMotion="user" class="size-4" />
        </Button>
      </span>
    </div>
    <div v-else>
      <Button
        type="button"
        variant="outline"
        size="sm"
        :disabled="!drivers.length"
        @click="openAdd"
      >
        <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" class="size-4" />
        {{ addLabel }}
      </Button>
    </div>

    <Dialog v-model:open="open">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ addLabel }}</DialogTitle>
        </DialogHeader>
        <div class="grid gap-4 @min-stack:grid-cols-2">
          <div class="flex flex-col gap-2 @min-stack:col-span-2">
            <FieldLabel for="condition-driver">{{ t('marketing.colKind') }}</FieldLabel>
            <Select
              :model-value="driverKind"
              @update:model-value="(v: unknown) => resetFor(String(v ?? ''))"
            >
              <SelectTrigger id="condition-driver" :aria-label="t('marketing.colKind')">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="d in drivers" :key="d.kind" :value="d.kind">
                  {{ tKey(d.label_key) }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
          <template v-if="driver">
            <div
              v-for="field in driver.fields"
              :key="field.key"
              class="flex flex-col gap-2"
              :class="isSetField(field) ? '@min-stack:col-span-2' : ''"
            >
              <FieldLabel :for="`condition-${field.key}`">
                {{ tKey(field.label_key) }}
              </FieldLabel>
              <MultiSelectCombobox
                v-if="field.input === 'multi_select'"
                :id="`condition-${field.key}`"
                v-model="repeats[field.key]"
                :options="optionsOf(field).map(o => o.value)"
                :option-labels="Object.fromEntries(optionsOf(field).map(o => [o.value, o.label]))"
                :show-icons="false"
                :label="tKey(field.label_key)"
              />
              <Switch
                v-else-if="field.input === 'boolean'"
                :id="`condition-${field.key}`"
                :model-value="Boolean(single[field.key])"
                :aria-label="tKey(field.label_key)"
                @update:model-value="(v: boolean) => (single[field.key] = v)"
              />
              <NumberInput
                v-else-if="field.input === 'integer'"
                :id="`condition-${field.key}`"
                v-model="single[field.key] as number"
                :min="field.min ?? undefined"
                :max="field.max ?? undefined"
                :aria-label="tKey(field.label_key)"
              />
              <Select
                v-else-if="field.input === 'select'"
                :model-value="String(single[field.key] ?? '')"
                @update:model-value="(v: unknown) => (single[field.key] = String(v ?? ''))"
              >
                <SelectTrigger :id="`condition-${field.key}`" :aria-label="tKey(field.label_key)">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="o in optionsOf(field)" :key="o.value" :value="o.value">
                    {{ o.label }}
                  </SelectItem>
                </SelectContent>
              </Select>
              <Input
                v-else
                :id="`condition-${field.key}`"
                :model-value="String(single[field.key] ?? '')"
                :aria-label="tKey(field.label_key)"
                @update:model-value="(v: string | number) => (single[field.key] = String(v))"
              />
              <p v-if="prereqHint(field)" class="text-xs text-muted-foreground">
                {{ prereqHint(field) }}
              </p>
            </div>
          </template>
        </div>
        <p v-if="formError || invalidReason" class="text-sm text-destructive">
          {{ formError || invalidReason }}
        </p>
        <DialogFooter>
          <Button variant="ghost" @click="open = false">
            {{ t('common.cancel') }}
          </Button>
          <Button :disabled="!!invalidReason" @click="commit">
            {{ t('common.save') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </div>
</template>
