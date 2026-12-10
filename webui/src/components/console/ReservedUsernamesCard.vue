<script setup lang="ts">
/**
 * 保留名群组卡片(AURUM_V1 D6/D7):群组 = 管理维度(分类/一键操作/归属),
 * 名单 = 强制维度(平铺唯一,注册与自助改名受限,管理员改资料豁免)。
 * 内置五组目录单源在后端(account::reserved::BUILTIN_GROUPS):
 * 逐组「一键添加内置」与全局「一键恢复内置」均为幂等重播,已删名重现。
 */
import { ChevronDown, ChevronUp, Pencil, Plus, RotateCcw, Sparkles, X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { onMounted, ref } from 'vue'
import { notifyError, notifySuccess } from '@/lib/notify'
import { reservedNamesApi } from '@/api'
import type { ReservedGroupDto } from '@/api'
import { t } from '@/locales'
// ZENITH D1:建组/改名按服务端同径名称序(name)原位插入
import { insertSorted } from '@/lib/list'
import { CARD_W } from '@/lib/cards'
import AppTooltip from '@/components/app/AppTooltip.vue'
import { Button } from '@/components/ui/button'
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from '@/components/ui/collapsible'
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Field, FieldDescription } from '@/components/ui/field'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Input } from '@/components/ui/input'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { useConfirm } from '@/composables/useConfirm'

const { ask } = useConfirm()

const loading = ref(true)
const busy = ref(false)
const groups = ref<ReservedGroupDto[]>([])

// 新建组
const addGroupOpen = ref(false)
const newGroupName = ref('')
// 逐组加名
const addNameFor = ref<number | null>(null)
const newNameFor = ref('')
// 改组名
const renameFor = ref<ReservedGroupDto | null>(null)
const renameValue = ref('')

async function load() {
  loading.value = true
  try {
    groups.value = await reservedNamesApi.reservedGroups()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
}

onMounted(load)

async function createGroup() {
  const name = newGroupName.value.trim()
  if (!name) return
  busy.value = true
  try {
    const created = await reservedNamesApi.createReservedGroup(name)
    newGroupName.value = ''
    addGroupOpen.value = false
    // ZENITH D1:创建快照 → 名称序原位插入(零整表重取)
    groups.value = insertSorted(groups.value, created, g => g.name)
    notifySuccess('common.createSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

async function renameGroup() {
  if (!renameFor.value) return
  const name = renameValue.value.trim()
  if (!name || name === renameFor.value.name) {
    renameFor.value = null
    return
  }
  busy.value = true
  try {
    const updated = await reservedNamesApi.renameReservedGroup(renameFor.value.id, name)
    renameFor.value = null
    // ZENITH D1:快照回传 → 原位替换;改名可能跨名称序位置,重插保持服务端序
    groups.value = insertSorted(groups.value.filter(g => g.id !== updated.id), updated, g => g.name)
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

async function deleteGroup(g: ReservedGroupDto) {
  const ok = await ask({
    title: t('aurum.reservedGroup.deleteTitle'),
    body: t('aurum.reservedGroup.deleteBody', { name: g.name, count: g.names.length }),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await reservedNamesApi.deleteReservedGroup(g.id)
    // ZENITH D1:行级移除(零整表重取)
    groups.value = groups.value.filter(x => x.id !== g.id)
    notifySuccess('common.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}

/** 逐组「一键添加内置」(目录内组才有效;幂等) */
async function seedGroup(g: ReservedGroupDto) {
  busy.value = true
  try {
    const added = await reservedNamesApi.seedReservedGroup(g.id)
    notifySuccess('aurum.reservedGroup.seeded', { added })
    // ZENITH D1 豁免:seed 响应仅返回 added 计数、不含名单行快照,需一次重取
    await load()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

/** 全局「一键恢复内置」:缺组建组、缺名补名,已删名重现 */
async function restoreBuiltin() {
  busy.value = true
  try {
    const r = await reservedNamesApi.restoreReservedBuiltin()
    notifySuccess('aurum.reservedGroup.restored', { groups: r.groups_created, names: r.names_added })
    // ZENITH D1 豁免:restore 响应仅返回计数、不含组/名单行快照,需一次重取
    await load()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

async function addName(g: ReservedGroupDto) {
  const name = newNameFor.value.trim()
  if (!name) return
  busy.value = true
  try {
    await reservedNamesApi.addReservedName(name, g.id)
    newNameFor.value = ''
    addNameFor.value = null
    // ZENITH D1:端点无回传快照 → 以本地已知条目原位并入(created_at 仅占位,列表不展示)
    groups.value = groups.value.map(x => x.id === g.id
      ? { ...x, names: [...x.names, { name, group_id: g.id, source: 'custom' as const, reason: '', created_at: new Date().toISOString() }] }
      : x)
    notifySuccess('common.createSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

async function removeName(name: string) {
  const ok = await ask({
    title: t('consoleSettings.reservedDeleteTitle'),
    body: t('consoleSettings.reservedDeleteBody', { name }),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  try {
    await reservedNamesApi.removeReservedName(name)
    // ZENITH D1:名单全局唯一 → 原位剔除命中名(零整表重取)
    groups.value = groups.value.map(g => ({ ...g, names: g.names.filter(n => n.name !== name) }))
    notifySuccess('common.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}
</script>

<template>
  <!-- MOLYBDENUM_V1 D8:新建组披露区改**官方 `Collapsible`**(旧 ghost 钮 +
       `v-if="addGroupOpen"` 手搓折叠:无 aria-expanded/controls、无 chevron);
       `as-child` ⇒ 卡仍是本件根。 -->
  <Collapsible
    v-model:open="addGroupOpen"
    as-child
  >
    <Card :class="CARD_W.roster">
    <!-- PALLADIUM D5(V80 / V44):同 MailSendersCard —— 卡头动作走官方 `CardAction` 槽,
         旧 `flex flex-row flex-wrap … space-y-0` 形态是 IR-08a 收紧后必红的写法。 -->
    <CardHeader>
      <CardTitle>
        {{ t('consoleSettings.reservedTitle') }}
      </CardTitle>
      <CardAction class="flex items-center gap-2">
        <Button
          size="sm"
          variant="outline"
          :disabled="busy"
          @click="restoreBuiltin"
        >
          <MorphIcon :icon="RotateCcw" reducedMotion="user" data-icon="inline-start" />
          {{ t('aurum.reservedGroup.restore') }}
        </Button>
        <CollapsibleTrigger as-child>
          <Button
            size="sm"
            :aria-label="t('aurum.reservedGroup.addGroup')"
            data-testid="reserved-add-group-toggle"
          >
            <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
            {{ t('aurum.reservedGroup.addGroup') }}
            <!-- DYSPROSIUM_V1 D1(V14):ChevronDown ⇄ ChevronUp 单实例变形,弃 CSS 旋转 -->
            <MorphIcon :icon="addGroupOpen ? ChevronUp : ChevronDown" reducedMotion="user"
              data-icon="inline-end"
            />
          </Button>
        </CollapsibleTrigger>
      </CardAction>
    </CardHeader>
    <CardContent class="flex flex-col gap-4">
      <Skeleton
        v-if="loading"
        class="h-24"
      />
      <template v-else>
        <!-- 新建组表单(MOLYBDENUM_V1 D8:开合归官方 CollapsibleContent) -->
        <CollapsibleContent>
          <form
            novalidate
            class="flex max-w-md items-center gap-2"
            @submit.prevent="createGroup"
          >
          <Input
            v-model="newGroupName"
            :placeholder="t('aurum.reservedGroup.groupNamePlaceholder')"
            class="font-mono"
          />
          <Button
            type="submit"
            size="sm"
            :disabled="busy || !newGroupName.trim()"
          >
            {{ t('common.save') }}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            @click="addGroupOpen = false"
          >
            {{ t('common.cancel') }}
          </Button>
          </form>
        </CollapsibleContent>

        <FieldDescription
          v-if="groups.length === 0"
          class="text-muted-foreground"
        >
          {{ t('consoleSettings.reservedEmpty') }}
        </FieldDescription>

        <!-- 组分区:头(名 + 徽标 + 操作)→ 名片集 → 逐组加名 -->
        <template
          v-for="(g, gi) in groups"
          :key="g.id"
        >
          <Separator v-if="gi > 0" />
          <section class="flex flex-col gap-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <template v-if="renameFor?.id === g.id">
                  <!-- LUMEN D6(业主要求⑤):重命名行 = 定宽输入 + 两枚按钮,
                       旧形态在 375px 下总宽溢出且被 `overflow-x: clip` 静默裁掉
                       (保存/取消「不见了」)。form-row = 窄屏堆叠、≥640px 横排。 -->
                  <div class="form-row">
                    <Input
                      v-model="renameValue"
                      class="h-8 w-full font-mono sm:w-56"
                      @keyup.enter="renameGroup"
                    />
                    <Button
                      size="sm"
                      class="self-end"
                      :disabled="busy || !renameValue.trim()"
                      @click="renameGroup"
                    >
                      {{ t('common.save') }}
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      class="self-end"
                      @click="renameFor = null"
                    >
                      {{ t('common.cancel') }}
                    </Button>
                  </div>
                </template>
                <template v-else>
                  <span class="min-w-0 font-medium break-all">{{ g.name }}</span>
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    :aria-label="t('common.edit')"
                    @click="(() => { renameFor = g; renameValue = g.name })()"
                  >
                    <MorphIcon :icon="Pencil" reducedMotion="user" class="size-3.5" />
                  </Button>
                </template>
              </div>
              <div class="flex items-center gap-1">
                <Button
                  variant="ghost"
                  size="sm"
                  :disabled="busy"
                  @click="seedGroup(g)"
                >
                  <MorphIcon :icon="Sparkles" reducedMotion="user" data-icon="inline-start" />
                  {{ t('aurum.reservedGroup.seed') }}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  :disabled="busy"
                  @click="addNameFor = addNameFor === g.id ? null : g.id"
                >
                  <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
                  {{ t('consoleSettings.reservedAdd') }}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  class="text-destructive"
                  :disabled="busy"
                  @click="deleteGroup(g)"
                >
                  {{ t('common.delete') }}
                </Button>
              </div>
            </div>

            <form
              v-if="addNameFor === g.id"
              novalidate
              class="flex max-w-md items-center gap-2"
              @submit.prevent="addName(g)"
            >
              <Input
                v-model="newNameFor"
                :placeholder="t('consoleSettings.reservedPlaceholder')"
                class="font-mono"
              />
              <Button
                type="submit"
                size="sm"
                :disabled="busy || !newNameFor.trim()"
              >
                {{ t('common.save') }}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="outline"
                @click="addNameFor = null"
              >
                {{ t('common.cancel') }}
              </Button>
            </form>

            <Field>
              <div class="flex flex-wrap gap-1.5">
                <!-- LUMEN D7(要求⑥a):旧形态把浮层挂在「名称 + 删除按钮」的**芯片容器**上
                     ⇒ 轻点删除钮时动作与提示同时发生,且提示锚点不是最小元素。
                     现:浮层只包名称文本(叶子),删除钮为其兄弟(动作优先,不弹提示)。 -->
                <span
                  v-for="n in g.names"
                  :key="n.name"
                  class="bg-muted text-foreground inline-flex cursor-default items-center gap-1 rounded-md px-2 py-1 font-mono text-xs"
                >
                  <AppTooltip
                    :label="n.source === 'builtin' ? t('aurum.reservedGroup.sourceBuiltin') : n.reason"
                  >
                    <span class="min-w-0">{{ n.name }}</span>
                  </AppTooltip>
                  <!-- SPECTRUM D6:裸 button 标签 → Button icon 形态(shadcn 原语) -->
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-xs"
                    class="text-muted-foreground hover:text-destructive"
                    :aria-label="`${t('common.delete')} ${n.name}`"
                    @click="removeName(n.name)"
                  >
                    <MorphIcon :icon="X" reducedMotion="user" class="size-3" />
                  </Button>
                </span>
              </div>
              <!-- URANIUM D10(令⑪):组内空态归官方 Empty 习语 -->
              <Empty
                v-if="g.names.length === 0"
                class="py-2"
              >
                <EmptyHeader>
                  <EmptyTitle class="text-xs">{{ t('aurum.reservedGroup.emptyGroup') }}</EmptyTitle>
                </EmptyHeader>
              </Empty>
            </Field>
          </section>
        </template>
      </template>
      </CardContent>
    </Card>
  </Collapsible>
</template>
