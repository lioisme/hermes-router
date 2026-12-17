<script setup lang="ts">
/**
 * 识别单面板（IODINE_V1 D5；第八十三次业主令④）。
 *
 * 令④：「客户端识别与模型厂商识别除数据外完全一致；当前图标位置不同，客户端
 * 缺开关和更多按钮。」
 *
 * 本件是**唯一**实现：两 Tab 的列集/列序/列宽/开关列/菜单/页级动作/表单布局
 * 全部同构；domain 差异只经 `IdentificationAdapter`（数据字段、模式语法、图标槽、
 * 文案键）。禁 `if (domain === ...)` 的布局分支。
 */
import { computed, ref } from 'vue'
import { useUiStore } from '@/stores/ui'
import { EllipsisVertical, Pencil, Plus, Trash, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { useAsyncData } from '@/composables/useAsyncData'
import { useBatchSelection } from '@/composables/useBatchSelection'
import { useConfirm } from '@/composables/useConfirm'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { t } from '@/locales'
import { formatEpochSeconds } from '@/lib/format'
import { COL } from '@/lib/columns'
import { DIALOG_WIDTH } from '@/lib/dialog'
import {
  validIdentificationName,
  type IdentificationAdapter,
  type IdentificationOp,
  type IdentificationRow,
} from '@/lib/domain/identification'
import {
  BatchToolbar,
  FilterBar,
  IdentityIcon,
  LoadingButton,
  LoadingOverlay,
  NumberInput,
  PagerBar,
  SearchInput,
  TruncatedText,
} from '@/lib/components'
import TablePanelSkeleton from '@/components/app/TablePanelSkeleton.vue'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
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
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { StackTable } from '@/lib/components'
import { FieldLabel } from '@/components/ui/field'

const props = defineProps<{ adapter: IdentificationAdapter }>()

const listHandle = useAsyncData<IdentificationRow[]>(signal => props.adapter.list(signal))
const items = computed(() => listHandle.data.value ?? [])
// 业主令 2026-12-11 第二批：工具栏同排（搜索 = 板块内筛选，客户端已加载集合过滤）。
const itemQuery = ref('')
const filteredItems = computed(() => {
  const q = itemQuery.value.trim().toLowerCase()
  const all = items.value
  if (q === '') return all
  return all.filter(r =>
    r.displayName.toLowerCase().includes(q)
    || r.name.toLowerCase().includes(q)
    || r.pattern.toLowerCase().includes(q),
  )
})
// WO-123 令⑨:身份表接分页器(人均少量行 = 客户端分页足够)
const ui = useUiStore()
const itemPage = ref(1)
const itemPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; itemPage.value = 1 } })
const itemsPaged = computed(() => filteredItems.value.slice((itemPage.value - 1) * itemPageSize.value, itemPage.value * itemPageSize.value))

function reload(): void {
  void listHandle.run()
}

function insertByPriority(rows: IdentificationRow[], next: IdentificationRow): IdentificationRow[] {
  const out = rows.slice()
  let i = out.findIndex(it => it.priority > next.priority || (it.priority === next.priority && it.id > next.id))
  if (i < 0) i = out.length
  out.splice(i, 0, next)
  return out
}

function createdAtText(epochSec: number): string {
  // CALIFORNIUM_V1 D5(CF-15):epoch→显示单源 formatEpochSeconds(守卫非有限值,
  // 灭裸 `new Date(...).toISOString()` 的 RangeError 家族;V21 同律)
  return formatEpochSeconds(epochSec)
}

// ── 行内启停（受控 Switch + 快照就地）──
const toggleBusy = ref<number | null>(null)

async function setActive(item: IdentificationRow, active: boolean): Promise<void> {
  toggleBusy.value = item.id
  try {
    const updated = await props.adapter.update(item.id, { isActive: active })
    await listHandle.applySnapshot<IdentificationRow>(row => row.id === item.id, () => updated)
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    toggleBusy.value = null
  }
}

// ── 批量 ──
// MOSCOVIUM_V1 D8(令⑧根修):可选集排除内置行(B1 根因 —— 旧形内置行可勾选,
// 批量删除整批 409 builtin_protected);行级勾选框同步禁用。
// WO-120 令⑦:一切行等价(内置标记不再影响可选性)
const batch = useBatchSelection(() => items.value.map(it => it.id))
const batchBusy = ref(false)
const { ask } = useConfirm()

async function runBatch(op: IdentificationOp): Promise<void> {
  const ids = [...batch.selected.value].map(Number)
  if (ids.length === 0) return
  const ok = await ask({
    title: t(`batch.${op}`, { n: ids.length }),
    confirmText: t('common.confirm'),
    destructive: op === 'delete',
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const r = await props.adapter.batchOp(ids, op)
    // MOSCOVIUM_V1 D8(令⑧):逐项诚实应用 —— 只动 ok 项,失败项报明细
    // (B3 根因:旧形只认 affected 并本地删全部选中 = 假成功)。
    notifySuccess('clientWhitelist.batchDone', { n: r.affected })
    for (const item of r.items) {
      const id = Number(item.id)
      if (!item.ok) {
        notifyErrorText(batchErrorLabel(item.id, item.error))
        continue
      }
      if (op === 'delete') {
        listHandle.removeItem<IdentificationRow>(row => row.id === id)
      }
      else {
        listHandle.patchItem<IdentificationRow>(
          row => row.id === id,
          row => ({ ...row, isActive: op === 'enable' }),
        )
      }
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

// ── 页级同步动作（client = 恢复内置；vendor = 再归因）──
const syncing = ref(false)

async function syncBuiltin(): Promise<void> {
  if (!props.adapter.sync) return;
  const ok = await ask({
    title: t('identification.syncConfirmTitle'),
    body: t('identification.syncConfirmBody'),
    confirmText: t('common.confirm'),
  })
  if (!ok) return
  syncing.value = true
  try {
    const r = await props.adapter.sync()
    notifySuccess(props.adapter.labels.syncDone, { n: r.count })
    reload()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    syncing.value = false
  }
}

// ── 删除（内置行 UI 禁用 + 服务端 409 兜底）──
async function remove(item: IdentificationRow): Promise<void> {
  const ok = await ask({
    title: t(props.adapter.labels.deleteConfirmTitle),
    body: t(props.adapter.labels.deleteConfirmBody),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await props.adapter.remove(item.id)
    listHandle.removeItem<IdentificationRow>(row => row.id === item.id)
    notifySuccess('common.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}

// ── 新建 / 编辑（同一表单双态；name 仅创建态可填）──
const dialogOpen = ref(false)
const editing = ref<IdentificationRow | null>(null)
const formName = ref('')
const formDisplayName = ref('')
const formPattern = ref('')
const formPriority = ref<number | undefined>(100)
const formColor = ref('')
const submitting = ref(false)

function openCreate(): void {
  editing.value = null
  formName.value = ''
  formDisplayName.value = ''
  formPattern.value = ''
  formPriority.value = 100
  formColor.value = ''
  dialogOpen.value = true
}

function openEdit(item: IdentificationRow): void {
  editing.value = item
  formName.value = item.name
  formDisplayName.value = item.displayName
  formPattern.value = item.pattern
  formPriority.value = item.priority
  formColor.value = item.color ?? ''
  dialogOpen.value = true
}

function validateForm(): boolean {
  if (editing.value === null && !validIdentificationName(formName.value)) {
    notifyErrorText(t(props.adapter.labels.invalidName))
    return false
  }
  if (!props.adapter.validatePattern(formPattern.value)) {
    notifyErrorText(t(props.adapter.labels.invalidPattern))
    return false
  }
  const display = formDisplayName.value.trim()
  if (display.length < 1 || display.length > 64) {
    notifyErrorText(t(props.adapter.labels.invalidDisplay))
    return false
  }
  return true
}

async function submitForm(): Promise<void> {
  if (!validateForm()) return
  submitting.value = true
  try {
    const input = {
      name: formName.value.trim(),
      displayName: formDisplayName.value.trim(),
      pattern: formPattern.value.trim(),
      priority: formPriority.value ?? 100,
      color: formColor.value.trim() || null,
    }
    if (editing.value === null) {
      const created = await props.adapter.create(input)
      listHandle.data.value = insertByPriority(listHandle.data.value ?? [], created)
      notifySuccess('common.createSuccess')
    }
    else {
      const updated = await props.adapter.update(editing.value.id, input)
      await listHandle.applySnapshot<IdentificationRow>(row => row.id === updated.id, () => updated)
      notifySuccess('common.updateSuccess')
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
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- 页级动作槽：两 domain 同位置/同序（[同步内置] [新建]）。 -->
    <Card>
      <!-- URANIUM D1(令①):同步/新建动作并入卡头 CardAction(UsersPanel PALLADIUM D5 同律),卡外动作行退役 -->
      <CardContent class="flex flex-col gap-4">
        <FilterBar>
          <SearchInput v-model="itemQuery" :placeholder="t('common.search')" testid="identification-search" />
          <template #actions>
            <LoadingButton
              v-if="props.adapter.sync"
              variant="outline"
              :loading="syncing"
              @click="syncBuiltin"
            >
              {{ t(props.adapter.labels.sync) }}
            </LoadingButton>
            <Button @click="openCreate">
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('clientWhitelist.createAction') }}
            </Button>
          </template>
        </FilterBar>
        <BatchToolbar
          v-if="items.length > 0"
          :count="batch.count.value"
          :busy="batchBusy"
          @action="runBatch"
          @clear="batch.clear()"
        />
        <div class="relative">
          <TablePanelSkeleton
            v-if="listHandle.phase.value === 'loading'"
            bare
            :gap="4"
            :rows="itemPageSize"
            :toolbar="false"
          />
          <Empty v-else-if="listHandle.error.value" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty v-else-if="items.length === 0" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t(props.adapter.labels.empty) }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <!-- 识别注册表 = 常规表格:不挂 wide-scroll(业主令④:禁横向滑动,
               超长内容省略 + Tooltip)。列宽取有界档,合计 ≤ TABLE_CONTENT_MIN_PX。 -->
          <StackTable v-else>
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.check.cls">
                  <Checkbox
                    :model-value="batch.allSelected.value"
                    :indeterminate="batch.someSelected.value"
                    :aria-label="t('batch.selectAll')"
                    @update:model-value="batch.toggleAll()"
                  />
                </TableHead>
                <TableHead :class="COL.ref.cls" data-col-display="identity">{{ t('clientWhitelist.columnDisplayName') }}</TableHead>
                <TableHead :class="COL.ref.cls" data-col-priority="secondary">{{ t('clientWhitelist.columnName') }}</TableHead>
                <!-- THORIUM D5(TF-04,令⑥):模式串 = 多行枚举载体 ⇒ 显式 `multi` 八型
                     (卡片档独占整行 + 完整换行;旧 text 档 truncate 在窄档把
                     contains:… 串截到 133px = 「参数换行异常/内容被截断」)。 -->
                <TableHead :class="COL.badge.cls" data-col-display="multi" data-col-priority="secondary">{{ t('clientWhitelist.columnPattern') }}</TableHead>
                <TableHead :class="COL.num.cls">{{ t('clientWhitelist.columnPriority') }}</TableHead>
                <!-- m01 [iii]:卡片档 datetime 裸文本半宽格装不下 19 字时间戳墨宽
                     ⇒ 卡片档独占整行(multi);表格档宽度零扰动(V25 可预测列不挂省略件)。 -->
                <TableHead :class="COL.datetime.cls" data-col-display="multi" data-col-priority="secondary">{{ t('clientWhitelist.columnCreatedAt') }}</TableHead>
                <TableHead :class="COL.state.cls" data-col-kind="state" data-col-display="control">{{ t('common.status') }}</TableHead>
                <TableHead :class="COL.action.cls" />
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow
                v-for="item in itemsPaged"
                :key="item.id"
                v-memo="[item, toggleBusy === item.id, batch.isSelected(item.id)]"
              >
                <TableCell :class="COL.check.cls">
                  <Checkbox
                    :model-value="batch.isSelected(item.id)"
                    :aria-label="item.displayName"
                    @update:model-value="batch.toggle(item.id)"
                  />
                </TableCell>
                <!-- WO-164 令①:名称列 = lobehub 权威展示名(首列可见身份);
                     标识列 = 稳定匹配键(slug,mono)。 -->
                <TableCell :class="COL.ref.cls">
                  <span class="flex min-w-0 items-center gap-2">
                    <IdentityIcon
                      :domain="props.adapter.domain"
                      :name="item.name"
                      :label="item.displayName"
                    />
                    <span
                      v-if="item.color"
                      class="size-3 shrink-0 rounded-full"
                      :style="{ backgroundColor: item.color }"
                      aria-hidden="true"
                    />
                    <TruncatedText :text="item.displayName" />
                  </span>
                </TableCell>
                <TableCell :class="[COL.ref.cls, 'font-mono']">
                  <TruncatedText :text="item.name" />
                </TableCell>
                <TableCell :class="[COL.badge.cls, 'font-mono']">
                  <TruncatedText :text="item.pattern" />
                </TableCell>
                <TableCell :class="[COL.num.cls, 'tabular-nums']">
                  {{ item.priority }}
                </TableCell>
                <TableCell :class="COL.datetime.cls" class="text-muted-foreground">
                  {{ createdAtText(item.createdAt) }}
                </TableCell>
                <TableCell :class="COL.state.cls" @click.stop>
                  <span class="flex justify-end">
                    <Switch
                      :model-value="item.isActive"
                      :disabled="toggleBusy === item.id"
                      :aria-label="item.name"
                      @update:model-value="(v: boolean) => setActive(item, v)"
                    />
                  </span>
                </TableCell>
                <TableCell :class="COL.action.cls" @click.stop>
                  <div class="flex items-center justify-end gap-2">
                    <DropdownMenu>
                      <DropdownMenuTrigger as-child>
                        <Button
                          data-testid="row-more"
                          variant="ghost"
                          size="icon-sm"
                          :aria-label="t('common.moreActions')"
                        >
                          <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
                        </Button>
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end" class="w-44">
                        <DropdownMenuItem @click="openEdit(item)">
                          <MorphIcon :icon="Pencil" reducedMotion="user" data-icon="inline-start" />
                          {{ t('common.edit') }}
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <!-- WO-120 令⑦:内置行保护退役(一切行等价可删) -->
                        <DropdownMenuItem
                          class="text-destructive focus:text-destructive"
                          @click="remove(item)"
                        >
                          <MorphIcon :icon="Trash" reducedMotion="user" data-icon="inline-start" />
                          {{ t('common.delete') }}
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </div>
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <PagerBar
            class="mt-4"
            :page="itemPage"
            :page-size="itemPageSize"
            :total="filteredItems.length"
            @update:page="(p: number) => (itemPage = p)"
            @update:page-size="(s: number) => (itemPageSize = s)"
          />
          <LoadingOverlay :active="listHandle.loadedOnce.value && listHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <Dialog :open="dialogOpen" @update:open="(v: boolean) => (dialogOpen = v)">
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>
            {{ editing ? t(props.adapter.labels.editTitle) : t(props.adapter.labels.createTitle) }}
          </DialogTitle>
        </DialogHeader>
        <form novalidate class="flex flex-col gap-4" @submit.prevent="submitForm">
          <div v-if="editing === null" class="flex flex-col gap-1.5">
            <FieldLabel for="ident-name">{{ t('clientWhitelist.fieldName') }}</FieldLabel>
            <Input
              id="ident-name"
              v-model="formName"
              autocomplete="off"
              :placeholder="t('clientWhitelist.fieldNamePlaceholder')"
            />
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="ident-display">{{ t('clientWhitelist.fieldDisplayName') }}</FieldLabel>
            <Input id="ident-display" v-model="formDisplayName" autocomplete="off" />
          </div>
          <div class="flex flex-col gap-1.5">
            <FieldLabel for="ident-pattern">{{ t('clientWhitelist.fieldPattern') }}</FieldLabel>
            <Input
              id="ident-pattern"
              v-model="formPattern"
              autocomplete="off"
              class="font-mono"
              :placeholder="props.adapter.patternPlaceholderKey ? t(props.adapter.patternPlaceholderKey) : undefined"
            />
          </div>
          <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <div class="flex flex-col gap-1.5">
              <FieldLabel for="ident-priority">{{ t('clientWhitelist.fieldPriority') }}</FieldLabel>
              <NumberInput
                id="ident-priority"
                v-model="formPriority"
                :min="0"
                :max="100000"
                class="tabular-nums"
              />
            </div>
            <div class="flex flex-col gap-1.5">
              <FieldLabel for="ident-color">{{ t('clientWhitelist.fieldColor') }}</FieldLabel>
              <Input
                id="ident-color"
                v-model="formColor"
                autocomplete="off"
                :placeholder="t('clientWhitelist.colorPlaceholder')"
              />
            </div>
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" @click="dialogOpen = false">
              {{ t('common.cancel') }}
            </Button>
            <LoadingButton type="submit" :loading="submitting">
              {{ editing ? t('common.save') : t('common.create') }}
            </LoadingButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </div>
</template>
