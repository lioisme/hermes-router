<script setup lang="ts">
/**
 * 法务页配置卡(WO-164 令⑦)。
 *
 * 隐私政策/服务条款默认停用;按语言编辑 Markdown 内容(缺失回落中文);
 * 启用前后端强制要求中文内容非空。保存走 `PATCH /admin/legal`。
 */
import { computed, onMounted, ref } from 'vue'
import { legalApi } from '@/api'
import type { LegalAdminState, LegalKind } from '@/api'
import { ALL_LANGS, t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { CARD_W } from '@/lib/cards'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Textarea } from '@/components/ui/textarea'

// 语种清单一律从 `ALL_LANGS` 派生（V63）；新增语种只改一处。
const LANGS = ALL_LANGS
type Lang = typeof LANGS[number]

function emptyContents(): Record<Lang, string> {
  return Object.fromEntries(LANGS.map(l => [l, ''])) as Record<Lang, string>
}

const kind = ref<LegalKind>('privacy')
const lang = ref<Lang>('zh')
const enabled = ref<Record<LegalKind, boolean>>({ privacy: false, terms: false })
const contents = ref<Record<LegalKind, Record<Lang, string>>>({
  privacy: emptyContents(),
  terms: emptyContents(),
})
const saving = ref(false)

const current = computed(() => contents.value[kind.value][lang.value])

function apply(state: LegalAdminState): void {
  for (const k of ['privacy', 'terms'] as const) {
    enabled.value[k] = state[k].enabled
    for (const l of LANGS) contents.value[k][l] = state[k].content[l] ?? ''
  }
}

async function load(): Promise<void> {
  try {
    apply(await legalApi.adminLegal())
  }
  catch (e) {
    notifyError(e)
  }
}

async function save(): Promise<void> {
  saving.value = true
  try {
    apply(await legalApi.updateLegal({
      privacy_enabled: enabled.value.privacy,
      terms_enabled: enabled.value.terms,
      privacy_content: contents.value.privacy,
      terms_content: contents.value.terms,
    }))
    notifySuccess('legal.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}

onMounted(load)
</script>

<template>
  <Card :class="CARD_W.settings">
    <CardHeader>
      <CardTitle>{{ t('legal.adminTitle') }}</CardTitle>
      <CardDescription>{{ t('legal.adminDesc') }}</CardDescription>
    </CardHeader>
    <CardContent class="flex flex-col gap-4">
      <Tabs
        :model-value="kind"
        @update:model-value="(v: unknown) => { kind = v as LegalKind }"
      >
        <TabsList>
          <TabsTrigger value="privacy">{{ t('legal.privacyTitle') }}</TabsTrigger>
          <TabsTrigger value="terms">{{ t('legal.termsTitle') }}</TabsTrigger>
        </TabsList>
      </Tabs>
      <div class="flex flex-wrap items-end gap-4">
        <Field orientation="horizontal">
          <Switch
            :id="`legal-${kind}-enabled`"
            :model-value="enabled[kind]"
            @update:model-value="(v: boolean) => { enabled[kind] = v }"
          />
          <FieldLabel :for="`legal-${kind}-enabled`">{{ t('legal.enable') }}</FieldLabel>
        </Field>
        <Field class="w-40">
          <FieldLabel for="legal-language">{{ t('legal.language') }}</FieldLabel>
          <Select
            :model-value="lang"
            @update:model-value="(v: unknown) => { lang = v as Lang }"
          >
            <SelectTrigger id="legal-language">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="l in LANGS"
                :key="l"
                :value="l"
              >
                {{ l }}
              </SelectItem>
            </SelectContent>
          </Select>
        </Field>
      </div>
      <Field>
        <FieldLabel for="legal-content">{{ t('legal.content') }}</FieldLabel>
        <Textarea
          id="legal-content"
          :model-value="current"
          class="min-h-64 font-mono text-xs"
          @update:model-value="(v: unknown) => { contents[kind][lang] = String(v) }"
        />
        <FieldDescription>Markdown</FieldDescription>
      </Field>
      <div>
        <Button
          :disabled="saving"
          @click="save"
        >
          {{ t('legal.save') }}
        </Button>
      </div>
    </CardContent>
  </Card>
</template>
