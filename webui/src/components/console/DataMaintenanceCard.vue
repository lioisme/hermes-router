<script setup lang="ts">
/**
 * 数据维护卡(CRAFT_V1 D15;要求⑱):
 * 备份 = POST /admin/backup 字节流下载(文件名随 Content-Disposition);
 * 恢复 = POST /admin/restore 上传 .db → 校验 → 暂存 pending → 重启生效。
 * 常驻警示:备份不含主密钥(channel_secret),跨实例恢复须同步主密钥,
 * 否则密文解密 fail-closed(§10.4 RA)。
 */
import { Download, RefreshCw, TriangleAlert, Upload } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { CARD_W } from '@/lib/cards'
import { computed, ref, watch } from 'vue'
import { notifyBatchResult, notifyError, notifySuccess } from '@/lib/notify'
import { maintenanceApi, settingsApi } from '@/api'
import type { ArchiveRunDto, ArchiveStatusDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { t } from '@/locales'
import { useConfirm } from '@/composables/useConfirm'
import { formatBytes } from '@/lib/number'
import { formatEpochSeconds } from '@/lib/format'
import { COL } from '@/lib/columns'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import {
  Empty,
  EmptyHeader,
  EmptyTitle,
} from '@/components/ui/empty'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import {
  BatchRowCheckbox,
  BatchToolbar,
  FilterBar,
  FilterSelect,
  PagerBar,
  StackTable,
  TablePanelSkeleton,
} from '@/lib/components'
import PasswordInput from '@/components/app/PasswordInput.vue'
import { Field, FieldLabel } from '@/components/ui/field'

const { ask } = useConfirm()

const backupBusy = ref(false)
const restoreBusy = ref(false)
const restoreFile = ref<File | null>(null)
/** CRAFT_V1 D15:存在未生效恢复(pending)提示;简化 = 上传成功后置位(会话内可见) */
const pendingRestart = ref(false)

// ── T13:归档管理面(状态/阈值/热行数/立即归档/最近清单)──
const archiveHandle = useAsyncData(() => maintenanceApi.archiveStatus())
const archiveStatus = computed<ArchiveStatusDto | null>(() => archiveHandle.data.value)
const archiveBusy = ref(false)

async function runArchive(): Promise<void> {
  archiveBusy.value = true
  try {
    const res = await maintenanceApi.runArchive()
    const touched = res.results.filter(r => !r.skipped && !r.error).length
    notifySuccess('dataMaintenance.archiveRunDone', { n: String(touched) })
    await Promise.all([archiveHandle.run(), runsHandle.run()])
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    archiveBusy.value = false
  }
}

// ── T7:归档文件清单(分页/筛选/批量下载/批量删除)──
const archivePage = ref(1)
const archivePageSize = ref(20)
const archiveTable = ref('all')
const archiveRunStatus = ref('all')
const runsHandle = useAsyncData(
  signal => maintenanceApi.archiveRuns({
    page: archivePage.value,
    page_size: archivePageSize.value,
    table: archiveTable.value === 'all' ? undefined : archiveTable.value,
    status: archiveRunStatus.value === 'all' ? undefined : archiveRunStatus.value,
  }, signal),
  { arrayKey: 'data' },
)
const archiveRuns = computed<ArchiveRunDto[]>(() => runsHandle.data.value?.data ?? [])
const archiveTotal = computed(() => runsHandle.data.value?.total ?? 0)
const runsBatch = useBatchSelection(() => archiveRuns.value.map(r => r.id))
watch([archiveTable, archiveRunStatus], () => {
  archivePage.value = 1
  void runsHandle.run()
})
watch(archivePage, () => { void runsHandle.run() })
watch(archivePageSize, () => {
  archivePage.value = 1
  void runsHandle.run()
})

const archiveTableOptions = computed(() => [
  { value: 'all', label: t('common.all') },
  ...(archiveStatus.value?.tables ?? []).map(tb => ({ value: tb.table, label: tb.table })),
])
const archiveStatusOptions = computed(() => [
  { value: 'all', label: t('common.all') },
  ...['exported', 'verified', 'done', 'failed'].map(s => ({ value: s, label: s })),
])

// ── T7:归档阈值(7 键;seed 一次,刷新不覆盖未保存编辑)──
const thresholdDraft = ref<Record<string, number>>({})
const thresholdsBusy = ref(false)
watch(archiveStatus, (s) => {
  if (!s || Object.keys(thresholdDraft.value).length > 0) return
  const draft: Record<string, number> = {
    archive_call_logs_rows: s.call_logs_threshold,
    archive_low_water_pct: s.low_water_pct,
    archive_batch_rows: s.batch_rows,
  }
  for (const tb of s.tables) draft[tb.settings_key] = tb.threshold
  thresholdDraft.value = draft
})

async function saveThresholds(): Promise<void> {
  thresholdsBusy.value = true
  try {
    await settingsApi.updateSettings({
      archive_call_logs_rows: thresholdDraft.value.archive_call_logs_rows,
      archive_wallet_tx_rows: thresholdDraft.value.archive_wallet_tx_rows,
      archive_ledger_rows: thresholdDraft.value.archive_ledger_rows,
      archive_outbox_rows: thresholdDraft.value.archive_outbox_rows,
      archive_quota_usage_rows: thresholdDraft.value.archive_quota_usage_rows,
      archive_low_water_pct: thresholdDraft.value.archive_low_water_pct,
      archive_batch_rows: thresholdDraft.value.archive_batch_rows,
    })
    notifySuccess('dataMaintenance.archiveSaved')
    await archiveHandle.run()
    thresholdDraft.value = {}
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    thresholdsBusy.value = false
  }
}

function saveBlob(blob: Blob, filename: string | null): void {
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = filename ?? 'archive.ndjson.gz'
  anchor.click()
  setTimeout(() => URL.revokeObjectURL(url), 0)
}

async function downloadRun(run: ArchiveRunDto): Promise<void> {
  const out = await maintenanceApi.archiveDownload(run.id)
  saveBlob(out.blob, out.filename ?? run.filename ?? null)
}

async function downloadSelected(): Promise<void> {
  const ids = [...runsBatch.selected.value] as number[]
  for (const id of ids) {
    const run = archiveRuns.value.find(r => r.id === id)
    if (!run) continue
    try {
      await downloadRun(run)
      await new Promise(resolve => setTimeout(resolve, 300))
    }
    catch (e) {
      notifyError(e)
    }
  }
}

async function deleteSelected(): Promise<void> {
  const ids = [...runsBatch.selected.value] as number[]
  if (ids.length === 0) return
  const ok = await ask({
    title: t('dataMaintenance.archiveDeleteConfirmTitle'),
    body: t('dataMaintenance.archiveDeleteConfirmBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  const result = await maintenanceApi.archiveBatchDelete(ids)
  notifyBatchResult(result)
  runsBatch.clear()
  await Promise.all([runsHandle.run(), archiveHandle.run()])
}

function onBatchAction(kind: 'enable' | 'disable' | 'delete'): void {
  if (kind === 'delete') void deleteSelected()
}

// ── PINNACLE_V1 D0:主密钥轮换(仅初始管理员;四密文域重密封)──
const rotateBusy = ref(false)
const rotateOld = ref('')
const rotateNew = ref('')

/** CSPRNG 32 字节 → 64 位小写 hex(与后端 generate_hex_secret 同形态) */
function generateNewSecret(): void {
  rotateNew.value = Array.from(crypto.getRandomValues(new Uint8Array(32)), b => b.toString(16).padStart(2, '0')).join('')
}

async function rotate(): Promise<void> {
  if (!rotateOld.value || !rotateNew.value) return
  const ok = await ask({
    title: t('dataMaintenance.rotateConfirmTitle'),
    body: t('dataMaintenance.rotateConfirmBody'),
    confirmText: t('common.confirm'),
    destructive: true,
  })
  if (!ok) return
  rotateBusy.value = true
  try {
    const res = await maintenanceApi.rotateMasterSecret(rotateOld.value.trim(), rotateNew.value.trim())
    rotateOld.value = ''
    rotateNew.value = ''
    notifySuccess(res.file_synced ? 'dataMaintenance.rotateDoneFile' : 'dataMaintenance.rotateDoneEnv')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    rotateBusy.value = false
  }
}

async function backup(): Promise<void> {
  backupBusy.value = true
  try {
    // PINNACLE_V1 D6·F11:api 门面收口(卡内直 http 旁路退役;文件名随头)
    const { blob, filename } = await maintenanceApi.backup()
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    // 要求⑥(OV2-4a):文件名零产品字面量(服务端 content-disposition 为准,此处仅兜底)
    a.download = filename ?? 'backup.db'
    a.click()
    URL.revokeObjectURL(url)
    notifySuccess('dataMaintenance.backupDone')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    backupBusy.value = false
  }
}

function onFileChange(e: Event): void {
  const files = (e.target as HTMLInputElement).files
  restoreFile.value = files?.[0] ?? null
}

async function restore(): Promise<void> {
  const file = restoreFile.value
  if (!file) return
  const ok = await ask({
    title: t('dataMaintenance.restoreConfirmTitle'),
    body: t('dataMaintenance.restoreConfirmBody'),
    confirmText: t('common.confirm'),
    destructive: true,
  })
  if (!ok) return
  restoreBusy.value = true
  try {
    const resp = await maintenanceApi.restore(file)
    pendingRestart.value = resp.status === 'pending_restart'
    restoreFile.value = null
    notifySuccess('dataMaintenance.restoreStaged')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    restoreBusy.value = false
  }
}
</script>

<template>
  <Card :class="CARD_W.settings">
    <CardHeader>
      <CardTitle class="flex items-center gap-2 text-base">
        <span>{{ t('dataMaintenance.title') }}</span>
      </CardTitle>
      <CardDescription>{{ t('dataMaintenance.subtitle') }}</CardDescription>
    </CardHeader>
    <CardContent class="flex flex-col gap-4">
      <Alert variant="destructive">
        <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
        <AlertDescription>{{ t('dataMaintenance.masterKeyWarning') }}</AlertDescription>
      </Alert>

      <Alert v-if="pendingRestart">
        <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
        <AlertDescription>{{ t('dataMaintenance.pendingRestart') }}</AlertDescription>
      </Alert>

      <Field>
        <Button
          variant="outline"
          size="sm"
          :disabled="backupBusy"
          @click="backup"
        >
          <MorphIcon :icon="Download" reducedMotion="user" data-icon="inline-start" />
          {{ t('dataMaintenance.backupAction') }}
        </Button>
      </Field>

      <Field>
        <div class="form-row">
          <div class="flex-1">
            <Input
              type="file"
              accept=".db"
              :aria-label="t('dataMaintenance.restoreAction')"
              :disabled="restoreBusy"
              @change="onFileChange"
            />
          </div>
          <Button
            variant="outline"
            size="sm"
            class="self-end"
            :disabled="restoreBusy || !restoreFile"
            @click="restore"
          >
            <MorphIcon :icon="Upload" reducedMotion="user" data-icon="inline-start" />
            {{ t('dataMaintenance.restoreAction') }}
          </Button>
        </div>
      </Field>

      <!-- T13/T7:数据自动归档(按表阈值;到阈值才触发;账本表仅冷备不删) -->
      <Field>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-sm font-medium">{{ t('dataMaintenance.archiveTitle') }}</span>
          <div class="flex flex-wrap gap-2">
            <Button
              variant="outline"
              size="sm"
              :disabled="thresholdsBusy"
              data-testid="dm-archive-save"
              @click="saveThresholds"
            >
              {{ t('dataMaintenance.archiveSaveThresholds') }}
            </Button>
            <Button
              variant="outline"
              size="sm"
              :disabled="archiveBusy"
              data-testid="dm-archive-run"
              @click="runArchive"
            >
              <MorphIcon :icon="RefreshCw" reducedMotion="user" data-icon="inline-start" />
              {{ t('dataMaintenance.archiveRun') }}
            </Button>
          </div>
        </div>
        <template v-if="archiveStatus">
          <p class="text-xs text-muted-foreground" data-testid="dm-archive-summary">
            {{ t('dataMaintenance.archiveHotCallLogs', { n: String(archiveStatus.call_logs_hot_rows) }) }}
            {{ t('dataMaintenance.archiveLowWater', { n: String(archiveStatus.low_water_pct) }) }}
            {{ t('dataMaintenance.archiveBatch', { n: String(archiveStatus.batch_rows) }) }}
          </p>
          <div class="grid gap-2 sm:grid-cols-2" data-testid="dm-archive-thresholds">
            <label
              v-for="tb in archiveStatus.tables"
              :key="tb.settings_key"
              class="flex items-center justify-between gap-2 text-xs"
            >
              <span class="font-mono">{{ tb.table }}</span>
              <Input
                type="number"
                class="w-28"
                :aria-label="tb.table"
                :model-value="String(thresholdDraft[tb.settings_key] ?? tb.threshold)"
                @update:model-value="(v: string | number) => { thresholdDraft[tb.settings_key] = Number(v) }"
              />
            </label>
            <label class="flex items-center justify-between gap-2 text-xs">
              <span>{{ t('dataMaintenance.archiveLowWaterLabel') }}</span>
              <Input
                type="number"
                class="w-28"
                :aria-label="t('dataMaintenance.archiveLowWaterLabel')"
                :model-value="String(thresholdDraft.archive_low_water_pct ?? archiveStatus.low_water_pct)"
                @update:model-value="(v: string | number) => { thresholdDraft.archive_low_water_pct = Number(v) }"
              />
            </label>
            <label class="flex items-center justify-between gap-2 text-xs">
              <span>{{ t('dataMaintenance.archiveBatchLabel') }}</span>
              <Input
                type="number"
                class="w-28"
                :aria-label="t('dataMaintenance.archiveBatchLabel')"
                :model-value="String(thresholdDraft.archive_batch_rows ?? archiveStatus.batch_rows)"
                @update:model-value="(v: string | number) => { thresholdDraft.archive_batch_rows = Number(v) }"
              />
            </label>
            <label class="flex items-center justify-between gap-2 text-xs">
              <span class="font-mono">call_logs</span>
              <Input
                type="number"
                class="w-28"
                :aria-label="'call_logs'"
                :model-value="String(thresholdDraft.archive_call_logs_rows ?? archiveStatus.call_logs_threshold)"
                @update:model-value="(v: string | number) => { thresholdDraft.archive_call_logs_rows = Number(v) }"
              />
            </label>
          </div>
        </template>
      </Field>

      <!-- T7:归档文件(全量清单 + 批量下载/删除) -->
      <Field>
        <span class="text-sm font-medium">{{ t('dataMaintenance.archiveManageTitle') }}</span>
        <FilterBar>
          <FilterSelect
            v-model="archiveTable"
            :options="archiveTableOptions"
            :label="t('dataMaintenance.archiveFilterTable')"
            width="w-full justify-between font-normal sm:w-40"
            testid="dm-archive-table-filter"
          />
          <FilterSelect
            v-model="archiveRunStatus"
            :options="archiveStatusOptions"
            :label="t('dataMaintenance.archiveFilterStatus')"
            width="w-full justify-between font-normal sm:w-32"
            testid="dm-archive-status-filter"
          />
        </FilterBar>
        <BatchToolbar
          v-if="archiveRuns.length > 0"
          :count="runsBatch.count.value"
          :busy="runsHandle.loading.value"
          downloadable
          @action="onBatchAction"
          @download="downloadSelected"
          @clear="runsBatch.clear()"
        />
        <TablePanelSkeleton
          v-if="runsHandle.phase.value === 'loading'"
          bare
          :gap="4"
          :rows="archivePageSize"
        />
        <Empty
          v-else-if="runsHandle.error.value"
          class="py-8"
        >
          <EmptyHeader>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <Empty
          v-else-if="archiveRuns.length === 0"
          class="py-8"
          data-testid="dm-archive-empty"
        >
          <EmptyHeader>
            <EmptyTitle>{{ t('dataMaintenance.archiveEmpty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <template v-else>
          <div data-testid="dm-archive-runs">
            <StackTable :caption="t('dataMaintenance.archiveManageTitle')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.check.cls">
                    <Checkbox
                      :model-value="runsBatch.allSelected.value || (runsBatch.someSelected.value ? 'indeterminate' : false)"
                      :aria-label="t('batch.selectAll')"
                      :disabled="runsHandle.loading.value"
                      data-testid="dm-archive-select-all"
                      @update:model-value="runsBatch.toggleAll()"
                    />
                  </TableHead>
                  <TableHead :class="COL.text.cls">{{ t('dataMaintenance.archiveColFile') }}</TableHead>
                  <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('dataMaintenance.archiveColRange') }}</TableHead>
                  <TableHead :class="COL.num.cls" data-col-priority="secondary">{{ t('dataMaintenance.archiveColSize') }}</TableHead>
                  <TableHead :class="COL.badge.cls">{{ t('common.status') }}</TableHead>
                  <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('common.createdAt') }}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow
                  v-for="run in archiveRuns"
                  :key="run.id"
                  v-memo="[run, runsBatch.selected.value.has(run.id), runsHandle.loading.value]"
                >
                  <TableCell :class="COL.check.cls">
                    <BatchRowCheckbox
                      :ids="runsBatch.selected.value"
                      :id="run.id"
                      :label="run.filename"
                      :disabled="runsHandle.loading.value"
                      @toggle="runsBatch.toggle(run.id)"
                    />
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <div class="flex min-w-0 flex-col">
                      <Button
                        variant="link"
                        size="sm"
                        class="h-auto min-w-0 justify-start p-0 font-mono text-xs"
                        :disabled="!run.file_exists"
                        data-testid="dm-archive-download"
                        @click="downloadRun(run)"
                      >
                        <span class="truncate">{{ run.filename }}</span>
                      </Button>
                      <span
                        class="truncate font-mono text-2xs text-muted-foreground"
                        :aria-label="t('dataMaintenance.archiveColChecksum')"
                      >
                        {{ run.checksum ? run.checksum.slice(0, 16) + '…' : '—' }}
                        <template v-if="!run.file_exists"> · {{ t('dataMaintenance.archiveFileMissing') }}</template>
                      </span>
                    </div>
                  </TableCell>
                  <TableCell :class="COL.text.cls">
                    <span class="font-mono text-xs tabular-nums">{{ run.min_id }}–{{ run.max_id }}</span>
                  </TableCell>
                  <TableCell :class="COL.num.cls">
                    <span class="tabular-nums">{{ formatBytes(run.bytes) }}</span>
                  </TableCell>
                  <TableCell :class="COL.badge.cls">
                    <span class="font-mono text-xs">{{ run.status }}</span>
                  </TableCell>
                  <TableCell :class="COL.datetime.cls">{{ formatEpochSeconds(run.created_at) }}</TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              v-model:page="archivePage"
              v-model:page-size="archivePageSize"
              :persist-page-size="false"
              :total="archiveTotal"
            />
          </div>
        </template>
      </Field>

      <!-- PINNACLE_V1 D0:主密钥轮换(四密文域重密封;仅初始管理员) -->
      <Field>
        <FieldLabel for="dm-rotate-old">{{ t('dataMaintenance.rotateOldLabel') }}</FieldLabel>
        <PasswordInput
          id="dm-rotate-old"
          v-model="rotateOld"
          autocomplete="off"
        />
      </Field>
      <Field>
        <FieldLabel for="dm-rotate-new">{{ t('dataMaintenance.rotateNewLabel') }}</FieldLabel>
        <div class="form-row">
          <div class="flex-1">
            <PasswordInput
              id="dm-rotate-new"
              v-model="rotateNew"
              autocomplete="new-password"
            />
          </div>
          <Button class="self-end" variant="outline" size="sm" :disabled="rotateBusy" @click="generateNewSecret">
            {{ t('dataMaintenance.rotateGenerate') }}
          </Button>
        </div>
      </Field>
      <Field>
        <Button
          variant="outline"
          size="sm"
          :disabled="rotateBusy || !rotateOld || !rotateNew"
          @click="rotate"
        >
          <MorphIcon :icon="RefreshCw" reducedMotion="user" data-icon="inline-start" />
          {{ t('dataMaintenance.rotateAction') }}
        </Button>
      </Field>
    </CardContent>
  </Card>
</template>
