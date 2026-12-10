<script setup lang="ts">
/**
 * 模型元数据应用卡(WO-164 令④)。
 *
 * 唯一匹配才写(上下文/最大输出/模态),锁行跳过;歧义/未匹配逐条呈现,
 * 保证「不误配、不漏配」可审计。取数 = `POST /admin/model-sync/metadata/run`。
 */
import { ref } from 'vue'
import { modelSyncApi } from '@/api'
import type { ModelMetadataSyncReport } from '@/api'
import { t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'

const running = ref(false)
const report = ref<ModelMetadataSyncReport | null>(null)

async function run(): Promise<void> {
  running.value = true
  try {
    report.value = await modelSyncApi.runMetadata()
    notifySuccess('modelSync.metadataDone', { n: report.value.applied })
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    running.value = false
  }
}
</script>

<template>
  <Card data-settings-keys="metadata_sync_locked">
    <CardHeader>
      <CardTitle>{{ t('modelSync.metadataTitle') }}</CardTitle>
      <CardDescription>{{ t('modelSync.metadataDesc') }}</CardDescription>
    </CardHeader>
    <CardContent class="flex flex-col gap-3">
      <div>
        <Button
          :disabled="running"
          @click="run"
        >
          {{ t('modelSync.metadataRun') }}
        </Button>
      </div>
      <template v-if="report">
        <div class="grid grid-cols-2 gap-2 text-xs sm:grid-cols-5">
          <div>{{ t('modelSync.metadataMatched') }}: {{ report.matched }}</div>
          <div>{{ t('modelSync.metadataApplied') }}: {{ report.applied }}</div>
          <div>{{ t('modelSync.metadataAmbiguous') }}: {{ report.ambiguous }}</div>
          <div>{{ t('modelSync.metadataUnmatched') }}: {{ report.unmatched }}</div>
          <div>{{ t('modelSync.metadataLocked') }}: {{ report.skipped_locked }}</div>
        </div>
        <div
          v-if="report.samples.length"
          class="max-h-64 overflow-auto rounded border border-border/60"
        >
          <div
            v-for="s in report.samples"
            :key="`${s.model}-${s.status}`"
            class="flex flex-wrap items-center gap-2 border-b border-border/60 px-2 py-1 text-xs last:border-0"
          >
            <Badge variant="secondary">
              {{ s.status === 'no_route' ? t('modelSync.metadataNoRoute') : s.status }}
            </Badge>
            <span class="font-mono">{{ s.model }}</span>
            <span
              v-if="s.anchor"
              class="text-muted-foreground"
            >{{ s.anchor }}</span>
            <span
              v-if="s.catalog_ids.length"
              class="text-muted-foreground"
            >{{ s.catalog_ids.join(', ') }}</span>
          </div>
        </div>
      </template>
    </CardContent>
  </Card>
</template>
