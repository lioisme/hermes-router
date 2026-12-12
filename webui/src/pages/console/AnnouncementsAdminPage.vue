<script setup lang="ts">
/**
 * 令②(第一百一十九次):公告管理(列表 + 新建/编辑 + 发布/撤回 + 浏览与已读统计)。
 *
 * 一套实体事实:草稿/已发布/已撤回三态;「撤回→再发布」= 新版本(版本号 +1,
 * 已读记录按版本存 ⇒ 重新通知)。统计口径 = 登录用户(匿名浏览不落库,界面标注)。
 */
import { computed, ref } from 'vue'
import { useQuery, useQueryClient } from '@tanstack/vue-query'
import { announcementsApi } from '@/api'
import type { AnnouncementDto, AnnouncementStatsDto, AnnouncementUpsertBody } from '@/api'
import { PageHeader } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  Field,
  FieldGroup,
  FieldLabel,
} from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { BatchToolbar, KvRow, PagerBar, RowActions, StackTable, LoadingOverlay, TablePanelSkeleton, TruncatedText } from '@/lib/components'
import { MorphIcon } from 'morphicons/vue'
import { BarChart3, EyeOff, Pencil, Plus, Send, Trash2 } from 'lucide'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { COL } from '@/lib/columns'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Checkbox } from '@/components/ui/checkbox'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { t } from '@/locales'
import { EMPTY_VALUE } from '@/lib/format'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { useConfirm } from '@/composables/useConfirm'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useUiStore } from '@/stores/ui'

const queryClient = useQueryClient()

// UNTRIHEXIUM_V1 令⑧(2026-11-19):写操作 = **行级**缓存更新(tanstack
// setQueryData 原位替换/移除;创建 = 头插),零整列表 refetch。
function patchAnnouncement(next: AnnouncementDto): void {
  queryClient.setQueryData<AnnouncementDto[]>(['announcements', 'admin'], (old) => {
    if (!old) return old
    const i = old.findIndex(a => a.id === next.id)
    if (i < 0) return [next, ...old]
    return old.map(a => (a.id === next.id ? next : a))
  })
}

function dropAnnouncement(id: string): void {
  queryClient.setQueryData<AnnouncementDto[]>(['announcements', 'admin'], old =>
    old ? old.filter(a => a.id !== id) : old,
  )
}

const q = useQuery({
  queryKey: ['announcements', 'admin'],
  queryFn: () => announcementsApi.listAdmin(),
})

const rows = computed<AnnouncementDto[]>(() => q.data.value?.data ?? [])
// WO-123 令⑨:表接分页器(listAdmin 500 上限封顶 = 客户端分页足够)
const ui = useUiStore()
const annPage = ref(1)
const annPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; annPage.value = 1 } })
const rowsPaged = computed(() => rows.value.slice((annPage.value - 1) * annPageSize.value, annPage.value * annPageSize.value))

const editing = ref<AnnouncementDto | null>(null)
const draft = ref<AnnouncementUpsertBody>(emptyDraft())
const saving = ref(false)
/**
 * WO-120 令⑧:对话框开合必须显式持有。
 *
 * 旧形态把 `open` 从草稿派生(`draft.title !== '' || editing !== null`),而
 * 「新建」正是把标题清空的动作 ⇒ getter 恒 false,点按钮永远打不开弹窗。
 * 开合是 UI 状态,不是数据的函数;body 允许为空(草稿态编辑亦然)。
 */
const editorOpen = ref(false)
const statsRow = ref<{ row: AnnouncementDto, stats: AnnouncementStatsDto } | null>(null)

function emptyDraft(): AnnouncementUpsertBody {
  return { title: '', body: '', category: 'notice', level: 'normal', presentation: 'center' }
}

function openCreate() {
  editing.value = null
  draft.value = emptyDraft()
  editorOpen.value = true
}

function openEdit(row: AnnouncementDto) {
  editing.value = row
  draft.value = {
    title: row.title,
    body: row.body,
    category: row.category,
    level: row.level,
    presentation: row.presentation,
  }
  editorOpen.value = true
}

function closeEditor() {
  editing.value = null
  draft.value = emptyDraft()
  editorOpen.value = false
}

const draftInvalid = computed(() => draft.value.title.trim() === '' || draft.value.body.trim() === '')

async function save() {
  if (saving.value || draftInvalid.value) return
  saving.value = true
  try {
    if (editing.value) {
      patchAnnouncement(await announcementsApi.update(editing.value.id, draft.value))
      notifySuccess('announcement.saved')
    } else {
      patchAnnouncement(await announcementsApi.create(draft.value))
      notifySuccess('announcement.created')
    }
    closeEditor()
  } catch (e) {
    notifyError(e)
  } finally {
    saving.value = false
  }
}

async function publish(row: AnnouncementDto) {
  try {
    patchAnnouncement(await announcementsApi.publish(row.id))
    notifySuccess('announcement.published')
  } catch (e) {
    notifyError(e)
  }
}

async function withdraw(row: AnnouncementDto) {
  try {
    patchAnnouncement(await announcementsApi.withdraw(row.id))
    notifySuccess('announcement.withdrawn')
  } catch (e) {
    notifyError(e)
  }
}

async function remove(row: AnnouncementDto) {
  const ok = await useConfirm().ask({
    title: t('announcement.deleteTitle'),
    body: row.title,
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await announcementsApi.remove(row.id)
    notifySuccess('common.deleteSuccess')
    dropAnnouncement(row.id)
  } catch (e) {
    notifyError(e)
  }
}

async function openStats(row: AnnouncementDto) {
  try {
    const stats = await announcementsApi.stats(row.id)
    statsRow.value = { row, stats }
  } catch (e) {
    notifyError(e)
  }
}

/** 两值闭集走字面键(动态拼键域下限 3 ⇒ 不登记;字面消费方 = 本函数) */
function presentationLabel(p: AnnouncementDto['presentation']): string {
  return p === 'popup' ? t('announcement.presentation.popup') : t('announcement.presentation.center')
}

function rowActions(row: AnnouncementDto) {
  return [
    { key: 'stats', label: t('announcement.stats'), icon: BarChart3, onSelect: () => openStats(row) },
    { key: 'edit', label: t('common.edit'), icon: Pencil, onSelect: () => openEdit(row) },
    row.status === 'published'
      ? { key: 'withdraw', label: t('announcement.withdraw'), icon: EyeOff, onSelect: () => withdraw(row) }
      : { key: 'publish', label: t('announcement.publish'), icon: Send, onSelect: () => publish(row) },
    { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, onSelect: () => remove(row) },
  ]
}

function statusVariant(status?: AnnouncementDto['status']) {
  if (status === 'published') return 'default' as const
  if (status === 'withdrawn') return 'destructive' as const
  return 'outline' as const
}

function statusLabel(status?: AnnouncementDto['status']) {
  return t(`announcement.status.${status ?? 'draft'}`)
}

// ── WO-120 令④:公告表多选 + 批量删除(只读表豁免之外的可管理表)──
const batch = useBatchSelection(() => rows.value.map(r => r.id))
const batchBusy = ref(false)

async function runBatchDelete(): Promise<void> {
  const ids = [...batch.selected.value as Set<string>]
  if (ids.length === 0) return
  const ok = await useConfirm().ask({
    title: t('announcement.deleteTitle'),
    body: t('batch.selected', { n: ids.length }),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const result = await announcementsApi.batchRemove(ids)
    notifyBatchResult(result)
    for (const item of result.results.filter(x => !x.ok)) {
      notifyErrorText(batchErrorLabel(String(item.id), item.error))
    }
    for (const item of result.results.filter(x => x.ok)) dropAnnouncement(String(item.id))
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
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('nav.announcements')" :subtitle="t('announcement.adminSubtitle')">
      <template #actions>
        <Button data-testid="announcement-create" @click="openCreate">
          <MorphIcon :icon="Plus" reducedMotion="user" class="size-4" aria-hidden="true" />
          {{ t('announcement.create') }}
        </Button>
      </template>
    </PageHeader>

    <Card>
      <CardContent class="relative">
        <TablePanelSkeleton
          v-if="q.isPending.value"
          bare
          :gap="0"
          :rows="annPageSize"
          :toolbar="false"
        />
        <Empty v-else-if="rows.length === 0" class="py-10">
          <EmptyHeader>
            <EmptyTitle>{{ t('announcement.adminEmpty') }}</EmptyTitle>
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
              <!-- WO-120 令④:公告 = 可管理表 ⇒ 多选 -->
              <TableHead :class="COL.check.cls" data-col-display="control">
                <Checkbox
                  :model-value="batch.allSelected.value"
                  :indeterminate="batch.someSelected.value"
                  :aria-label="t('batch.selectAll')"
                  @update:model-value="() => batch.toggleAll()"
                />
              </TableHead>
              <TableHead :class="[COL.name.cls]" data-col-display="identity">{{ t('announcement.columnTitle') }}</TableHead>
              <TableHead :class="[COL.badge.cls]" data-col-display="metric">{{ t('announcement.columnStatus') }}</TableHead>
              <TableHead :class="[COL.label.cls]" data-col-display="metric" data-col-priority="secondary">{{ t('announcement.columnPresentation') }}</TableHead>
              <TableHead :class="[COL.num.cls]" data-col-display="metric" data-col-priority="secondary">{{ t('announcement.columnVersion') }}</TableHead>
              <TableHead :class="[COL.datetime.cls]" data-col-display="metric" data-col-priority="secondary">{{ t('announcement.columnPublished') }}</TableHead>
              <TableHead :class="[COL.action.cls, 'text-right']" data-col-display="action">{{ t('announcement.columnActions') }}</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow
              v-for="row in rowsPaged"
              :key="row.id"
              v-memo="[row, batch.selected.value.has(row.id)]"
              :data-testid="`announcement-admin-row-${row.id}`"
            >
              <TableCell :class="COL.check.cls">
                <Checkbox
                  :model-value="batch.isSelected(row.id)"
                  :aria-label="row.title"
                  @update:model-value="() => batch.toggle(row.id)"
                />
              </TableCell>
              <TableCell :class="[COL.name.cls]">
                <TruncatedText :text="row.title" class="font-medium" />
                <TruncatedText :text="row.body" :lines="1" class="text-xs text-muted-foreground" />
              </TableCell>
              <TableCell :class="[COL.badge.cls]">
                <Badge :variant="statusVariant(row.status)">
                  {{ statusLabel(row.status) }}
                </Badge>
                <Badge variant="outline" class="ml-1 text-2xs">{{ t(`announcement.level.${row.level}`) }}</Badge>
              </TableCell>
              <TableCell :class="[COL.label.cls]">
                <TruncatedText class="text-xs" :text="presentationLabel(row.presentation)" />
              </TableCell>
              <TableCell :class="[COL.num.cls]" class="tabular-nums text-xs">v{{ row.version }}</TableCell>
              <TableCell :class="[COL.datetime.cls]" class="text-xs text-muted-foreground">{{ row.published_at ?? EMPTY_VALUE }}</TableCell>
              <TableCell :class="[COL.action.cls]">
                <!-- 行内动作 = 下拉文本菜单(OBSIDIAN D1 定宽档;禁塞 5 枚文本钮撑列) -->
                <RowActions :items="rowActions(row)" />
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar
          class="mt-4"
          :page="annPage"
          :page-size="annPageSize"
          :total="rows.length"
          @update:page="(p: number) => (annPage = p)"
          @update:page-size="(s: number) => (annPageSize = s)"
        />
        </template>
        <LoadingOverlay :active="q.isFetching.value && !q.isPending.value" />
      </CardContent>
    </Card>

    <!-- 编辑对话框 -->
    <Dialog v-model:open="editorOpen">
      <DialogContent :class="DIALOG_WIDTH['2xl']">
        <DialogHeader>
          <DialogTitle>{{ editing ? t('common.edit') : t('announcement.create') }}</DialogTitle>
        </DialogHeader>
        <FieldGroup>
          <Field>
            <FieldLabel for="announcement-title" required>{{ t('announcement.fieldTitle') }}</FieldLabel>
            <Input id="announcement-title" v-model="draft.title" maxlength="200" data-testid="announcement-title" />
          </Field>
          <Field>
            <FieldLabel for="announcement-body" required>{{ t('announcement.fieldBody') }}</FieldLabel>
            <Textarea id="announcement-body" v-model="draft.body" rows="8" maxlength="20000" data-testid="announcement-body" />
          </Field>
          <div class="grid gap-4 sm:grid-cols-2">
            <Field>
              <FieldLabel for="announcement-category">{{ t('announcement.fieldCategory') }}</FieldLabel>
              <Select :model-value="draft.category" @update:model-value="(v) => (draft.category = String(v) as AnnouncementDto['category'])">
                <SelectTrigger id="announcement-category"><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="c in ['notice', 'maintenance', 'feature', 'security']" :key="c" :value="c">
                    {{ t(`announcement.category.${c}`) }}
                  </SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel for="announcement-level">{{ t('announcement.fieldLevel') }}</FieldLabel>
              <Select :model-value="draft.level" @update:model-value="(v) => (draft.level = String(v) as AnnouncementDto['level'])">
                <SelectTrigger id="announcement-level"><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="l in ['normal', 'important', 'critical']" :key="l" :value="l">
                    {{ t(`announcement.level.${l}`) }}
                  </SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel for="announcement-presentation">{{ t('announcement.fieldPresentation') }}</FieldLabel>
              <Select :model-value="draft.presentation" @update:model-value="(v) => (draft.presentation = String(v) as AnnouncementDto['presentation'])">
                <SelectTrigger id="announcement-presentation"><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value="center">{{ t('announcement.presentation.center') }}</SelectItem>
                  <SelectItem value="popup">{{ t('announcement.presentation.popup') }}</SelectItem>
                </SelectContent>
              </Select>
            </Field>
          </div>
        </FieldGroup>
        <DialogFooter>
          <Button variant="outline" @click="closeEditor">{{ t('common.cancel') }}</Button>
          <Button :disabled="saving || draftInvalid" data-testid="announcement-save" @click="save">
            {{ t('common.save') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 统计对话框 -->
    <Dialog :open="statsRow !== null" @update:open="(v: boolean) => { if (!v) statsRow = null }">
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('announcement.stats') }}</DialogTitle>
        </DialogHeader>
        <div v-if="statsRow" class="grid gap-2 text-sm" data-testid="announcement-stats">
          <KvRow :label="t('announcement.statAudience')"><span class="tabular-nums">{{ statsRow.stats.audience_total }}</span></KvRow>
          <KvRow :label="t('announcement.statViewed')"><span class="tabular-nums">{{ statsRow.stats.viewed_users }}</span></KvRow>
          <KvRow :label="t('announcement.statRead')"><span class="tabular-nums">{{ statsRow.stats.read_users }}</span></KvRow>
        </div>
      </DialogContent>
    </Dialog>
  </div>
</template>