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
import { ref } from 'vue'
import { notifyError, notifySuccess } from '@/lib/notify'
import { maintenanceApi } from '@/api'
import { t } from '@/locales'
import { useConfirm } from '@/composables/useConfirm'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import PasswordInput from '@/components/app/PasswordInput.vue'
import { Field, FieldLabel } from '@/components/ui/field'

const { ask } = useConfirm()

const backupBusy = ref(false)
const restoreBusy = ref(false)
const restoreFile = ref<File | null>(null)
/** CRAFT_V1 D15:存在未生效恢复(pending)提示;简化 = 上传成功后置位(会话内可见) */
const pendingRestart = ref(false)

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
