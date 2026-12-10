<script setup lang="ts">
/**
 * 调试模式卡(WO-164 令③)。
 *
 * 开关 + 三阈值 + 已存用量 + 清空 + 最近报文列表/详情。设置走专用
 * `/admin/debug/*`(写后服务端快照热换,无需重启);列表只出元数据,
 * 详情按需取原文。风险提示常驻(完整保留敏感头 = 业主裁决)。
 */
import { onMounted, ref } from 'vue'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { NumberInput, SettingsSwitchRow } from '@/lib/components'
import { CARD_W } from '@/lib/cards'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { formatEpochSeconds } from '@/lib/format'
import { t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { usageAdminApi } from '@/api'
import { useConfirm } from '@/composables/useConfirm'
import type { DebugCaptureDetail, DebugCaptureMeta, DebugCaptureStatus } from '@/api'
import { Field, FieldLabel } from '@/components/ui/field'

const { ask } = useConfirm()
const status = ref<DebugCaptureStatus | null>(null)
const rows = ref<DebugCaptureMeta[]>([])
const saving = ref(false)
const enabled = ref(false)
const limit = ref<number | undefined>(500)
const bodyMax = ref<number | undefined>(8192)
const totalMb = ref<number | undefined>(512)
const detail = ref<DebugCaptureDetail | null>(null)
const detailOpen = ref(false)

function applyStatus(s: DebugCaptureStatus): void {
  status.value = s
  enabled.value = s.enabled
  limit.value = s.limit
  bodyMax.value = s.body_max_kb
  totalMb.value = s.total_mb
}

async function load(): Promise<void> {
  try {
    const s = await usageAdminApi.debugStatus()
    applyStatus(s)
    const list = await usageAdminApi.debugCaptures({ limit: 20 })
    rows.value = list.data
  }
  catch (e) {
    notifyError(e)
  }
}

async function save(): Promise<void> {
  saving.value = true
  try {
    const s = await usageAdminApi.debugSettings({
      enabled: enabled.value,
      limit: limit.value,
      body_max_kb: bodyMax.value,
      total_mb: totalMb.value,
    })
    applyStatus(s)
    notifySuccess('debugCapture.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}

async function cleanup(): Promise<void> {
  const ok = await ask({
    title: t('debugCapture.cleanup'),
    body: t('debugCapture.risk'),
    confirmText: t('debugCapture.cleanup'),
    destructive: true,
  })
  if (!ok) return
  try {
    const res = await usageAdminApi.debugCleanup()
    notifySuccess('debugCapture.cleanupDone', { n: res.deleted })
    await load()
  }
  catch (e) {
    notifyError(e)
  }
}

async function open(item: DebugCaptureMeta): Promise<void> {
  try {
    detail.value = await usageAdminApi.debugCapture(item.request_id)
    detailOpen.value = true
  }
  catch (e) {
    notifyError(e)
  }
}

function pretty(value: unknown): string {
  return JSON.stringify(value, null, 2)
}

onMounted(load)
</script>

<template>
  <Card
    :class="CARD_W.settings"
    data-settings-keys="debug_capture_enabled debug_capture_limit debug_capture_body_max_kb debug_capture_total_mb"
  >
    <CardHeader>
      <CardTitle>{{ t('debugCapture.title') }}</CardTitle>
      <CardDescription>{{ t('debugCapture.intro') }}</CardDescription>
    </CardHeader>
    <CardContent class="flex flex-col gap-4">
      <SettingsSwitchRow
        :label="t('debugCapture.enabled')"
        :checked="enabled"
        @update:checked="(v: boolean) => { enabled = v }"
      />
      <div class="grid gap-3 sm:grid-cols-3">
        <Field>
          <FieldLabel for="debug-capture-limit">{{ t('debugCapture.limit') }}</FieldLabel>
          <NumberInput
            id="debug-capture-limit"
            v-model="limit"
            :min="1"
            :max="5000"
          />
        </Field>
        <Field>
          <FieldLabel for="debug-capture-body-max">{{ t('debugCapture.bodyMax') }}</FieldLabel>
          <NumberInput
            id="debug-capture-body-max"
            v-model="bodyMax"
            :min="16"
            :max="8192"
          />
        </Field>
        <Field>
          <FieldLabel for="debug-capture-total">{{ t('debugCapture.total') }}</FieldLabel>
          <NumberInput
            id="debug-capture-total"
            v-model="totalMb"
            :min="16"
            :max="4096"
          />
        </Field>
      </div>
      <Alert>
        <AlertDescription>{{ t('debugCapture.risk') }}</AlertDescription>
      </Alert>
      <div class="flex flex-wrap items-center gap-3">
        <Button
          :disabled="saving"
          @click="save"
        >
          {{ t('debugCapture.save') }}
        </Button>
        <span class="text-xs text-muted-foreground">
          {{ t('debugCapture.usage', { count: status?.count ?? 0, size: `${((status?.bytes ?? 0) / 1024 / 1024).toFixed(2)} MB` }) }}
        </span>
        <Button
          variant="outline"
          @click="cleanup"
        >
          {{ t('debugCapture.cleanup') }}
        </Button>
      </div>
      <div class="flex flex-col">
        <p
          v-if="rows.length === 0"
          class="py-6 text-center text-sm text-muted-foreground"
        >
          {{ t('debugCapture.empty') }}
        </p>
        <div
          v-for="item in rows"
          :key="item.id"
          class="flex items-center justify-between gap-3 border-b border-border/60 py-2 last:border-0"
        >
          <div class="min-w-0">
            <div class="truncate font-mono text-xs">
              {{ item.method }} {{ item.path }}
            </div>
            <div class="text-xs text-muted-foreground">
              {{ formatEpochSeconds(item.created_at) }} · {{ item.status }} ·
              {{ `${(item.body_bytes / 1024).toFixed(1)} KB` }}
              <span v-if="item.request_truncated || item.response_truncated"> · {{ t('debugCapture.truncated') }}</span>
            </div>
          </div>
          <Button
            size="sm"
            variant="ghost"
            @click="open(item)"
          >
            {{ t('debugCapture.view') }}
          </Button>
        </div>
      </div>
    </CardContent>
  </Card>

  <Dialog v-model:open="detailOpen">
    <DialogContent :class="DIALOG_WIDTH['3xl']">
      <DialogHeader>
        <DialogTitle>{{ t('debugCapture.detailTitle') }}</DialogTitle>
      </DialogHeader>
      <div
        v-if="detail"
        class="flex max-h-[70vh] flex-col gap-4 overflow-y-auto text-xs"
      >
        <div>
          <div class="mb-1 font-medium">{{ t('debugCapture.request') }} · {{ t('debugCapture.headers') }}</div>
          <pre class="max-h-40 overflow-auto rounded bg-muted p-2">{{ pretty(detail.request_headers) }}</pre>
        </div>
        <div>
          <div class="mb-1 font-medium">{{ t('debugCapture.request') }} · {{ t('debugCapture.body') }}</div>
          <pre class="max-h-60 overflow-auto whitespace-pre-wrap rounded bg-muted p-2">{{ detail.request_body }}</pre>
        </div>
        <div>
          <div class="mb-1 font-medium">{{ t('debugCapture.response') }} · {{ t('debugCapture.headers') }}</div>
          <pre class="max-h-40 overflow-auto rounded bg-muted p-2">{{ pretty(detail.response_headers) }}</pre>
        </div>
        <div>
          <div class="mb-1 font-medium">{{ t('debugCapture.response') }} · {{ t('debugCapture.body') }}</div>
          <pre class="max-h-60 overflow-auto whitespace-pre-wrap rounded bg-muted p-2">{{ detail.response_body }}</pre>
        </div>
      </div>
    </DialogContent>
  </Dialog>
</template>
