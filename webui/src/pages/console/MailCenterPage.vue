<script setup lang="ts">
import { computed, ref } from 'vue'
import { useUiStore } from '@/stores/ui'
import { useRouter } from 'vue-router'
import { CopyPlus, EllipsisVertical, Eye, Mails, Pencil, Plus, RotateCcw, Trash2, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { MailDomainDistributionCard, MailOutboxCard, MailPolicyCard, MailSendersCard, TooltipIconButton } from '@/lib/components'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { mailApi } from '@/api'
import type { MailTemplateBinding, MailTemplateSetDto, MailThemeSlotDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { insertSorted } from '@/lib/list'
import { formatDateTime } from '@/lib/format'
import { useConfirm } from '@/composables/useConfirm'
import { t, type MessageKey } from '@/locales'
import { PageHeader } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { Badge } from '@/components/ui/badge'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import {
  Empty,
  EmptyContent,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { FilterBar, PagerBar, SearchInput, StackTable, TablePanelSkeleton } from '@/lib/components'
import { Textarea } from '@/components/ui/textarea'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { useTabView } from '@/composables/useTabView'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'

// RUTHENIUM_V1 D4/Q4:邮件中心 = 「邮件功能为主、素材库为附庸」的信息架构 ——
// 页内分区(发件 / 投递记录 / 场景路由 / 素材库);分区身份在路径段 `/console/mail/:tab`。
// UNBIHEXIUM_V1 D3(业主令③):`policy` 页签 = 邮件能力开关 + 邮箱准入策略
// (自系统设置 mail 分区迁入 —— 「系统设置界面的邮件就应当迁移到邮件界面」)。
// UNTRISEPTIUM_V1 令④:`domains` 页签 = 邮箱分布图表(与识别管理「邮箱识别」同源)。
type MailTab = 'senders' | 'outbox' | 'scenes' | 'assets' | 'policy' | 'domains'
// TERRA_V1 D3:投递记录 = 「功能主角」的第一手事实源,紧随发件之后。
// BROMINE_V1 D8（令⑨）：Tab = 同界面视图，`?view=` 只作深链镜像（replace 不产生历史）。
const MAIL_TABS = ['senders', 'outbox', 'scenes', 'assets', 'policy', 'domains'] as const
const { tab } = useTabView<MailTab>(MAIL_TABS, 'senders')
const ui = useUiStore()

const listHandle = useAsyncData(signal => mailApi.mailTemplateSets(signal))

/** PINNACLE_V1 D5·V8:创建行按服务端 name NOCASE 序就位(insertSorted 单源) */
function insertRow(set: MailTemplateSetDto): void {
  listHandle.data.value = insertSorted(listHandle.data.value ?? [], set, s => s.name)
}
const sets = computed(() => listHandle.data.value ?? [])
const setsQuery = ref('')
const filteredSets = computed(() => {
  const q = setsQuery.value.trim().toLowerCase()
  const all = sets.value
  if (q === '') return all
  return all.filter(s =>
    s.name.toLowerCase().includes(q)
    || (s.description ?? '').toLowerCase().includes(q),
  )
})
// WO-123 令⑨:模板套表接分页器(人工管理套数,个~十位数 = 客户端分页足够)
const setsPage = ref(1)
const setsPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; setsPage.value = 1 } })
const setsPaged = computed(() => filteredSets.value.slice((setsPage.value - 1) * setsPageSize.value, setsPage.value * setsPageSize.value))

const router = useRouter()
const dialogOpen = ref(false)
const editing = ref<MailTemplateSetDto | null>(null)
const submitting = ref(false)
const name = ref('')
const description = ref('')

const { ask } = useConfirm()

function openCreate() {
  editing.value = null
  name.value = ''
  description.value = ''
  dialogOpen.value = true
}

async function submit() {
  if (!name.value.trim()) {
    notifyErrorText(t('mailTemplates.setNameMessage'))
    return
  }
  submitting.value = true
  try {
    if (editing.value) {
      const updated = await mailApi.updateMailTemplateSet(editing.value.id, {
        name: name.value.trim(),
        description: description.value.trim(),
      })
      listHandle.patchItem<MailTemplateSetDto>(item => item.id === editing.value!.id, () => updated)
      notifySuccess('common.updateSuccess')
    }
    else {
      const created = await mailApi.createMailTemplateSet({
        name: name.value.trim(),
        description: description.value.trim(),
      })
      // PINNACLE_V1 D5·V8:sets 服务端序 = name NOCASE(388)—— insertSorted 就位
      insertRow(created)
      notifySuccess('common.createSuccess')
    }
    dialogOpen.value = false
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    submitting.value = false
  }
}

async function remove(s: MailTemplateSetDto) {
  const ok = await ask({
    title: t('mailTemplates.deleteConfirmTitle', { name: s.name }),
    body: s.bound_purposes.length
      ? t('mailTemplates.deleteFallbackMessage')
      : t('mailTemplates.deleteConfirmBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await mailApi.deleteMailTemplateSet(s.id)
    listHandle.removeItem<MailTemplateSetDto>(item => item.id === s.id)
    notifySuccess('common.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}

// ─── GRANITE_V1 D7:场景绑定(Select 单选,行级写 + toast)────────────────────
const PURPOSES = ['register', 'rebind_email', 'password_reset'] as const
const bindings = ref<MailTemplateBinding[]>([])

const bindingsHandle = useAsyncData(async () => {
  bindings.value = await mailApi.mailTemplateBindings()
  return true
})
void bindingsHandle.run()

// ─── PRISM_V1 D7:内置主题治理(动态主题清单 / 查看 / 实例化 / 一键恢复)──
const themesHandle = useAsyncData(signal => mailApi.mailThemes(signal))
const builtinThemes = computed(() => themesHandle.data.value ?? [])

function bindingValue(purpose: string): string {
  const b = bindings.value.find(x => x.purpose === purpose)
  if (!b) return 'builtin:classic'
  return b.kind === 'builtin' ? `builtin:${b.theme}` : `set:${b.set_id}`
}

function bindingOptions(_purpose: string): Array<{ value: string, label: string }> {
  const opts: Array<{ value: string, label: string }> = []
  // 主题清单走接口动态下发(GRANITE 前端硬编码三元数组退役)
  for (const theme of builtinThemes.value) {
    opts.push({ value: `builtin:${theme}`, label: `${t('mailTemplates.builtinTheme')} · ${theme}` })
  }
  for (const s of sets.value) {
    opts.push({ value: `set:${s.id}`, label: `${t('mailTemplates.setKind')} · ${s.name}` })
  }
  // 当前绑定的集合即便已不在选项中也保留(防丢)
  const cur = bindings.value.find(x => x.purpose === _purpose)
  if (cur?.kind === 'set' && !opts.some(o => o.value === `set:${cur.set_id}`)) {
    opts.push({ value: `set:${cur.set_id}`, label: cur.set_name ?? t('mailTemplates.missingSet') })
  }
  return opts
}

async function changeBinding(purpose: string, value: string) {
  const [kind, v] = value.split(':') as ['builtin' | 'set', string]
  try {
    const updated = await mailApi.putMailTemplateBinding(purpose, { kind, value: v })
    // ZENITH D1:绑定快照 → 本地更新绑定面并按快照重算各行 bound_purposes(零整表重取)
    const prev = bindings.value.find(x => x.purpose === purpose)
    bindings.value = bindings.value.filter(x => x.purpose !== purpose).concat(updated)
    if (updated.kind === 'set' && updated.set_id !== null) {
      listHandle.patchItem<MailTemplateSetDto>(
        s => s.id === updated.set_id,
        s => ({ ...s, bound_purposes: s.bound_purposes.includes(purpose) ? s.bound_purposes : [...s.bound_purposes, purpose] }),
      )
    }
    if (prev?.kind === 'set' && prev.set_id !== null && prev.set_id !== updated.set_id) {
      listHandle.patchItem<MailTemplateSetDto>(
        s => s.id === prev.set_id,
        s => ({ ...s, bound_purposes: s.bound_purposes.filter(p => p !== purpose) }),
      )
    }
    notifySuccess('mailTemplates.bindingSaved')
  }
  catch (e) {
    notifyError(e)
  }
}

/** 主题查看:6 槽样例渲染(只读;内置本体编译期嵌入不可变) */
const themeViewOpen = ref(false)
const themeViewName = ref('')
const themeSlots = ref<MailThemeSlotDto[]>([])
const themeViewBusy = ref(false)

async function openThemeView(theme: string) {
  themeViewName.value = theme
  themeViewOpen.value = true
  themeViewBusy.value = true
  try {
    themeSlots.value = await mailApi.mailThemeContent(theme)
  }
  catch (e) {
    themeViewOpen.value = false
    notifyError(e)
  }
  finally {
    themeViewBusy.value = false
  }
}

/** 一键实例化:主题样例种入新建自定义集 → 跳编辑页(「编辑内置」安全形态) */
async function instantiateTheme(theme: string) {
  try {
    const set = await mailApi.instantiateMailTheme(theme)
    // PINNACLE_V1 D5·V8:同上,主题实例化新建集按名序就位
    insertRow(set)
    notifySuccess('aurum.mailThemes.instantiated')
    void router.push(`/console/mail/assets/${set.id}`)
  }
  catch (e) {
    notifyError(e)
  }
}

/** 一键恢复内置:全场景重绑缺省主题(classic),写后热重建 */
async function restoreBindings() {
  const ok = await ask({
    title: t('aurum.mailThemes.restoreConfirmTitle'),
    body: t('aurum.mailThemes.restoreConfirmBody'),
    confirmText: t('aurum.mailThemes.restoreAction'),
  })
  if (!ok) return
  try {
    bindings.value = await mailApi.restoreMailTemplateBindings()
    // ZENITH D1:响应 = 全场景绑定快照(均回落内置)→ 本地清空各行绑定徽标(零整表重取)
    for (const s of sets.value) {
      if (s.bound_purposes.length) {
        listHandle.patchItem<MailTemplateSetDto>(x => x.id === s.id, x => ({ ...x, bound_purposes: [] }))
      }
    }
    notifySuccess('aurum.mailThemes.restored')
  }
  catch (e) {
    notifyError(e)
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('nav.mail')"
    />

    <!-- RUTHENIUM_V1 D4/Q4:三分区 = 发件(池 + 试发)/ 场景路由(绑定 + 内置主题治理)
         / 素材库(集合表)。旧「素材库单页承载功能级路由」的 IA 倒挂在此归位。 -->
    <Tabs v-model="tab">
      <!-- SEABORGIUM_V1 D3(令③):TabsList 统一修饰(4 分区窄屏换行不裁切,对齐其余 3 宿主页) -->
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger value="senders">{{ t('mailHub.tabSenders') }}</TabsTrigger>
        <TabsTrigger value="outbox">{{ t('mailHub.tabOutbox') }}</TabsTrigger>
        <TabsTrigger value="scenes">{{ t('mailHub.tabScenes') }}</TabsTrigger>
        <TabsTrigger value="assets">{{ t('mailHub.tabAssets') }}</TabsTrigger>
        <TabsTrigger value="policy">{{ t('mailHub.tabPolicy') }}</TabsTrigger>
        <!-- UNTRISEPTIUM_V1 令④:邮箱分布(可视化分析用户邮箱构成) -->
        <TabsTrigger value="domains">{{ t('mailHub.tabDomains') }}</TabsTrigger>
      </TabsList>

      <TabsContent value="senders">
        <MailSendersCard />
      </TabsContent>

      <!-- UNBIHEXIUM_V1 D3(业主令③):邮件能力开关 + 邮箱准入策略(原设置页 mail 分区) -->
      <TabsContent value="policy">
        <MailPolicyCard />
      </TabsContent>

      <!-- TERRA_V1 D3/VM-04:投递记录与死信(兑现 mail_outbox 的「管理面可见」承诺) -->
      <TabsContent value="outbox">
        <MailOutboxCard />
      </TabsContent>

      <!-- UNTRISEPTIUM_V1 令④:邮箱分布图表(与识别管理「邮箱识别」同源同数) -->
      <TabsContent value="domains">
        <MailDomainDistributionCard />
      </TabsContent>

      <TabsContent value="scenes">
    <Card>
      <CardHeader>
        <CardTitle>{{ t('mailTemplates.scenesTitle') }}</CardTitle>
        <!-- PRISM_V1 D7:一键恢复内置(全场景回落 classic,写后热重建)
             IRIDIUM D8(业主要求⑧):走官方 CardAction 槽,禁在 grid 基座上写 flex-row -->
        <CardAction>
          <Button
            variant="outline"
            size="sm"
            @click="restoreBindings"
          >
            <MorphIcon :icon="RotateCcw" reducedMotion="user" data-icon="inline-start" />
            {{ t('aurum.mailThemes.restoreAction') }}
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent>
        <!-- GRANITE_V1 D7:场景级绑定(三场景各选 自定义集 / 内置主题) -->
        <div class="mb-6 grid gap-4 sm:grid-cols-3">
          <div
            v-for="p in PURPOSES"
            :key="p"
            class="flex flex-col gap-1.5"
          >
            <!-- A11-05:键名与控件必须**关联**(裸并排 span 对辅助技术是无名控件);
                 label/for 走 id 配对,与「策略提示禁走 placeholder」同一条纪律。 -->
            <FieldLabel :for="`mtb-${p}`" class="text-muted-foreground text-xs">{{ t(`mailTemplates.purpose.${p}` as MessageKey) }}</FieldLabel>
            <Select
              :model-value="bindingValue(p)"
              @update:model-value="(v) => changeBinding(p, String(v))"
            >
              <SelectTrigger :id="`mtb-${p}`"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="opt in bindingOptions(p)"
                  :key="opt.value"
                  :value="opt.value"
                >
                  {{ opt.label }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
        </div>
        <!-- PRISM_V1 D7:内置主题(查看样例渲染 / 一键实例化为自定义集编辑) -->
        <div class="mb-6">
          <div class="text-muted-foreground text-xs">{{ t('aurum.mailThemes.sectionTitle') }}</div>
          <div class="mt-2 flex flex-wrap items-center gap-2">
            <div
              v-for="theme in builtinThemes"
              :key="theme"
              class="flex items-center gap-1 rounded-md border px-2 py-1"
            >
              <span class="min-w-0 font-mono text-xs break-all">{{ theme }}</span>
              <!-- LANTHANUM D6(TG11):芯片双文本钮图标化;UNQUADUNIUM 令② 收口 TooltipIconButton -->
              <TooltipIconButton
                :label="t('aurum.mailThemes.viewAction')"
                :icon="Eye"
                size="icon-xs"
                @click="openThemeView(theme)"
              />
              <TooltipIconButton
                :label="t('aurum.mailThemes.instantiateAction')"
                :icon="CopyPlus"
                size="icon-xs"
                @click="instantiateTheme(theme)"
              />
            </div>
            <Skeleton
              v-if="themesHandle.phase.value === 'loading'"
              class="h-4 w-24"
            />
          </div>
        </div>
</CardContent>
    </Card>
      </TabsContent>

      <TabsContent value="assets">
    <Card>
      <CardHeader>
        <CardTitle>{{ t('mailTemplates.title') }}</CardTitle>
      </CardHeader>
      <CardContent class="flex flex-col gap-4">
        <FilterBar>
          <SearchInput v-model="setsQuery" :placeholder="t('common.search')" testid="mail-sets-search" />
          <template #actions>
            <Button @click="openCreate">
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('common.create') }}
            </Button>
          </template>
        </FilterBar>
        <TablePanelSkeleton
          v-if="listHandle.phase.value === 'loading'"
          bare
          :gap="4"
          :rows="setsPageSize"
          :toolbar="false"
        />
        <Empty
          v-else-if="listHandle.error.value"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <Empty
          v-else-if="sets.length === 0"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Mails" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('mailTemplates.empty') }}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button
              variant="outline"
              size="sm"
              @click="openCreate"
            >
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('mailTemplates.createTitle') }}
            </Button>
          </EmptyContent>
        </Empty>
        <StackTable
          v-else
        >
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('mailTemplates.setName') }}</TableHead>
              <TableHead :class="COL.num.cls">
                {{ t('mailTemplates.columnSlots') }}
              </TableHead>
              <TableHead :class="COL.text.cls">{{ t('common.status') }}</TableHead>
              <TableHead :class="COL.datetime.cls">{{ t('common.updated') }}</TableHead>
              <TableHead :class="COL.action.cls" />
            </TableRow>
          </TableHeader><TableBody>
            <TableRow
              v-for="s in setsPaged"
              :key="s.id"
              class="cursor-pointer"
              :aria-label="s.name"
              tabindex="0"
              @click="router.push(`/console/mail/assets/${s.id}`)"
              @keydown.enter="router.push(`/console/mail/assets/${s.id}`)"
            >
              <TableCell :class="COL.name.cls">
                <div class="font-medium">
                  <TruncatedText :text="s.name" />
                </div>
                <div
                  v-if="s.description"
                  class="text-muted-foreground text-xs"
                >
                  <TruncatedText :text="s.description" />
                </div>
              </TableCell>
              <TableCell :class="COL.num.cls">{{ s.slot_count }} / 6</TableCell>
              <TableCell :class="COL.text.cls">
                <template v-if="s.bound_purposes.length">
                  <Badge
                    v-for="p in s.bound_purposes"
                    :key="p"
                    variant="secondary"
                    class="mr-1"
                  >
                    {{ t(`mailTemplates.purpose.${p}` as MessageKey) }}
                  </Badge>
                </template>
                <Badge
                  v-else
                  variant="outline"
                >
                  {{ t('mailTemplates.unbound') }}
                </Badge>
              </TableCell>
              <TableCell :class="[COL.datetime.cls, 'text-muted-foreground']">{{ formatDateTime(s.updated_at) }}</TableCell>
              <TableCell
                :class="COL.action.cls"
              >
                <DropdownMenu>
                  <DropdownMenuTrigger as-child>
                    <Button
                      data-testid="row-more"
                      variant="ghost"
                      size="icon-sm"
                      :aria-label="t('common.moreActions')"
                      @click.stop
                    >
                      <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">
                    <DropdownMenuItem as-child>
                      <RouterLink :to="`/console/mail/assets/${s.id}`">
                        <MorphIcon :icon="Pencil" reducedMotion="user" />
                        {{ t('common.edit') }}
                      </RouterLink>
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      variant="destructive"
                      @click="remove(s)"
                    >
                      <MorphIcon :icon="Trash2" reducedMotion="user" />
                      {{ t('common.delete') }}
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenu>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar
          class="mt-4"
          :page="setsPage"
          :page-size="setsPageSize"
          :total="filteredSets.length"
          @update:page="(p: number) => (setsPage = p)"
          @update:page-size="(s: number) => (setsPageSize = s)"
        />
      </CardContent>
    </Card>
      </TabsContent>
    </Tabs>

    <Dialog
      :open="dialogOpen"
      @update:open="(v: boolean) => (dialogOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ editing ? t('mailTemplates.editSetTitle') : t('mailTemplates.createTitle') }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          @submit.prevent="submit"
        >
          <FieldGroup>
            <Field>
              <FieldLabel for="mt-set-name">{{ t('mailTemplates.setName') }}</FieldLabel>
              <Input
                id="mt-set-name"
                v-model="name"
              />
            </Field>
            <Field>
              <FieldLabel for="mt-set-desc">{{ t('mailTemplates.setDescription') }}</FieldLabel>
              <Textarea
                id="mt-set-desc"
                v-model="description"
                :placeholder="t('mailTemplates.setDescriptionPlaceholder')"
              />
            </Field>
          </FieldGroup>
          <DialogFooter class="mt-6">
            <Button
              type="button"
              variant="outline"
              @click="dialogOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              :disabled="submitting"
            >
              {{ editing ? t('common.save') : t('common.create') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- PRISM_V1 D7:内置主题查看(6 槽样例渲染,只读) -->
    <Dialog
      :open="themeViewOpen"
      @update:open="(v: boolean) => (themeViewOpen = v)"
    >
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ t('aurum.mailThemes.viewTitle', { theme: themeViewName }) }}</DialogTitle>
        </DialogHeader>
        <p class="text-muted-foreground text-xs">
        </p>
        <div
          v-if="themeViewBusy"
          class="flex flex-col gap-2"
        >
          <Skeleton
            v-for="i in 2"
            :key="i"
            class="h-16"
          />
        </div>
        <div
          v-else
          class="flex flex-col gap-4 pr-1"
        >
          <div
            v-for="slot in themeSlots"
            :key="`${slot.purpose}:${slot.locale}`"
            class="flex flex-col gap-2 rounded-md border p-3"
          >
            <div class="flex items-center justify-between">
              <span class="text-sm font-medium">{{ t(`mailTemplates.purpose.${slot.purpose}` as MessageKey) }}</span>
              <Badge variant="outline">{{ slot.locale }}</Badge>
            </div>
            <div>
              <div class="text-muted-foreground text-xs">{{ t('mailTemplates.slotSubject') }}</div>
              <div class="text-sm">{{ slot.subject }}</div>
            </div>
            <div>
              <FieldLabel
                class="text-muted-foreground text-xs"
                :for="`mail-slot-${slot.purpose}-html`"
              >HTML</FieldLabel>
              <Textarea
                :id="`mail-slot-${slot.purpose}-html`"
                :model-value="slot.html"
                readonly
                :aria-label="`${t(`mailTemplates.purpose.${slot.purpose}` as MessageKey)} · HTML`"
                :rows="5"
                class="font-mono text-xs"
              />
            </div>
            <div>
              <FieldLabel
                class="text-muted-foreground text-xs"
                :for="`mail-slot-${slot.purpose}-txt`"
              >TXT</FieldLabel>
              <Textarea
                :id="`mail-slot-${slot.purpose}-txt`"
                :model-value="slot.txt"
                readonly
                :aria-label="`${t(`mailTemplates.purpose.${slot.purpose}` as MessageKey)} · TXT`"
                :rows="3"
                class="text-xs"
              />
            </div>
          </div>
        </div>
        <DialogFooter>
          <Button
            variant="outline"
            @click="instantiateTheme(themeViewName)"
          >
            <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
            {{ t('aurum.mailThemes.instantiateAction') }}
          </Button>
          <Button
            variant="outline"
            @click="themeViewOpen = false"
          >
            {{ t('common.close') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </div>
</template>
