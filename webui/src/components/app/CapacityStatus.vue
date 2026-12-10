<script setup lang="ts">
import { computed } from 'vue'
import { useIntervalFn, useNow } from '@vueuse/core'
import type { ProviderCapacityStatus } from '@/api'
import { KvRow } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { formatNumber } from '@/lib/money'
import { formatEpochSeconds } from '@/lib/format'
import { t } from '@/locales'

const props = withDefaults(defineProps<{
  capacity?: ProviderCapacityStatus | null
  scope?: 'instance' | 'credential'
  compact?: boolean
}>(), { scope: 'credential', compact: false })

const now = useNow({ scheduler: update => useIntervalFn(update, 1000) })
const count = computed(() => props.scope === 'instance' ? props.capacity?.inflight : props.capacity?.credential_inflight)
const limit = computed(() => props.scope === 'instance' ? props.capacity?.max_concurrency : props.capacity?.max_concurrency_per_credential)
const label = computed(() => props.scope === 'instance' ? t('provider.capacityInstanceInflight') : t('provider.capacityCredentialInflight'))
const cooling = computed(() => props.scope === 'credential'
  && (props.capacity?.credential_cooldown_secs ?? 0) > 0
  && props.capacity?.cooldown_until != null
  && props.capacity.cooldown_until > now.value.getTime() / 1000)

function epochLabel(epoch: number): string {
  return Number.isFinite(new Date(epoch * 1000).getTime())
    ? formatEpochSeconds(epoch)
    : t('provider.capacityTimeUnavailable')
}
</script>

<template>
  <div data-testid="capacity-status" class="flex min-w-0 flex-col gap-1 text-xs whitespace-normal">
    <template v-if="capacity">
      <Badge v-if="compact" variant="outline" :aria-label="label" class="w-fit tabular-nums">
        {{ formatNumber(count) }} / {{ limit === 0 ? t('provider.capacityUnlimited') : formatNumber(limit) }}
      </Badge>
      <KvRow v-else :label="label">
        <span class="tabular-nums">{{ formatNumber(count) }} / {{ limit === 0 ? t('provider.capacityUnlimited') : formatNumber(limit) }}</span>
      </KvRow>
      <Badge v-if="cooling" variant="secondary" class="w-fit" data-testid="capacity-cooling">
        {{ t('provider.capacityCoolingUntil', { time: epochLabel(capacity.cooldown_until!) }) }}
      </Badge>
      <p v-if="compact" class="text-muted-foreground">{{ t('provider.capacityRuntimeScope') }}</p>
      <template v-else>
        <KvRow :label="t('provider.capacityObservedAt')">{{ epochLabel(capacity.observed_at) }}</KvRow>
        <p class="text-muted-foreground">{{ t('provider.capacityRuntimeScope') }}</p>
      </template>
    </template>
    <span v-else class="text-muted-foreground" data-testid="capacity-unavailable">{{ t('provider.capacityUnavailable') }}</span>
  </div>
</template>
