<script setup lang="ts">
/**
 * 协议注册表卡(SAMARIUM_V1 D5/D6,第六十次业主要求⑤「四种 API 协议驱动形式、
 * 默认全部启用、支持启停」)。
 *
 * 数据面 = `GET/PUT /admin/settings` 的 `protocols` 快照(编译期注册表 ×
 * 逐协议启停;缺行 = 启用)。挂路由治理页顶部(协议是路由的准入面,同属
 * 路由治理域);停用即时生效(下一请求入口 404 protocol_disabled)。
 */
import { ref, watch } from 'vue'
import { settingsApi } from '@/api'
import type { SystemSettings } from '@/api'
import { t } from '@/locales'
import { protocolLabel } from '@/lib/domain/protocolLabels'
import { notifyError, notifySuccess } from '@/lib/notify'
import { LoadingOverlay } from '@/lib/components'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'

const loading = ref(false)
const saving = ref(false)
const rows = ref<Array<{ wire: string, enabled: boolean, ingressPrefix: string }>>([])

// 展示名唯一来源 = `lib/domain/protocolLabels.ts`(五语词条同集)。

async function load(): Promise<void> {
  loading.value = true
  try {
    const s: SystemSettings = await settingsApi.settings()
    rows.value = Object.entries(s.protocols ?? {}).map(([wire, v]) => ({
      wire,
      enabled: v.enabled,
      ingressPrefix: v.ingress_prefix,
    }))
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
}

async function toggle(wire: string, on: boolean): Promise<void> {
  saving.value = true
  try {
    await settingsApi.updateSettings({ protocols: { [wire]: on } })
    const row = rows.value.find(r => r.wire === wire)
    if (row) row.enabled = on
    notifySuccess(on ? 'protocols.enabledToast' : 'protocols.disabledToast')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}

void load()
watch(() => rows.value.length, () => { /* 声明消费面占位 */ })
</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle>
        {{ t('protocols.cardTitle') }}
      </CardTitle>
    </CardHeader>
    <CardContent class="relative flex flex-col gap-2">
      <Skeleton
        v-if="loading"
        class="h-24"
      />
      <template v-else>
        <div
          v-for="row in rows"
          :key="row.wire"
          class="flex items-center justify-between gap-4"
          :data-testid="`protocol-row-${row.wire}`"
        >
          <div class="flex min-w-0 flex-col">
            <span class="text-sm font-medium">{{ protocolLabel(row.wire) }}</span>
            <span class="font-mono text-xs text-muted-foreground">{{ row.ingressPrefix }}</span>
          </div>
          <!-- THULIUM_V1 D8(令⑤):开关自身已表状态,前置「开/关」Badge 属双载体
               冗余(且与策略表裸 Switch 形态不一致)⇒ 删 Badge,仅留 Switch -->
          <Switch
            :model-value="row.enabled"
            :disabled="saving"
            :aria-label="protocolLabel(row.wire)"
            :data-testid="`protocol-switch-${row.wire}`"
            @update:model-value="(v) => void toggle(row.wire, v === true)"
          />
        </div>
      </template>
      <LoadingOverlay :active="saving" />
    </CardContent>
  </Card>
</template>
