<script setup lang="ts">
/**
 * 营销条件事实行(WO-165 令②⑪):只列条件与进度,零解释性文案。
 * 任务条件用 `driver`,门槛用 `kind`;字段值按选项源/后端标签解析。
 */
import { computed } from 'vue'
import { CheckCircle2, Circle } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { hasMsg, t, type MessageKey } from '@/locales'
import { clientLabelOf } from '@/lib/domain/clientName'
import { usePublicConfigStore } from '@/stores/public-config'
import TruncatedText from './TruncatedText.vue'
import type { RewardProgressDto } from '@/api'

type ConditionLike = {
  driver?: string
  kind?: string
  title?: string
  description?: string
  params: Record<string, unknown>
  labels?: Record<string, string>
  progress: RewardProgressDto
  passed: boolean
}

const props = defineProps<{
  conditions: ConditionLike[]
  prefix: 'driver' | 'gate'
}>()

const config = usePublicConfigStore()

function tKey(key: string): string {
  return hasMsg(key) ? t(key as MessageKey) : key
}

function labelOf(c: ConditionLike): string {
  const kind = c.driver ?? c.kind ?? ''
  const gateKey = `marketing.gate.${kind}`
  const driverKey = `marketing.driver.${kind}`
  const candidates = props.prefix === 'gate' ? [gateKey, driverKey] : [driverKey, gateKey]
  const key = candidates.find(k => hasMsg(k))
  return key ? t(key as MessageKey) : kind
}

const VISIBILITY_KEY: Record<string, string> = {
  public: 'marketing.visibilityPublic',
  private: 'marketing.visibilityPrivate',
}

function valueOf(key: string, value: unknown, c: ConditionLike): string {
  if (value === null || value === undefined || value === '') return ''
  if (Array.isArray(value)) return value.map(v => valueOf(key, v, c)).filter(Boolean).join(', ')
  if (key === 'verified') return value === true ? t('marketing.field.email_verified') : ''
  if (typeof value !== 'string' && typeof value !== 'number') return ''
  const raw = String(value)
  if (key === 'provider') return config.oauthProviderLabel(raw)
  if (key === 'client') return clientLabelOf(raw)
  if (key === 'instance_uid') return c.labels?.instance_uid ?? raw
  if (key === 'model_id') return c.labels?.model_id ?? ''
  if (key === 'visibility') return tKey(VISIBILITY_KEY[raw] ?? raw)
  return raw
}

function values(c: ConditionLike): string {
  return Object.entries(c.params)
    .map(([k, v]) => {
      const value = valueOf(k, v, c)
      if (!value) return ''
      // model_id 不裸拼:带维度标签;无可读标签时整条省略(见 valueOf)。
      return k === 'model_id' ? `${t('marketing.field.model')}: ${value}` : value
    })
    .filter(Boolean)
    .join(', ')
}

const rows = computed(() => props.conditions.map(c => ({
  label: labelOf(c),
  values: values(c),
  description: c.description?.trim() ?? '',
  progress: c.progress,
  passed: c.passed,
})))
</script>

<template>
  <div class="flex flex-col gap-1">
    <div
      v-for="(row, index) in rows"
      :key="index"
      class="flex flex-col gap-0.5 text-sm"
    >
      <div class="flex items-center gap-2">
        <MorphIcon
          :icon="row.passed ? CheckCircle2 : Circle"
          reducedMotion="user"
          class="size-4 shrink-0"
          :class="row.passed ? 'text-primary' : 'text-muted-foreground'"
        />
        <span class="kv-label shrink-0 text-muted-foreground">{{ row.label }}</span>
        <TruncatedText :text="row.values" class="min-w-0 flex-1" />
        <span
          v-if="row.progress.known"
          class="ml-auto min-w-0 text-right text-xs break-words tabular-nums text-muted-foreground"
        >
          {{ row.progress.current }}/{{ row.progress.target ?? 0 }}
        </span>
        <span
          v-else
          class="ml-auto min-w-0 text-right text-xs break-words text-muted-foreground"
        >
          {{ t('rewards.progressUnknown') }}
        </span>
      </div>
      <p
        v-if="row.description"
        class="pl-6 text-xs text-muted-foreground"
      >
        {{ row.description }}
      </p>
    </div>
  </div>
</template>
