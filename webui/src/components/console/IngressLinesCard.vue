<script setup lang="ts">
import { Globe, Pencil, Plus, RotateCw, Trash2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, type Ref } from 'vue'
import { batchErrorLabel } from '@/lib/batchErrorLabel'
import { notifyBatchResult, notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { ingressLinesApi } from '@/api'
import type { IngressLineDto } from '@/api'
import { t } from '@/locales'
import { EMPTY_VALUE } from '@/lib/format'
import { COL } from '@/lib/columns'
import { BatchToolbar, RowActions } from '@/lib/components'
import { Checkbox } from '@/components/ui/checkbox'
import { useBatchSelection } from '@/composables/useBatchSelection'
import StackTable from '@/components/app/StackTable.vue'
import TruncatedText from '@/components/app/TruncatedText.vue'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { useAsyncData } from '@/composables/useAsyncData'
import { useConfirm } from '@/composables/useConfirm'
import { invalidateServerState, PUBLIC_CONFIG_QUERY_KEY } from '@/lib/query'

/**
 * 对外线路登记(CHROMA_V1 D4,业主要求④「只需要展示 Base URL,且支持管理员添加、
 * 启用、停用」)。
 *
 * 旧形态是本页一枚 `<Textarea>` + 一次整块 `PUT /admin/settings`:
 * 「停用」在数据上不可表达(只能删掉再存)⇒ 拆成单实体清单,行级启停即时生效。
 * 线路 = 本实例对外的 origin(零路径);与「接入协议腿」正交(后者是编译期单源,
 * 不在此治理,见 `docs/TERMS.md` 四词正交表)。
 *
 * PALLADIUM_V1 D4(业主要求④「整理系统设置」的样本卡)本卡收的四笔账:
 * ① 一个字段只留**一处**提示,且策略文本走 `FieldDescription`(`placeholder` 只放形状示例)——
 *    旧形态三处提示位 + 备注策略塞进 placeholder,正面撞 HORIZON D5;
 * ② `ingressLinesOrigin` 一枚键当三个标签用(表头/字段/开关无障碍名)⇒ 开关名改为**该行身份**
 *    (与其它列表的 Switch 同口径,`ApiKeysPage.vue` 亦然);
 * ③ `form-row` 已自带 `align-items:flex-end; gap:.5rem`,行上再写 `items-end gap-3` 是复述且改值;
 * ④ `afterWrite()` 曾是**空函数体**却配一条「写完即刷公共配置总线」的注释(假注释 + 死钩子),
 *    现落实为真失效(SUMMIT D3 触发点①),注释自此说的是事实。
 */
const { ask } = useConfirm()

/**
 * SILICON_V1 D8(业主第四十二次后令⑧「对外接入地址功能太薄,不该占侧栏;要求准确命名」):
 * 本卡由**独立页**收编回**设置页 API 分区**(独立页物理退役,零第二份实现)。
 * 卡头按需渲染:设置分区需要卡题(其它设置卡都有),而收编前本卡无头
 * (实体页的页首已带题)。故 `title` 给出时才渲染 `CardHeader`。
 */
const props = withDefaults(defineProps<{ title?: string, description?: string }>(), {
  title: undefined,
  description: undefined,
})

// ZIRCONIUM_V1 D9(A-11 销项):读相位收编 `useAsyncData` 四相位 —— 骨架/错误重试/
// 空态/就绪互斥,V113 终态谓词;行级写走快照原位替换(赋值 = setQueryData,
// 与 patchItem 同一条写路径),零整表重取。
const listHandle = useAsyncData(() => ingressLinesApi.ingressLines())
const lines = listHandle.data as Ref<IngressLineDto[]>
/** 行级写操作在途 id(防连点;启停与删除共用) */
const busyId = ref<number | null>(null)

const draftName = ref('')
const draftOrigin = ref('')
const draftNote = ref('')
const adding = ref(false)

// 业主令⑨:接入地址可编辑(后端 PATCH 与客户端早已支持 origin/name/note;
// 旧形态只有新建/启停/删除,`dragId` 注释所称「编辑弹层」实际不存在)。
const editOpen = ref(false)
const editing = ref<IngressLineDto | null>(null)
const editName = ref('')
const editOrigin = ref('')
const editNote = ref('')
const savingEdit = ref(false)
const editOriginOk = computed(() => /^https?:\/\/[^/\s]+$/i.test(editOrigin.value.trim()))

function openEdit(line: IngressLineDto): void {
  editing.value = line
  editName.value = line.name
  editOrigin.value = line.origin
  editNote.value = line.note
  editOpen.value = true
}

async function saveEdit(): Promise<void> {
  const target = editing.value
  if (!target || !editOriginOk.value || savingEdit.value) return
  savingEdit.value = true
  try {
    const updated = await ingressLinesApi.updateIngressLine(target.id, {
      origin: editOrigin.value.trim(),
      name: editName.value.trim(),
      note: editNote.value.trim(),
    })
    listHandle.patchItem<IngressLineDto>(l => l.id === target.id, () => updated)
    editOpen.value = false
    notifySuccess('consoleSettings.ingressLinesUpdated')
    await afterWrite()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    savingEdit.value = false
  }
}

/**
 * 客户端形状判据 = 后端 `db::settings::is_valid_ingress_line` 的同源镜像
 * (origin 形态,禁路径/禁空白)。写失败仍以服务端稳定码为准,本判据只负责
 * 「添加」钮的即时禁用,不构成第二事实源(服务端仍会拒)。
 */
const originShapeOk = computed(() => /^https?:\/\/[^/\s]+$/i.test(draftOrigin.value.trim()))
const canAdd = computed(() => originShapeOk.value && !adding.value)

/** 写后一律刷公共配置(线路是公开配置面,密钥页直接消费;失效唯一入口 = `lib/query.ts`)。 */
async function afterWrite(): Promise<void> {
  await invalidateServerState(PUBLIC_CONFIG_QUERY_KEY)
}

async function addLine() {
  if (!canAdd.value) return
  adding.value = true
  try {
    const line = await ingressLinesApi.createIngressLine({
      origin: draftOrigin.value.trim(),
      name: draftName.value.trim(),
      note: draftNote.value.trim() || undefined,
    })
    // 服务端登记序 = 展示序(首条 = 缺省 Base URL)⇒ 新行追加在尾,不排序
    lines.value = [...(lines.value ?? []), line]
    draftName.value = ''
    draftOrigin.value = ''
    draftNote.value = ''
    notifySuccess('consoleSettings.ingressLinesAdded')
    await afterWrite()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    adding.value = false
  }
}

async function toggleLine(line: IngressLineDto, next: boolean) {
  busyId.value = line.id
  try {
    const updated = await ingressLinesApi.updateIngressLine(line.id, { is_enabled: next })
    listHandle.patchItem<IngressLineDto>(l => l.id === line.id, () => updated)
    notifySuccess(next ? 'consoleSettings.ingressLinesEnabled' : 'consoleSettings.ingressLinesDisabled')
    await afterWrite()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

/**
 * STRONTIUM_V1 D11(业主令⑬「排序用拖拽,不用上下移动按钮」):HTML5 原生拖拽
 * (dragstart/dragover/drop;零新依赖)—— 拖落即**立刻整序提交**
 * `PUT /admin/ingress-lines/order`(reorder API 已在,CHROMIUM D5 语义不变)。
 * 失败即回滚到服务端序(`load()`),不留半排状态;`busyId` 冻结拖拽期间的写竞态。
 * (键序可达性:触屏/键盘用户经行内 Switch/删除之外仍有编辑弹层可改 origin,
 * 排序属桌面管理台低频动作,业主令明示弃按钮。)
 */
const dragId = ref<number | null>(null)
const dragOverId = ref<number | null>(null)

function onDragStart(line: IngressLineDto, e: DragEvent): void {
  if (busyId.value !== null) { e.preventDefault(); return }
  dragId.value = line.id
  e.dataTransfer?.setData('text/plain', String(line.id))
  e.dataTransfer!.effectAllowed = 'move'
}

function onDragOver(line: IngressLineDto, e: DragEvent): void {
  if (dragId.value === null || dragId.value === line.id) return
  e.preventDefault()
  e.dataTransfer!.dropEffect = 'move'
  dragOverId.value = line.id
}

function onDragLeave(line: IngressLineDto): void {
  if (dragOverId.value === line.id) dragOverId.value = null
}

async function onDrop(line: IngressLineDto, e: DragEvent): Promise<void> {
  e.preventDefault()
  const fromId = dragId.value
  dragOverId.value = null
  dragId.value = null
  if (fromId === null || fromId === line.id) return
  await reorderTo(fromId, line.id)
}

async function reorderTo(fromId: number, toId: number): Promise<void> {
  const from = lines.value.findIndex(l => l.id === fromId)
  const to = lines.value.findIndex(l => l.id === toId)
  if (from < 0 || to < 0) return
  const next = [...lines.value]
  const [moved] = next.splice(from, 1)
  next.splice(to, 0, moved!)
  const prev = lines.value
  lines.value = next
  busyId.value = fromId
  try {
    lines.value = await ingressLinesApi.orderIngressLines(next.map(l => l.id))
    notifySuccess('consoleSettings.ingressLinesReordered')
    await afterWrite()
  }
  catch (e) {
    lines.value = prev
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}

/** 展示名:未起名回落 origin(名称是**展示属性**不是身份,禁把 origin 复制进 name 列) */
function displayNameOf(line: IngressLineDto): string {
  return line.name || line.origin
}

// ── WO-120 令④⑤:入口线路 = 可管理表 ⇒ 多选 + 批量删除;行内改图标菜单 ──
const batch = useBatchSelection(() => (lines.value ?? []).map(l => l.id))
const batchBusy = ref(false)

async function runBatchDelete(): Promise<void> {
  const ids = [...batch.selected.value as Set<number>]
  if (ids.length === 0) return
  const ok = await ask({
    title: t('consoleSettings.ingressLinesDeleteTitle'),
    body: t('batch.selected', { n: ids.length }),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  batchBusy.value = true
  try {
    const result = await ingressLinesApi.batchIngressLines(ids, 'delete')
    notifyBatchResult(result)
    for (const item of result.results.filter(x => !x.ok)) {
      notifyErrorText(batchErrorLabel(item.id, item.error))
    }
    for (const item of result.results.filter(x => x.ok)) {
      lines.value = (lines.value ?? []).filter(l => String(l.id) !== item.id)
    }
    batch.clear()
    await afterWrite()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    batchBusy.value = false
  }
}

async function removeLine(line: IngressLineDto) {
  const ok = await ask({
    title: t('consoleSettings.ingressLinesDeleteTitle'),
    body: t('consoleSettings.ingressLinesDeleteBody', { origin: line.origin }),
    destructive: true,
  })
  if (!ok) return
  busyId.value = line.id
  try {
    await ingressLinesApi.deleteIngressLine(line.id)
    lines.value = (lines.value ?? []).filter(l => l.id !== line.id)
    notifySuccess('consoleSettings.ingressLinesDeleted')
    await afterWrite()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busyId.value = null
  }
}
</script>

<template>
  <!-- MOLYBDENUM_V1 D4:卡宽改**满宽** —— 本页是实体页,同级实体页(提供商/用户)
       均满宽;`CARD_W.roster` 是设置面轨道,封顶后在宽屏留大片右空白且跨页节奏不一
       (旧注释「含四列清单 ⇒ roster 档」把设置面轨道外溢到实体页,V80 的本义是
       「同页同轨」而非「全站封顶」)。 -->
  <Card>
    <!-- SILICON_V1 D8:卡题只在调用方给出时渲染(设置分区要,实体页不要)。
         旧注释在册:NIOBIUM D5(V123)照出「页题与卡题同串」= V83 一枚键当两处题名,
         故实体页形态的卡头整块删除;现收编回设置分区,题名与页题不再同屏重复。 -->
    <CardHeader v-if="props.title">
      <CardTitle>{{ props.title }}</CardTitle>
      <CardDescription v-if="props.description">{{ props.description }}</CardDescription>
    </CardHeader>
    <CardContent class="flex flex-col gap-4">
      <!-- ZIRCONIUM_V1 D9(V113/A-11):四相位互斥 —— 骨架 / 错误重试 / 空态 / 就绪 -->
      <div
        v-if="listHandle.phase.value === 'loading'"
        class="flex flex-col gap-2"
        data-testid="ingress-lines-loading"
      >
        <Skeleton class="h-10" />
        <Skeleton class="h-10" />
      </div>
      <Empty v-else-if="listHandle.phase.value === 'error'">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="RotateCw" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('consoleSettings.ingressLinesLoadFailed') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <Empty v-else-if="(lines?.length ?? 0) === 0">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="Globe" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('consoleSettings.ingressLinesEmpty') }}</EmptyTitle>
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
            <!-- WO-120 令④:入口线路 = 可管理表 ⇒ 多选 -->
            <TableHead :class="COL.check.cls" data-col-display="control">
              <Checkbox
                :model-value="batch.allSelected.value"
                :indeterminate="batch.someSelected.value"
                :aria-label="t('batch.selectAll')"
                @update:model-value="() => batch.toggleAll()"
              />
            </TableHead>
            <!-- CHROMIUM_V1 D5(业主 R4):名称 + Base URL + 备注 + 状态 + 操作 五列 -->
            <TableHead :class="COL.name.cls" data-col-display="identity">
              {{ t('consoleSettings.ingressLinesName') }}
            </TableHead>
            <TableHead :class="COL.text.cls" data-col-display="mono" data-col-priority="secondary">
              {{ t('consoleSettings.ingressLinesOrigin') }}
            </TableHead>
            <TableHead :class="COL.text.cls" data-col-display="multi" data-col-priority="secondary">
              {{ t('consoleSettings.ingressLinesNoteLabel') }}
            </TableHead>
            <TableHead :class="COL.state.cls">
              {{ t('metrics.status') }}
            </TableHead>
            <TableHead :class="COL.action.cls" />
          </TableRow>
        </TableHeader>
        <TableBody>
          <TableRow
            v-for="line in lines ?? []"
            :key="line.id"
            draggable="true"
            v-memo="[line, batch.selected.value.has(line.id), busyId === line.id]"
            data-testid="ingress-row"
            :class="[busyId !== null ? 'cursor-wait' : 'cursor-grab active:cursor-grabbing', dragOverId === line.id ? 'border-t-2 border-t-primary' : '']"
            @dragstart="onDragStart(line, $event)"
            @dragover="onDragOver(line, $event)"
            @dragleave="onDragLeave(line)"
            @drop="onDrop(line, $event)"
            @dragend="dragId = null; dragOverId = null"
          >
            <TableCell :class="COL.check.cls" @click.stop>
              <Checkbox
                :model-value="batch.isSelected(line.id)"
                :aria-label="displayNameOf(line)"
                @update:model-value="() => batch.toggle(line.id)"
              />
            </TableCell>
            <TableCell :class="COL.name.cls">
              <TruncatedText
                class="font-medium"
                :text="displayNameOf(line)"
              />
            </TableCell>
            <TableCell :class="COL.text.cls">
              <TruncatedText
                class="font-mono"
                :text="line.origin"
              />
            </TableCell>
            <TableCell :class="COL.text.cls">
              <TruncatedText
                v-if="line.note"
                :text="line.note"
              />
              <span v-else>{{ EMPTY_VALUE }}</span>
            </TableCell>
            <TableCell :class="COL.state.cls">
              <Switch
                :model-value="line.is_enabled"
                :disabled="busyId === line.id"
                :aria-label="line.origin"
                @update:model-value="(v: boolean) => toggleLine(line, v)"
              />
            </TableCell>
            <TableCell :class="COL.action.cls" @click.stop>
              <!-- WO-120 令⑤:行内动作 = 图标菜单(RowActions) -->
              <RowActions :items="[
                { key: 'edit', label: t('common.edit'), icon: Pencil, disabled: busyId === line.id, onSelect: () => openEdit(line) },
                { key: 'delete', label: t('common.delete'), icon: Trash2, destructive: true, disabled: busyId === line.id, onSelect: () => { void removeLine(line) } },
              ]" />
            </TableCell>
          </TableRow>
        </TableBody>
      </StackTable>
      </template>

      <!-- 添加行:清单在上、输入在下(全站两池同纪律,MERIDIAN D4)。
           `form-row` 已自带窄屏堆叠与 `align-items:flex-end` ⇒ 行内不再复述(③)。 -->
      <form
        class="form-row"
        @submit.prevent="addLine"
      >
        <Field class="min-w-0 flex-1">
          <FieldLabel for="ingress-name">{{ t('consoleSettings.ingressLinesName') }}</FieldLabel>
          <Input
            id="ingress-name"
            v-model="draftName"
            maxlength="64"
          />
        </Field>
        <Field class="min-w-0 flex-1">
          <FieldLabel for="ingress-origin">{{ t('consoleSettings.ingressLinesOrigin') }}</FieldLabel>
          <Input
            id="ingress-origin"
            v-model="draftOrigin"
            placeholder="https://gw.example.com"
            :aria-invalid="draftOrigin.trim() !== '' && !originShapeOk"
          />
          <FieldError v-if="draftOrigin.trim() !== '' && !originShapeOk" :errors="[t('common.errIngressLine')]" />
          <FieldDescription>{{ t('consoleSettings.ingressLinesRule') }}</FieldDescription>
        </Field>
        <Field class="min-w-0 flex-1">
          <FieldLabel for="ingress-note">{{ t('consoleSettings.ingressLinesNoteLabel') }}</FieldLabel>
          <!-- 策略提示走描述行,不塞 placeholder(HORIZON D5:窄屏 placeholder 会被截断读不全) -->
          <Input
            id="ingress-note"
            v-model="draftNote"
            maxlength="120"
          />
        </Field>
        <Button
          type="submit"
          :disabled="!canAdd"
        >
          <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
          {{ t('consoleSettings.ingressLinesAdd') }}
        </Button>
      </form>

      <Dialog v-model:open="editOpen">
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{{ t('consoleSettings.ingressLinesEditTitle') }}</DialogTitle>
          </DialogHeader>
          <div class="flex flex-col gap-4">
            <Field>
              <FieldLabel for="ingress-edit-name">{{ t('consoleSettings.ingressLinesName') }}</FieldLabel>
              <Input
                id="ingress-edit-name"
                v-model="editName"
                maxlength="64"
              />
            </Field>
            <Field :data-invalid="!editOriginOk">
              <FieldLabel for="ingress-edit-origin" required>{{ t('consoleSettings.ingressLinesOrigin') }}</FieldLabel>
              <Input
                id="ingress-edit-origin"
                v-model="editOrigin"
                placeholder="https://gw.example.com"
                :aria-invalid="!editOriginOk"
              />
              <FieldError v-if="!editOriginOk" :errors="[t('common.errIngressLine')]" />
              <FieldDescription>{{ t('consoleSettings.ingressLinesRule') }}</FieldDescription>
            </Field>
            <Field>
              <FieldLabel for="ingress-edit-note">{{ t('consoleSettings.ingressLinesNoteLabel') }}</FieldLabel>
              <Input
                id="ingress-edit-note"
                v-model="editNote"
                maxlength="120"
              />
            </Field>
          </div>
          <DialogFooter>
            <Button
              variant="outline"
              :disabled="savingEdit"
              @click="editOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              :disabled="savingEdit || !editOriginOk"
              @click="saveEdit"
            >
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </CardContent>
  </Card>
</template>
