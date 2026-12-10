<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import { Eye, Send } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { mailApi } from '@/api'
import type { MailTemplatePreviewDto, MailTemplateSetDto, MailTemplateSlotDto } from '@/api'
import { t, type MessageKey } from '@/locales'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardAction,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { CardSkeleton } from '@/lib/components'
import { Textarea } from '@/components/ui/textarea'
import { notifyError, notifySuccess } from '@/lib/notify'
import { PageHeader } from '@/lib/components'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { Field, FieldDescription, FieldGroup, FieldLabel, FieldTitle } from '@/components/ui/field'

type Purpose = 'register' | 'rebind_email' | 'password_reset'
type Locale = 'zh' | 'en'

// NEXUS_V2 D9:动态键家族静态化(键闭集 = TS Record;i18n 存在性门禁覆盖)
const PURPOSE_LABEL: Record<Purpose, MessageKey> = {
  register: 'mailTemplates.purpose_register',
  rebind_email: 'mailTemplates.purpose_rebind',
  password_reset: 'mailTemplates.purpose_reset',
}
const LOCALE_LABEL: Record<Locale, MessageKey> = {
  zh: 'mailTemplates.locale_zh',
  en: 'mailTemplates.locale_en',
}

const SLOTS: Array<{ purpose: Purpose, locale: Locale }> = [
  { purpose: 'register', locale: 'zh' },
  { purpose: 'register', locale: 'en' },
  { purpose: 'rebind_email', locale: 'zh' },
  { purpose: 'rebind_email', locale: 'en' },
  { purpose: 'password_reset', locale: 'zh' },
  { purpose: 'password_reset', locale: 'en' },
]

const route = useRoute()
const setId = Number(route.params.id)

const loadedOnce = ref(false)
// WO-166 令④:首帧即骨架
const loading = ref(true)
const set = ref<MailTemplateSetDto | null>(null)
const slots = ref<Record<string, { subject: string, html: string, txt: string }>>({})
const savingSlot = ref<string | null>(null)

function slotKey(p: string, l: string): string {
  return `${p}:${l}`
}

function normalize(v: string | null | undefined): string {
  return v ?? ''
}

async function load() {
  loading.value = true
  try {
    const s = await mailApi.mailTemplateSet(setId)
    set.value = s
    const next: typeof slots.value = {}
    for (const slot of SLOTS) {
      const found: MailTemplateSlotDto | undefined = s.templates?.find(
        (t2: MailTemplateSlotDto) => t2.purpose === slot.purpose && t2.locale === slot.locale,
      )
      next[slotKey(slot.purpose, slot.locale)] = {
        subject: normalize(found?.subject),
        html: normalize(found?.html),
        txt: normalize(found?.txt),
      }
    }
    slots.value = next
    loadedOnce.value = true
  }
  catch (e) {
    // ZENITH D2:只读加载失败 → toast + 中性空态重试(错误细节不上页面)
    notifyError(e)
  }
  finally {
    loading.value = false
  }
}

void load()

const coveredCount = computed(() => SLOTS.filter((s) => {
  const d = slots.value[slotKey(s.purpose, s.locale)]
  return d && (d.subject.trim() || d.html.trim() || d.txt.trim())
}).length)

// ── 槽位保存 ────────────────────────────────────────────────────────────────

function clean(v: string): string | null {
  return v.trim() ? v : null
}

async function saveSlot(slot: { purpose: Purpose, locale: Locale }) {
  const key = slotKey(slot.purpose, slot.locale)
  const draft = slots.value[key]
  if (!draft) return
  savingSlot.value = key
  try {
    const updated = await mailApi.upsertMailTemplateSlot(setId, {
      purpose: slot.purpose,
      locale: slot.locale,
      subject: clean(draft.subject),
      html: clean(draft.html),
      txt: clean(draft.txt),
    })
    set.value = updated
    notifySuccess('mailTemplates.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    savingSlot.value = null
  }
}

// ── 预览 / 试发 ─────────────────────────────────────────────────────────────

const previewSlot = ref<{ purpose: Purpose, locale: Locale } | null>(null)
const previewBusy = ref(false)
const previewData = ref<MailTemplatePreviewDto | null>(null)

async function openPreview(slot: { purpose: Purpose, locale: Locale }) {
  previewSlot.value = slot
  previewData.value = null
}

async function runPreview() {
  const slot = previewSlot.value
  if (!slot) return
  previewBusy.value = true
  try {
    previewData.value = await mailApi.previewMailTemplateSet(setId, {
      purpose: slot.purpose,
      locale: slot.locale,
    })
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    previewBusy.value = false
  }
}

/** 从内置文案起步:预览当前合并结果回填当前卡(ORBIT_V1 D13) */
async function startFromBuiltin(slot: { purpose: Purpose, locale: Locale }) {
  const key = slotKey(slot.purpose, slot.locale)
  previewSlot.value = slot
  previewBusy.value = true
  try {
    const merged = await mailApi.previewMailTemplateSet(setId, {
      purpose: slot.purpose,
      locale: slot.locale,
    })
    const draft = slots.value[key]
    if (draft) {
      draft.subject = draft.subject.trim() ? draft.subject : merged.subject
      draft.html = draft.html.trim() ? draft.html : merged.html
      draft.txt = draft.txt.trim() ? draft.txt : merged.text
    }
    notifySuccess('mailTemplates.builtinCopied')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    previewBusy.value = false
  }
}

const testOpen = ref(false)
const testSlot = ref<{ purpose: Purpose, locale: Locale } | null>(null)
const testTo = ref('')
const testBusy = ref(false)

async function openTest(slot: { purpose: Purpose, locale: Locale }) {
  testSlot.value = slot
  testTo.value = ''
  testOpen.value = true
}

async function runTest() {
  const slot = testSlot.value
  if (!slot) return
  testBusy.value = true
  try {
    const r = await mailApi.testMailTemplateSet(setId, {
      purpose: slot.purpose,
      locale: slot.locale,
      to: testTo.value.trim() || undefined,
    })
    notifySuccess('mailTemplates.testSendSuccess', { via: r.via, to: r.recipient })
    testOpen.value = false
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    testBusy.value = false
  }
}

function purposeLabel(p: Purpose): string {
  // NEXUS_V2 D9:动态拼接改静态映射 —— Record 键闭集由 TS 把关(后端扩槽
  // 时编译期即断),i18n 字面量存在性门禁直接覆盖,键名永不直穿
  return t(PURPOSE_LABEL[p])
}

function localeLabel(l: Locale): string {
  return t(LOCALE_LABEL[l])
}
</script>

<template>
  <!-- HORIZON D1:gutter 单源(AppShell main 自带 --gutter-page),页面根禁重复 padding -->
  <div class="flex flex-col gap-6">
    <!-- 历史任务书 D4/V-016:页题走官方 `PageHeader`(text-2xl 单源),
         手搓 `<h1 class="text-xl">` 与全站页题差一档。徽标行移进 actions 槽。 -->
    <PageHeader
      back-to="/console/mail/assets"
      :title="set?.name ?? t('mailTemplates.editTitle')"
      :subtitle="set?.description"
      :loading="loading"
    >
      <template #actions>
        <!-- GRANITE_V1 D7:单活 activate/deactivate 退役(场景绑定在列表页统一管理) -->
        <Badge
          v-for="p in set?.bound_purposes ?? []"
          :key="p"
          variant="secondary"
        >
          {{ t(`mailTemplates.purpose.${p}` as MessageKey) }}
        </Badge>
        <Badge
          v-if="(set?.bound_purposes?.length ?? 0) === 0"
          variant="outline"
        >
          {{ t('mailTemplates.unbound') }}
        </Badge>
      </template>
    </PageHeader>

    <div
      v-if="!loadedOnce && loading"
      class="flex flex-col gap-3"
    >
      <CardSkeleton v-for="i in 3" :key="i" :rows="3" />
    </div>

    <!-- ZENITH D2 建;UNTRITRIUM 批2 令⑦改判:只读加载失败 = 中性错误空态卡(禁重试钮;错误细节不上页面) -->
    <Card v-else-if="!loadedOnce">
      <CardContent class="text-muted-foreground flex flex-col items-center gap-3 py-10 text-sm">
        <span>{{ t('common.loadingError') }}</span>
      </CardContent>
    </Card>

    <template v-else>
      <!-- URANIUM D1(令①):覆盖率状态行入卡 -->
      <Card>
        <CardContent class="py-2">
          <div class="text-muted-foreground flex items-center justify-between text-sm">
            <span>{{ t('mailTemplates.coverage', { covered: coveredCount }) }}</span>
          </div>
        </CardContent>
      </Card>

      <div class="grid gap-4 xl:grid-cols-2">
        <Card
          v-for="slot in SLOTS"
          :key="slotKey(slot.purpose, slot.locale)"
        >
          <!-- PALLADIUM D5(V80):卡头控件走官方 CardAction 槽;旧臂只盯单一前缀,
               这类复合写法一直逃逸(收紧 IR-08a 后本处即天然负控)。 -->
          <CardHeader>
            <CardTitle>
              {{ purposeLabel(slot.purpose) }} · {{ localeLabel(slot.locale) }}
            </CardTitle>
            <CardAction class="flex items-center justify-end gap-1.5">
              <Button
                variant="ghost"
                size="sm"
                :disabled="previewBusy"
                @click="startFromBuiltin(slot)"
              >
                {{ t('mailTemplates.builtinCopy') }}
              </Button>
              <Button
                variant="outline"
                size="sm"
                @click="openPreview(slot)"
              >
                <MorphIcon :icon="Eye" reducedMotion="user" data-icon="inline-start" />
                {{ t('mailTemplates.preview') }}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                @click="openTest(slot)"
              >
                <MorphIcon :icon="Send" reducedMotion="user" data-icon="inline-start" />
                {{ t('mailTemplates.testSend') }}
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent class="flex flex-col gap-3">
            <Field>
              <FieldLabel :for="`mt-${slotKey(slot.purpose, slot.locale)}-subject`">{{ t('mailTemplates.fieldSubject') }}</FieldLabel>
              <Input
                :id="`mt-${slotKey(slot.purpose, slot.locale)}-subject`"
                v-model="slots[slotKey(slot.purpose, slot.locale)]!.subject"
                :placeholder="t('mailTemplates.fieldFallbackPlaceholder')"
                class="font-mono"
              />
            </Field>
            <Field>
              <FieldLabel :for="`mt-${slotKey(slot.purpose, slot.locale)}-html`">{{ t('mailTemplates.fieldHtml') }}</FieldLabel>
              <Textarea
                :id="`mt-${slotKey(slot.purpose, slot.locale)}-html`"
                v-model="slots[slotKey(slot.purpose, slot.locale)]!.html"
                :placeholder="t('mailTemplates.fieldFallbackPlaceholder')"
                class="min-h-32 font-mono text-xs"
              />
              <FieldDescription>{{ t('mailTemplates.varsReference') }}</FieldDescription>
            </Field>
            <Field>
              <FieldLabel :for="`mt-${slotKey(slot.purpose, slot.locale)}-txt`">{{ t('mailTemplates.fieldTxt') }}</FieldLabel>
              <Textarea
                :id="`mt-${slotKey(slot.purpose, slot.locale)}-txt`"
                v-model="slots[slotKey(slot.purpose, slot.locale)]!.txt"
                :placeholder="t('mailTemplates.fieldFallbackPlaceholder')"
                class="min-h-20 font-mono text-xs"
              />
            </Field>
            <div class="flex justify-end">
              <Button
                size="sm"
                :disabled="savingSlot === slotKey(slot.purpose, slot.locale)"
                @click="saveSlot(slot)"
              >
                {{ t('common.save') }}
              </Button>
            </div>
          </CardContent>
        </Card>
      </div>

      <!-- 预览 Dialog:沙箱 iframe(无 allow-scripts)+ 主题/文本并列 -->
      <Dialog
        :open="previewSlot !== null"
        @update:open="(v: boolean) => { if (!v) previewSlot = null }"
      >
        <DialogContent :class="DIALOG_WIDTH['3xl']">
          <DialogHeader>
            <DialogTitle>
              {{ t('mailTemplates.previewTitle') }}
              <template v-if="previewSlot">
                · {{ purposeLabel(previewSlot.purpose) }} · {{ localeLabel(previewSlot.locale) }}
              </template>
            </DialogTitle>
          </DialogHeader>
          <div
            v-if="previewSlot && !previewData"
            class="flex justify-center py-4"
          >
            <Button
              :disabled="previewBusy"
              @click="runPreview"
            >
              {{ t('mailTemplates.previewRun') }}
            </Button>
          </div>
          <div
            v-if="previewData"
            class="flex flex-col gap-3"
          >
            <Field>
              <FieldLabel for="mt-preview-subject">{{ t('mailTemplates.previewSubject') }}</FieldLabel>
              <Input
                id="mt-preview-subject"
                :model-value="previewData.subject"
                readonly
                class="font-mono"
              />
            </Field>
            <Field>
              <!-- 无控件可关联(iframe 自带 title = 必需可访问名)⇒ 名称载体用 FieldTitle 而非裸 label 元素 -->
              <FieldTitle>{{ t('mailTemplates.fieldHtml') }}</FieldTitle>
              <iframe
                sandbox=""
                :srcdoc="previewData.html"
                class="h-72 w-full rounded-md border bg-white"
                title="mail preview"
              />
            </Field>
            <Field>
              <FieldTitle>{{ t('mailTemplates.previewText') }}</FieldTitle>
              <pre class="max-h-40 overflow-auto rounded-md border p-3 font-mono text-xs whitespace-pre-wrap">{{ previewData.text }}</pre>
            </Field>
          </div>
          <DialogFooter>
            <Button
              variant="outline"
              @click="previewSlot = null"
            >
              {{ t('common.close') }}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <!-- 试发 Dialog:目标邮箱可选(缺省自发自收口径由后端执行) -->
      <Dialog
        :open="testOpen"
        @update:open="(v: boolean) => (testOpen = v)"
      >
        <DialogContent :class="DIALOG_WIDTH.md">
          <DialogHeader>
            <DialogTitle>
              {{ t('mailTemplates.testSendTitle') }}
              <template v-if="testSlot">
                · {{ purposeLabel(testSlot.purpose) }} · {{ localeLabel(testSlot.locale) }}
              </template>
            </DialogTitle>
          </DialogHeader>
          <form
            novalidate
            class="flex flex-col gap-4"
            @submit.prevent="runTest"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="mt-test-to">{{ t('mailTemplates.testSendTo') }}</FieldLabel>
                <Input
                  id="mt-test-to"
                  v-model="testTo"
                  type="email"
                  :placeholder="t('mailTemplates.testSendToPlaceholder')"
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                @click="testOpen = false"
              >
                {{ t('common.cancel') }}
              </Button>
              <Button
                type="submit"
                :disabled="testBusy"
              >
                <MorphIcon :icon="Send" reducedMotion="user" data-icon="inline-start" />
                {{ t('mailTemplates.testSend') }}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </template>
  </div>
</template>
