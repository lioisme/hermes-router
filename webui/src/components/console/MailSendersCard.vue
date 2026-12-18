<script setup lang="ts">
import { Inbox, Loader2, Pencil, Plus, Send, Trash2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, onMounted, ref } from 'vue'
import { useUiStore } from '@/stores/ui'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { mailApi } from '@/api'
import type { MailSenderDto } from '@/api'
import { t } from '@/locales'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { formatDateTime } from '@/lib/format'
import { DIALOG_WIDTH } from '@/lib/dialog'
// ZENITH D1:创建/改名行按服务端同径名称序(label)原位插入
import { insertSorted } from '@/lib/list'
import TruncatedText from '@/components/app/TruncatedText.vue'
import { COL } from '@/lib/columns'
import { CARD_W } from '@/lib/cards'
import { Badge } from '@/components/ui/badge'
import { Checkbox } from '@/components/ui/checkbox'
import { BatchToolbar, FilterBar, LoadingButton, RowActions, SearchInput } from '@/lib/components'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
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
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import PasswordInput from '@/components/app/PasswordInput.vue'
import NumberInput from '@/components/app/NumberInput.vue'
import { useZodForm } from '@/composables/useZodForm'
import { mailSenderSchema } from '@/forms/schemas'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import StackTable from '@/components/app/StackTable.vue'
import { PagerBar, TablePanelSkeleton } from '@/lib/components'
import { useConfirm } from '@/composables/useConfirm'
import KvRow from '@/components/app/KvRow.vue'
import { Field, FieldError, FieldLabel } from '@/components/ui/field'

/**
 * 发件邮箱池卡片(PORTAL_V3 D9,用户已拍板:数据库 + 管理台 CRUD)。
 * ZENITH D6 + ASTATINE_V1 D4:编辑态打开即并行 reveal 回显 SMTP 密码原文;
 * reveal 失败(如 503 secret_unavailable)⇒ fail-closed 禁保存,不再用空串兜底;
 * 写路径后端自动热重建发送池;行内「发送测试邮件」(缺省自发自收)。
 */
const { ask } = useConfirm()

const loading = ref(true)
const senders = ref<MailSenderDto[]>([])
// WO-123 令⑨:发件池表接分页器(人工管理条目 = 客户端分页足够)
const ui = useUiStore()
const senderPage = ref(1)
const senderPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; senderPage.value = 1 } })
const senderQuery = ref('')
const filteredSenders = computed(() => {
  const q = senderQuery.value.trim().toLowerCase()
  if (q === '') return senders.value
  return senders.value.filter(s =>
    s.label.toLowerCase().includes(q)
    || s.host.toLowerCase().includes(q)
    || s.from_address.toLowerCase().includes(q),
  )
})
const sendersPaged = computed(() => filteredSenders.value.slice((senderPage.value - 1) * senderPageSize.value, senderPage.value * senderPageSize.value))
const busyId = ref<number | null>(null)
const testingId = ref<number | null>(null)

const dialogOpen = ref(false)
const editing = ref<MailSenderDto | null>(null)
const revealPendingId = ref<number | null>(null)
const revealFailed = ref(false)
// STACK_V1 FM-07:页内 `formInvalid()` 五条件并入 schema(唯一合法校验源);
// FM-10:端口走数值轨(`app/NumberInput`),不再 `Number(form.port) || 587` 事后归一。
// 编辑态也已 reveal 回填 ⇒ 密码恒必填；空串不再走「保留原密文」兜底。
const form = useZodForm(() => mailSenderSchema(true))
/** 顶层绑定 = 模板里自动解包(ref 嵌在普通对象里 Vue **不**解包 ⇒ 页面别写 `.value`)。 */
const submitting = form.isSubmitting

const TLS_OPTIONS = ['none', 'starttls', 'tls'] as const

async function load() {
  loading.value = true
  try {
    senders.value = await mailApi.mailSenders()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
}

onMounted(load)

function openCreate() {
  editing.value = null
  revealPendingId.value = null
  revealFailed.value = false
  form.reset({ label: '', host: '', port: 587, username: '', password: '', from_address: '', tls: 'starttls', is_enabled: true })
  dialogOpen.value = true
}

function openEdit(s: MailSenderDto) {
  editing.value = s
  revealFailed.value = false
  revealPendingId.value = null
  form.reset({
    label: s.label,
    host: s.host,
    port: s.port,
    username: s.username,
    // UNTRIHEXIUM_V1 令④(2026-11-19,改判 DARMSTADTIUM Q-1「开卡不并行 reveal」):
    // 编辑打开即自动 reveal 预填(掩码呈现,眼睛切换明文;禁留空+额外按钮后才填入)
    password: '',
    from_address: s.from_address,
    // 出参 tls 是宽 string,值域由服务端写路径保证 ⇒ 种子处按声明面收窄,
    // 真正的合法性判据在 schema(z.enum)。
    tls: s.tls as typeof TLS_OPTIONS[number],
    is_enabled: s.is_enabled,
  })
  dialogOpen.value = true
  // 令④:开卡即自动 reveal 预填(失败 toast 后留空 = 用户未查看原文,提交空串
  // 由后端保留原密文兜底 —— 该兜底仅在取件失败路径生效)
  void revealPassword(s.id)
}

async function revealPassword(id: number) {
  try {
    const { password } = await mailApi.revealMailSenderPassword(id)
    if (editing.value?.id === id && !form.values.password) form.values.password = password
    if (editing.value?.id === id) revealFailed.value = false
  }
  catch (e) {
    if (editing.value?.id === id && dialogOpen.value) revealFailed.value = true
    notifyError(e)
  }
  finally {
    if (revealPendingId.value === id) revealPendingId.value = null
  }
}

/** 用户主动输入新密码 = 覆盖旧密文，解除 reveal 失败的保存锁。 */
function onPasswordInput() {
  form.change('password')
  if (form.values.password?.trim()) revealFailed.value = false
}

async function submit() {
  if (revealFailed.value) return
  if (!form.validate().ok) return
  form.isSubmitting.value = true
  try {
    const payload = {
      label: form.values.label!.trim(),
      host: form.values.host!.trim(),
      port: form.values.port ?? 587,
      username: form.values.username!.trim(),
      from_address: form.values.from_address!.trim(),
      tls: form.values.tls!,
      is_enabled: form.values.is_enabled!,
      // 密码恒发回填值;仅空串(reveal 失败兜底)时不发 → 后端保留原密文(D9)
      ...(form.values.password ? { password: form.values.password } : {}),
    }
    if (editing.value) {
      const updated = await mailApi.updateMailSender(editing.value.id, payload)
      // ZENITH D1:快照回传 → 原位替换;label 改名可能跨序,重插保持服务端名称序
      senders.value = insertSorted(senders.value.filter(s => s.id !== updated.id), updated, s => s.label)
    }
    else {
      // 创建态密码必填由 schema 拦截(requirePassword = true)
      const created = await mailApi.createMailSender({ ...payload, password: form.values.password! })
      // ZENITH D1:创建快照 → 名称序原位插入(零整表重取)
      senders.value = insertSorted(senders.value, created, s => s.label)
    }
    notifySuccess('consoleSettings.mailSaved')
    dialogOpen.value = false
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    form.isSubmitting.value = false
  }
}

async function toggleEnabled(s: MailSenderDto, next: boolean) {
  busyId.value = s.id
  try {
    // PINNACLE_V1 D6·F4:单键 PATCH(旧全量回发形态退役)
    const updated = await mailApi.updateMailSender(s.id, { is_enabled: next })
    // ZENITH D1:快照回传 → 行级就地更新(零整表重取)
    senders.value = senders.value.map(x => (x.id === s.id ? updated : x))
    // SUMMIT_V1 D3(业主要求③):开关成功反馈补吐司(对齐 OAuthProvidersCard 纪律)
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

async function remove(s: MailSenderDto) {
  const ok = await ask({
    title: t('consoleSettings.mailDeleteTitle'),
    body: t('consoleSettings.mailDeleteBody', { label: s.label }),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await mailApi.deleteMailSender(s.id)
    // ZENITH D1:行级移除(零整表重取)
    senders.value = senders.value.filter(x => x.id !== s.id)
    notifySuccess('common.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}

async function sendTest(s: MailSenderDto) {
  testingId.value = s.id
  try {
    await mailApi.testMailSender(s.id)
    notifySuccess('consoleSettings.mailTestSent', { label: s.label })
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    testingId.value = null
  }
}

// ── WO-120 令④⑤:发件池 = 可管理表 ⇒ 多选 + 批量删除;行内改图标菜单 ──
const batch = useBatchSelection(() => senders.value.map(s => s.id))
const batchBusy = ref(false)

async function runBatchDelete(): Promise<void> {
  const ids = [...batch.selected.value as Set<number>]
  if (ids.length === 0) return
  const ok = await ask({
    title: t('consoleSettings.mailDeleteTitle'),
    body: t('batch.selected', { n: ids.length }),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const result = await mailApi.batchMailSenders(ids, 'delete')
    notifyBatchResult(result)
    for (const item of result.results.filter(x => !x.ok)) {
      notifyErrorText(batchErrorLabel(item.id, item.error))
    }
    for (const item of result.results.filter(x => x.ok)) {
      senders.value = senders.value.filter(x => String(x.id) !== item.id)
    }
    batch.clear()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}
</script>

<template>
  <Card :class="CARD_W.roster">
    <!-- PALLADIUM D5(V80 / V44):卡头动作走官方 `CardAction` 槽。
         旧形态在卡头上自排 flex 行(基座本是 grid,只补 flex-direction 会让隐式列把
         按钮拉满整卡内容宽),且旧臂只盯单一前缀 ⇒ 复合写法长期逃逸(PALLADIUM D5
         收紧 IR-08a 后本处即天然负控)。 -->
    <CardHeader>
      <CardTitle>{{ t('consoleSettings.mailTitle') }}</CardTitle>
    </CardHeader>
    <CardContent class="flex flex-col gap-4">
      <FilterBar>
        <SearchInput v-model="senderQuery" :placeholder="t('common.search')" testid="mail-senders-search" />
        <template #actions>
          <Button @click="openCreate">
            <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
            {{ t('consoleSettings.mailAdd') }}
          </Button>
        </template>
      </FilterBar>
      <TablePanelSkeleton
        v-if="loading"
        bare
        :gap="4"
        :rows="senderPageSize"
        :toolbar="false"
      />
      <!-- SPECTRUM D7:空态收编统一 Empty 范式(失败已 toast;此为纯空态) -->
      <Empty
        v-else-if="senders.length === 0"
        class="py-8"
      >
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="Inbox" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('consoleSettings.mailEmpty') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <template v-else>
      <BatchToolbar
        :count="batch.count.value"
        :busy="batchBusy"
        @action="(kind) => { if (kind === 'delete') void runBatchDelete() }"
        @clear="batch.clear()"
      />
      <StackTable>
        <TableHeader>
          <TableRow>
            <!-- WO-120 令④:发件池 = 可管理表 ⇒ 多选 -->
            <TableHead :class="COL.check.cls" data-col-display="control">
              <Checkbox
                :model-value="batch.allSelected.value"
                :indeterminate="batch.someSelected.value"
                :aria-label="t('batch.selectAll')"
                @update:model-value="() => batch.toggleAll()"
              />
            </TableHead>
            <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('consoleSettings.mailLabel') }}</TableHead>
            <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('consoleSettings.mailHost') }}</TableHead>
            <TableHead :class="COL.datetime.cls" data-col-priority="secondary">{{ t('consoleSettings.mailUpdated') }}</TableHead>
            <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('metrics.status') }}</TableHead>
            <TableHead :class="COL.action.cls" />
          </TableRow>
        </TableHeader><TableBody>
          <TableRow
            v-for="s in sendersPaged"
            :key="s.id"
            v-memo="[s, batch.selected.value.has(s.id), busyId === s.id, testingId === s.id]"
          >
            <TableCell :class="COL.check.cls">
              <Checkbox
                :model-value="batch.isSelected(s.id)"
                :aria-label="s.label"
                @update:model-value="() => batch.toggle(s.id)"
              />
            </TableCell>
            <TableCell :class="COL.name.cls + ' font-medium'">
              <TruncatedText :text="s.label" />
            </TableCell>
            <TableCell :class="COL.text.cls + ' flex-col items-stretch !gap-1 font-mono text-xs'">
              <!-- LUMEN D10(要求⑨):旧形态把 host / port / TLS / 发件地址四字段串成
                   一格共用一个列名(窄档堆叠后只看到一个「SMTP 服务器」标签)。
                   现三行各成名:host + port 属**复合标识**(缺一不可,合法同格),TLS 与发件
                   地址是独立指标。格内自带 KvRow 名 ⇒ Table.vue 不再给该格盖列头标签。 -->
              <KvRow :label="t('consoleSettings.mailHost')">
                <TruncatedText :text="`${s.host}:${s.port}`" />
              </KvRow>
              <KvRow label="TLS">
                <span>{{ s.tls }}</span>
              </KvRow>
              <KvRow :label="t('consoleSettings.mailFrom')">
                <TruncatedText :text="s.from_address" />
              </KvRow>
            </TableCell>
            <TableCell :class="[COL.datetime.cls, 'text-muted-foreground']">
              {{ formatDateTime(s.updated_at) }}
            </TableCell>
            <TableCell :class="COL.state.cls">
              <Switch
                :model-value="s.is_enabled"
                :disabled="busyId === s.id"
                :aria-label="s.from_address"
                @update:model-value="(v: boolean) => toggleEnabled(s, v)"
              />
            </TableCell>
            <TableCell :class="COL.action.cls">
              <!-- WO-120 令⑤:行内动作 = 图标菜单(RowActions),覆盖 WO-118 令② 文本风 -->
              <RowActions :items="[
                { key: 'test', label: t('consoleSettings.mailTest'), icon: testingId === s.id ? Loader2 : Send, disabled: testingId === s.id, onSelect: () => { void sendTest(s) } },
                { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEdit(s) },
                { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => { void remove(s) } },
              ]"
/>
            </TableCell>
          </TableRow>
        </TableBody>
      </StackTable>
      <PagerBar
        class="mt-4"
        :page="senderPage"
        :page-size="senderPageSize"
        :total="filteredSenders.length"
        @update:page="(p: number) => (senderPage = p)"
        @update:page-size="(s: number) => (senderPageSize = s)"
      />
      </template>

      <!-- 新增/编辑弹层 -->
      <Dialog v-model:open="dialogOpen">
        <DialogContent :class="DIALOG_WIDTH.md">
          <DialogHeader>
            <DialogTitle>
              {{ editing ? t('consoleSettings.mailEdit') : t('consoleSettings.mailAdd') }}
            </DialogTitle>
            </DialogHeader>
          <form
            novalidate
            class="grid gap-4"
            @submit.prevent="submit"
          >
            <!-- HORIZON D1:弹层无 @container/main 祖先(portal),响应式档走视口 sm: -->
            <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <Field :data-invalid="!!form.errors.label">
                <FieldLabel for="ms-label">{{ t('consoleSettings.mailLabel') }}</FieldLabel>
                <Input
                  id="ms-label"
                  v-model="form.values.label"
                  maxlength="64"
                  @input="form.change('label')"
                  @blur="form.touch('label')"
                />
                <FieldError v-if="form.showError('label')" :errors="[form.errorMessage('label')]" />
              </Field>
              <Field :data-invalid="!!form.errors.tls">
                <FieldLabel for="ms-tls">TLS</FieldLabel>
                <Select
                  v-model="form.values.tls"
                  @update:model-value="form.change('tls')"
                >
                  <SelectTrigger id="ms-tls">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem
                      v-for="opt in TLS_OPTIONS"
                      :key="opt"
                      :value="opt"
                      class="uppercase"
                    >
                      {{ opt }}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <FieldError v-if="form.showError('tls')" :errors="[form.errorMessage('tls')]" />
              </Field>
            </div>
            <div class="grid grid-cols-[minmax(0,1fr)_7rem] gap-4">
              <Field :data-invalid="!!form.errors.host">
                <FieldLabel for="ms-host">{{ t('consoleSettings.mailHost') }}</FieldLabel>
                <Input
                  id="ms-host"
                  v-model="form.values.host"
                  class="font-mono"
                  placeholder="smtp.mail.me.com"
                  @input="form.change('host')"
                  @blur="form.touch('host')"
                />
                <FieldError v-if="form.showError('host')" :errors="[form.errorMessage('host')]" />
              </Field>
              <Field :data-invalid="!!form.errors.port">
                <FieldLabel for="ms-port">{{ t('consoleSettings.mailPort') }}</FieldLabel>
                <NumberInput
                  id="ms-port"
                  v-model="form.values.port"
                  :min="1"
                  :max="65535"
                  @update:model-value="form.change('port')"
                  @blur="form.touch('port')"
                />
                <FieldError v-if="form.showError('port')" :errors="[form.errorMessage('port')]" />
              </Field>
            </div>
            <Field :data-invalid="!!form.errors.username">
              <FieldLabel for="ms-username">{{ t('consoleSettings.mailUsername') }}</FieldLabel>
              <Input
                id="ms-username"
                v-model="form.values.username"
                class="font-mono"
                autocomplete="off"
                @input="form.change('username')"
                @blur="form.touch('username')"
              />
              <FieldError v-if="form.showError('username')" :errors="[form.errorMessage('username')]" />
            </Field>
            <Field :data-invalid="!!form.errors.password">
              <!-- UNTRIHEXIUM_V1 令④(2026-11-19):独立 Eye reveal 钮退役 ——
                   编辑打开即自动 reveal 预填,掩码呈现,眼睛切换明文(PasswordInput 内建) -->
              <FieldLabel for="ms-password">{{ t('consoleSettings.mailPassword') }}</FieldLabel>
              <PasswordInput
                id="ms-password"
                v-model="form.values.password"
                autocomplete="new-password"
                @input="onPasswordInput"
                @blur="form.touch('password')"
              />
              <p v-if="editing !== null && revealPendingId === editing.id" class="text-xs text-muted-foreground">
                {{ t('common.loading') }}
              </p>
              <p v-else-if="revealFailed" class="text-xs text-destructive">
                {{ t('status.error') }}
              </p>
              <FieldError v-if="form.showError('password')" :errors="[form.errorMessage('password')]" />
            </Field>
            <Field :data-invalid="!!form.errors.from_address">
              <FieldLabel for="ms-from">{{ t('consoleSettings.mailFrom') }}</FieldLabel>
              <Input
                id="ms-from"
                v-model="form.values.from_address"
                class="font-mono"
                type="email"
                @input="form.change('from_address')"
                @blur="form.touch('from_address')"
              />
              <FieldError v-if="form.showError('from_address')" :errors="[form.errorMessage('from_address')]" />
            </Field>
            <!-- IRIDIUM D6(业主要求⑥):TLS 警示徽标为不可断整串(Badge 自带
                 `whitespace-nowrap shrink-0`)⇒ 窄弹层内必须换行,禁把整框撑成横滚。 -->
            <div class="flex flex-wrap items-center gap-2">
              <Switch
                id="ms-enabled"
                :model-value="form.values.is_enabled"
                @update:model-value="(v: boolean) => (form.values.is_enabled = v)"
              />
              <FieldLabel
                for="ms-enabled"
                class="font-normal"
              >
                {{ t('consoleSettings.mailEnabled') }}
              </FieldLabel>
              <Badge
                v-if="form.values.tls === 'none'"
                variant="outline"
              >
                {{ t('consoleSettings.mailTlsNoneWarn') }}
              </Badge>
            </div>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                @click="dialogOpen = false"
              >
                {{ t('common.cancel') }}
              </Button>
              <LoadingButton
                type="submit"
                :loading="submitting"
                :disabled="revealFailed || revealPendingId === editing?.id"
              >
                {{ t('common.save') }}
              </LoadingButton>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </CardContent>
  </Card>
</template>
