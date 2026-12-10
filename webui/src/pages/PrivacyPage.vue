<script setup lang="ts">
/** 隐私政策(WO-164 令⑦;默认停用,管理员启用并配置内容后可达)。 */
import { watch } from 'vue'
import AuthShell from '@/components/layout/AuthShell.vue'
import { LegalDocument } from '@/lib/components'
import { legalApi } from '@/api'
import type { LegalPublicDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { lang, t } from '@/locales'

const handle = useAsyncData<LegalPublicDto>(
  signal => legalApi.publicLegal('privacy', lang.value, signal),
)
watch(lang, () => { void handle.run() })
</script>

<template>
  <AuthShell wide brand-to="/">
    <div class="mx-auto w-full max-w-3xl">
      <LegalDocument
        :title="t('legal.privacyTitle')"
        :content="handle.data.value?.content ?? ''"
        :disabled="!!handle.error.value"
        :loading="handle.phase.value === 'loading'"
      />
    </div>
  </AuthShell>
</template>
