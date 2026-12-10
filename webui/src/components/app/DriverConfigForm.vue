<script setup lang="ts">
/**
 * RADIUM_V1 D5：驱动声明配置表单（第八十七次业主令⑤⑧）。
 *
 * 契约：字段集/顺序/分组/选项/必填/默认值**全部来自驱动 manifest 的 `form_schema`**，
 * 本件零厂商名、零业务码；文案取驱动自带 i18n（未命中回落 manifest 原文）。
 * 写路径只提交声明键（服务端 `validate_config` fail-closed，前端不二次发明规则）。
 * `one_of_group`：同组字段互斥 —— 置值时清除同组其它键（vendor_config 至多一个成员有值）。
 */
import type { DriverFormField } from '@/api'
import { computed } from 'vue'
import { lang, t } from '@/locales'
import { NumberInput, PasswordInput } from '@/lib/components'
import { Checkbox } from '@/components/ui/checkbox'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'

interface DriverI18nField {
  label?: string
  help?: string
  placeholder?: string
  section?: string
  options?: Record<string, string>
}

const props = withDefaults(defineProps<{
  fields: readonly DriverFormField[]
  modelValue: Record<string, unknown>
  /** 驱动自带五语资源原文（`{locale:{form:{key:{…}}}}`）；null = 用 manifest 原文 */
  i18nRaw?: string | null
  disabled?: boolean
}>(), {
  i18nRaw: null,
  disabled: false,
})

const emit = defineEmits<{ 'update:modelValue': [value: Record<string, unknown>] }>()

const i18nForm = computed<Record<string, DriverI18nField>>(() => {
  if (!props.i18nRaw) return {}
  try {
    const parsed = JSON.parse(props.i18nRaw) as Record<string, { form?: Record<string, DriverI18nField> }>
    return parsed[lang.value]?.form ?? {}
  }
  catch {
    return {}
  }
})

const sections = computed(() => {
  const out: Array<{ title: string | null, fields: DriverFormField[] }> = []
  for (const f of props.fields) {
    const title = i18nForm.value[f.key]?.section ?? f.section ?? null
    const last = out[out.length - 1]
    if (last && last.title === title) last.fields.push(f)
    else out.push({ title, fields: [f] })
  }
  return out
})

function labelOf(f: DriverFormField): string {
  return i18nForm.value[f.key]?.label ?? f.label
}

function helpOf(f: DriverFormField): string | null {
  return i18nForm.value[f.key]?.help ?? f.help ?? null
}

function placeholderOf(f: DriverFormField): string {
  return i18nForm.value[f.key]?.placeholder ?? f.placeholder ?? ''
}

function optionsOf(f: DriverFormField): Array<{ value: string, label: string }> {
  const dict = i18nForm.value[f.key]?.options ?? {}
  return (f.options ?? []).map(([value, label]) => ({ value, label: dict[value] ?? label }))
}

function valueOf(f: DriverFormField): unknown {
  const raw = props.modelValue[f.key]
  if (raw !== undefined) return raw
  if (f.default == null) return f.kind === 'multi_select' ? [] : f.kind === 'switch' ? false : ''
  return f.kind === 'multi_select' ? f.default.split(',').map(s => s.trim()).filter(Boolean) : f.default
}

function setValue(f: DriverFormField, v: unknown) {
  const next: Record<string, unknown> = { ...props.modelValue, [f.key]: v }
  // one_of 互斥：同组只留一个成员有值（与底座语义一致）
  if (f.one_of_group) {
    for (const other of props.fields) {
      if (other.key !== f.key && other.one_of_group === f.one_of_group) delete next[other.key]
    }
  }
  emit('update:modelValue', next)
}

function toggleMulti(f: DriverFormField, option: string, checked: boolean) {
  const current = Array.isArray(valueOf(f)) ? [...(valueOf(f) as string[])] : []
  const next = checked ? [...new Set([...current, option])] : current.filter(v => v !== option)
  setValue(f, next)
}

function asText(f: DriverFormField): string {
  const v = valueOf(f)
  if (typeof v === 'string') return v
  if (typeof v === 'number' || typeof v === 'boolean') return String(v)
  return ''
}

function asBool(f: DriverFormField): boolean {
  return valueOf(f) === true || valueOf(f) === 'true'
}

function asNumber(f: DriverFormField): number {
  const v = valueOf(f)
  return typeof v === 'number' ? v : Number(v ?? 0) || 0
}
</script>

<template>
  <div v-if="fields.length > 0" class="flex flex-col gap-6">
    <h3 class="text-sm font-medium">{{ t('provider.driverConfig') }}</h3>
    <section
      v-for="(group, gi) in sections"
      :key="`${group.title ?? 'default'}-${gi}`"
      class="flex flex-col gap-3"
    >
      <h4 v-if="group.title" class="text-xs font-medium tracking-wide text-muted-foreground">
        {{ group.title }}
      </h4>
      <FieldGroup>
        <Field v-for="f in group.fields" :key="f.key">
          <FieldLabel :for="`driver-field-${f.key}`" :required="f.required">
            {{ labelOf(f) }}
          </FieldLabel>

          <Switch
            v-if="f.kind === 'switch'"
            :id="`driver-field-${f.key}`"
            :model-value="asBool(f)"
            :disabled="disabled"
            :aria-label="labelOf(f)"
            @update:model-value="(v: boolean) => setValue(f, v)"
          />

          <Select
            v-else-if="f.kind === 'select'"
            :model-value="asText(f)"
            :disabled="disabled"
            @update:model-value="(v: unknown) => setValue(f, typeof v === 'string' ? v : '')"
          >
            <SelectTrigger :id="`driver-field-${f.key}`" class="w-full" :aria-label="labelOf(f)">
              <SelectValue :placeholder="placeholderOf(f) || labelOf(f)" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="o in optionsOf(f)" :key="o.value" :value="o.value">
                {{ o.label }}
              </SelectItem>
            </SelectContent>
          </Select>

          <div v-else-if="f.kind === 'multi_select'" class="flex flex-wrap gap-4">
            <span v-for="o in optionsOf(f)" :key="o.value" class="flex items-center gap-2">
              <Checkbox
                :id="`driver-field-${f.key}-${o.value}`"
                :model-value="Array.isArray(valueOf(f)) && (valueOf(f) as string[]).includes(o.value)"
                :disabled="disabled"
                @update:model-value="(v: boolean | 'indeterminate') => toggleMulti(f, o.value, v === true)"
              />
              <FieldLabel :for="`driver-field-${f.key}-${o.value}`" class="font-normal">{{ o.label }}</FieldLabel>
            </span>
          </div>

          <NumberInput
            v-else-if="f.kind === 'number'"
            :id="`driver-field-${f.key}`"
            :model-value="asNumber(f)"
            :disabled="disabled"
            :placeholder="placeholderOf(f)"
            @update:model-value="(v: number | undefined) => setValue(f, v)"
          />

          <PasswordInput
            v-else-if="f.kind === 'password'"
            :id="`driver-field-${f.key}`"
            :model-value="asText(f)"
            :disabled="disabled"
            :placeholder="placeholderOf(f)"
            @update:model-value="(v: string | undefined) => setValue(f, v ?? '')"
          />

          <Input
            v-else
            :id="`driver-field-${f.key}`"
            :model-value="asText(f)"
            :disabled="disabled"
            :placeholder="placeholderOf(f)"
            @update:model-value="(v: string | number) => setValue(f, String(v))"
          />

          <FieldDescription v-if="helpOf(f)">
            {{ helpOf(f) }}
          </FieldDescription>
        </Field>
      </FieldGroup>
    </section>
  </div>
</template>
