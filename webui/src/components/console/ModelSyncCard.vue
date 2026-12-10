<script setup lang="ts">
/**
 * UNBIOCTIUM_V1 批5 U5-1(业主令⑦)建卡;**UNTRISEPTIUM_V1 令⑪(第一百三十五次
 * 业主令)改判**:同步器只在乎数据同步,**不区分元数据与价格**(价格也是元数据
 * 的一部分)⇒ 自动同步收敛为**单一开关 + 单一间隔**(一次写四键,两轨同值),
 * 触发面收敛为**单一「立即同步全部」**(顺序跑目录 + 价格三源,逐任务如实
 * 计数,失败不中断后续;旧逐任务按钮与两轨双开关退役)。
 * 任务清单保留为**状态呈现**(源 / URL / 最近运行),不再是触发面。
 * 同步失败 fail-closed(502,库零写入)经 notifyError 吐司。
 */
import { Loader2, RefreshCw } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, onMounted, ref } from 'vue'
import { modelSyncApi, catalogApi, settingsApi } from '@/api'
import type { ModelSyncStatusDto, SystemSettings } from '@/api'
import { t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { KvRow, LoadingOverlay, TruncatedText } from '@/lib/components'
import { formatEpochSeconds, EMPTY_VALUE } from '@/lib/format'
import { formatNumber } from '@/lib/money'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'

const loading = ref(true)
const status = ref<ModelSyncStatusDto | null>(null)
const running = ref<string | null>(null)
const settings = ref<SystemSettings | null>(null)

// ── ① 自动同步(单一开关 + 单一间隔;一次写四键,两轨同值 = 令⑪合一) ──
const syncAuto = ref(false)
const syncIntervalText = ref('')
const autoSaving = ref(false)

/** 间隔合法域 = 两轨 bounds 的交集(目录 1..720 / 价格 1..168 ⇒ 取严) */
const unifiedBounds = computed(() => {
  const catalog = settings.value?.bounds?.catalog_sync_interval_hours ?? { min: 1, max: 720 }
  const price = settings.value?.bounds?.price_sync_interval_hours ?? { min: 1, max: 168 }
  return { min: Math.max(catalog.min, price.min), max: Math.min(catalog.max, price.max) }
})

function intervalInvalid(text: string, bound: { min: number, max: number }): boolean {
  const n = Number.parseInt(text, 10)
  return !Number.isInteger(n) || n < bound.min || n > bound.max
}

const autoSyncDirty = computed(() => {
  const s = settings.value
  if (!s) return false
  return syncAuto.value !== (s.catalog_auto_sync_enabled ?? false)
    || syncAuto.value !== (s.price_auto_sync_enabled ?? false)
    || syncIntervalText.value !== String(s.catalog_sync_interval_hours ?? '')
    || syncIntervalText.value !== String(s.price_sync_interval_hours ?? '')
})

async function saveAutoSync() {
  if (autoSaving.value || !autoSyncDirty.value) return
  if (intervalInvalid(syncIntervalText.value, unifiedBounds.value)) return
  const interval = Number.parseInt(syncIntervalText.value, 10)
  autoSaving.value = true
  try {
    settings.value = await settingsApi.updateSettings({
      catalog_auto_sync_enabled: syncAuto.value,
      catalog_sync_interval_hours: interval,
      price_auto_sync_enabled: syncAuto.value,
      price_sync_interval_hours: interval,
    })
    notifySuccess('modelSync.autoSyncSaved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    autoSaving.value = false
  }
}

// ── ② 同步任务(catalog + 三价格源;清单 = 状态呈现,触发面 = 单一「立即同步全部」) ──
const tasks = computed(() => {
  if (!status.value) return []
  const catalogSource = status.value.catalog.sources.find(s => s.kind === 'models_dev')
  return [
    {
      task: 'catalog',
      id: 'models_dev',
      url: catalogSource?.url ?? EMPTY_VALUE,
      unit: '',
      enabled: catalogSource?.enabled ?? false,
      lastRunAt: catalogSource?.last_run_at ?? null,
      lastError: catalogSource?.last_error ?? null,
    },
    ...status.value.price.sources.map(s => ({
      task: s.id,
      id: s.id,
      url: s.url,
      unit: s.unit,
      enabled: true,
      lastRunAt: null,
      lastError: null as string | null,
    })),
  ]
})

async function run(task: string) {
  const result = await modelSyncApi.run(task)
  if ('price_source' in result) {
    notifySuccess('virtualModels.syncDone', {
      updated: result.updated,
      locked: result.skipped_locked,
      unmatched: result.unmatched,
    })
  }
  else {
    notifySuccess('catalog.syncDone', { n: result.updated })
  }
}

/** 令⑪:单一触发面 = 顺序跑全部任务(失败不中断,逐任务吐司如实呈现) */
async function runAll() {
  if (running.value !== null) return
  running.value = 'all'
  let failures = 0
  try {
    for (const task of tasks.value) {
      try {
        await run(task.task)
      }
      catch (e) {
        failures += 1
        notifyError(e)
      }
    }
    if (failures === 0) notifySuccess('modelSync.runAllDone', { n: tasks.value.length })
    await loadStatus()
  }
  finally {
    running.value = null
  }
}

/** 目录源启停(原 ModelCatalogPanel 同步源卡职责收拢;启停即刻生效) */
async function toggleCatalogSource(enabled: boolean) {
  try {
    await catalogApi.updateSource('models_dev', { enabled })
    notifySuccess('catalog.saved')
    await loadStatus()
  }
  catch (e) {
    notifyError(e)
  }
}

function applySettings(s: SystemSettings): void {
  settings.value = s
  syncAuto.value = s.catalog_auto_sync_enabled ?? false
  syncIntervalText.value = String(s.price_sync_interval_hours ?? s.catalog_sync_interval_hours ?? 6)
}

async function loadStatus() {
  try {
    status.value = await modelSyncApi.status()
  }
  catch (e) {
    notifyError(e)
  }
}

onMounted(async () => {
  await Promise.all([
    loadStatus(),
    (async () => {
      try {
        applySettings(await settingsApi.settings())
      }
      catch (e) {
        notifyError(e)
      }
      finally {
        loading.value = false
      }
    })(),
  ])
})
</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle data-testid="model-sync-title">{{ t('modelSync.title') }}</CardTitle>
    </CardHeader>
    <CardContent class="relative flex flex-col gap-6 text-sm">
      <LoadingOverlay :active="loading" />
      <Skeleton
        v-if="loading"
        class="h-40"
      />

      <template v-else>
        <!-- ① 自动同步(单一开关 + 单一间隔;一次写四键 = 令⑪ 元数据/价格不分轨) -->
        <div class="flex flex-col gap-3">
          <div class="flex items-center justify-between gap-3">
            <div class="flex items-center gap-3">
              <Switch
                id="model-sync-auto"
                :model-value="syncAuto"
                data-testid="model-sync-auto"
                :aria-label="t('modelSync.autoSyncEnabled')"
                @update:model-value="v => (syncAuto = v === true)"
              />
              <FieldLabel for="model-sync-auto">{{ t('modelSync.autoSyncEnabled') }}</FieldLabel>
            </div>
            <div class="flex items-center gap-2">
              <FieldLabel
                class="text-muted-foreground text-xs"
                for="model-sync-interval"
              >{{ t('modelSync.intervalHours') }}</FieldLabel>
              <Input
                id="model-sync-interval"
                v-model="syncIntervalText"
                class="w-20 font-mono"
                inputmode="numeric"
                data-testid="model-sync-interval"
              />
              <span class="text-muted-foreground text-xs">{{ unifiedBounds.min }}–{{ unifiedBounds.max }}</span>
            </div>
          </div>
          <FieldError
            v-if="intervalInvalid(syncIntervalText, unifiedBounds)"
            :errors="[t('modelSync.intervalRange', { min: unifiedBounds.min, max: unifiedBounds.max })]"
          />
          <div>
            <Button
              size="sm"
              data-testid="model-sync-save-auto"
              :disabled="autoSaving
                || !autoSyncDirty
                || intervalInvalid(syncIntervalText, unifiedBounds)"
              @click="saveAutoSync"
            >
              {{ t('consoleSettings.save') }}
            </Button>
          </div>
        </div>

        <!-- ② 同步任务(状态呈现) + 单一触发面「立即同步全部」(令⑪) -->
        <div
          v-if="status"
          class="flex flex-col gap-2"
        >
          <div class="flex items-center justify-between gap-2">
            <p class="text-muted-foreground text-xs">{{ t('modelSync.tasks') }}</p>
            <Button
              variant="outline"
              size="xs"
              :disabled="running !== null"
              data-testid="model-sync-run-all"
              @click="runAll"
            >
              <MorphIcon
                :icon="running === 'all' ? Loader2 : RefreshCw"
                reducedMotion="user"
                class="size-3.5"
                aria-hidden="true"
                :class="running === 'all' ? 'animate-spin' : ''"
                data-icon="inline-start"
              />
              {{ t('modelSync.runAll') }}
            </Button>
          </div>
          <div
            v-for="task in tasks"
            :key="task.task"
            class="flex flex-wrap items-center justify-between gap-2 rounded-md border p-3"
          >
            <div class="flex min-w-0 flex-col gap-1">
              <span class="flex items-center gap-2 font-medium">
                <span class="font-mono text-xs">{{ task.id }}</span>
                <span
                  v-if="task.unit"
                  class="text-muted-foreground text-2xs"
                >{{ task.unit }}</span>
                <Switch
                  v-if="task.task === 'catalog'"
                  :model-value="task.enabled"
                  data-testid="model-sync-catalog-source-toggle"
                  :aria-label="t('catalog.sourceToggle', { source: task.id })"
                  @update:model-value="v => toggleCatalogSource(v === true)"
                />
              </span>
              <TruncatedText
                class="font-mono text-2xs text-muted-foreground"
                :text="task.url"
              />
              <span
                v-if="task.lastError"
                class="text-destructive text-xs"
              >{{ task.lastError }}</span>
              <span
                v-if="task.lastRunAt !== null"
                class="text-muted-foreground text-2xs"
              >{{ t('virtualModels.syncLastResult') }}: {{ formatEpochSeconds(task.lastRunAt) }}</span>
            </div>
          </div>
        </div>

        <!-- ③ 价格覆盖态 -->
        <div
          v-if="status"
          class="flex flex-col gap-1"
        >
          <p class="text-muted-foreground text-xs">{{ t('modelSync.priceCoverage') }}</p>
          <KvRow :label="t('virtualModels.syncTotal')">
            <span class="tabular-nums">{{ formatNumber(status.price.total) }}</span>
          </KvRow>
          <KvRow :label="t('virtualModels.syncSynced')">
            <span class="tabular-nums">{{ formatNumber(status.price.synced) }}</span>
          </KvRow>
          <KvRow :label="t('virtualModels.syncLocked')">
            <span class="tabular-nums">{{ formatNumber(status.price.locked) }}</span>
          </KvRow>
        </div>

      </template>
    </CardContent>
  </Card>
</template>
