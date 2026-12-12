<script setup lang="ts">
/**
 * 错误契约登记簿卡(HYDRARGYUM_V1 D6 / 第七十次业主令③ / 审计 V-009/V-010/V-015)。
 *
 * 令③「模型请求返回的所有错误类型和信息必须是管理员在前端界面可以管理的」的兑现面:
 * 码字典(状态 / 允许责任域集合 / 文案模板 / 上游透传位 / 保护性拒绝)全量可见可改,
 * 写后热重建 ⇒ **不发版即生效**。
 *
 * 数据面 = `GET/PUT /admin/error-registry`(E245/E246);主责域闭集随出参下发
 * (`sources`),前端零第二份名单。
 *
 * 边界:本卡**不改判归域** —— 主责域的唯一事实源是 `GatewayError::error_source()`;
 * 这里配的是「该码**允许**出现在哪些域」,越界组合由运行期计数
 * (`hermes_router_error_registry_source_violations_total`)报出。
 */
import { computed, onMounted, ref } from 'vue'
import { Search } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { CARD_W } from '@/lib/cards'
import { EMPTY_VALUE } from '@/lib/format'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { notifyError, notifySuccess } from '@/lib/notify'
import { routingApi } from '@/api'
import type { ErrorRegistryRow } from '@/api'
import { t } from '@/locales'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Switch } from '@/components/ui/switch'
import { Textarea } from '@/components/ui/textarea'
import { FilterBar, SearchInput, StackTable, TablePanelSkeleton } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { COL } from '@/lib/columns'
import { LoadingOverlay } from '@/lib/components'
import { Field, FieldLabel } from '@/components/ui/field'

/** 列表一次最多渲染的码数(全量 200+ 行;搜索框收窄,避免长表拖慢首帧)。 */
const PAGE = 40

const rows = ref<ErrorRegistryRow[]>([])
const sources = ref<string[]>([])
// WO-166 令④:首帧即骨架(禁 loading=false 首帧走空/错态)
const loading = ref(true)
const loadedOnce = ref(false)
const query = ref('')
const limit = ref(PAGE)

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase()
  const all = rows.value.filter(
    r => q === '' || r.code.toLowerCase().includes(q) || (r.message_template ?? '').toLowerCase().includes(q),
  )
  return all.slice(0, limit.value)
})
const totalFiltered = computed(() =>
  rows.value.filter(r => {
    const q = query.value.trim().toLowerCase()
    return q === '' || r.code.toLowerCase().includes(q) || (r.message_template ?? '').toLowerCase().includes(q)
  }).length,
)

async function load(): Promise<void> {
  loading.value = true
  try {
    const res = await routingApi.errorRegistry()
    rows.value = res.items
    sources.value = res.sources
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
    loadedOnce.value = true
  }
}

// ─── 编辑态 ───────────────────────────────────────────────────────────────
const editing = ref<ErrorRegistryRow | null>(null)
const draftTemplate = ref('')
const draftSources = ref<string[]>([])
const draftActive = ref(true)
const saving = ref(false)

function openEdit(r: ErrorRegistryRow): void {
  editing.value = r
  draftTemplate.value = r.message_template ?? ''
  draftSources.value = r.allowed_sources.split(',').map(s => s.trim()).filter(Boolean)
  draftActive.value = r.is_active === 1
}

function toggleSource(s: string): void {
  draftSources.value = draftSources.value.includes(s)
    ? draftSources.value.filter(x => x !== s)
    : [...draftSources.value, s]
}

async function save(): Promise<void> {
  const row = editing.value
  if (!row || saving.value) return
  if (draftSources.value.length === 0) {
    notifyError('routing.errorRegistrySourcesEmpty')
    return
  }
  saving.value = true
  try {
    await routingApi.updateErrorRegistry(row.code, {
      message_template: draftTemplate.value,
      allowed_sources: draftSources.value,
      is_active: draftActive.value,
    })
    notifySuccess('routing.errorRegistrySaved')
    editing.value = null
    await load()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}

/** 状态列文案:`NULL` = 动态(随上游应答);`alts` 非空 = 同码多状态(V-010 同族)。 */
function statusText(r: ErrorRegistryRow): string {
  if (r.http_status === null) return t('routing.errorRegistryStatusDynamic')
  return r.http_status_alts ? `${r.http_status} / ${r.http_status_alts}` : String(r.http_status)
}

onMounted(load)
</script>

<template>
  <Card :class="CARD_W.roster">
    <CardHeader>
      <CardTitle>{{ t('routing.errorRegistryTitle') }}</CardTitle>
    </CardHeader>
    <CardContent class="relative flex flex-col gap-3">
      <TablePanelSkeleton
        v-if="!loadedOnce && loading"
        bare
        :gap="3"
        :toolbar="true"
        :pager="false"
      />

      <template v-else>
        <FilterBar>
          <SearchInput
            v-model="query"
            :placeholder="t('routing.errorRegistrySearch')"
            testid="error-registry-search"
          />
          <span class="text-xs text-muted-foreground">
            {{ t('routing.errorRegistryCount', { shown: filtered.length, total: totalFiltered }) }}
          </span>
        </FilterBar>

        <Empty v-if="filtered.length === 0">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Search" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('routing.errorRegistryEmpty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>

        <StackTable v-else :caption="t('routing.errorRegistryTitle')">
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.text.cls" data-col-display="identity">{{ t('routing.errorRegistryColCode') }}</TableHead>
              <TableHead :class="COL.num.cls">{{ t('routing.errorRegistryColStatus') }}</TableHead>
              <TableHead :class="COL.text.cls" data-col-priority="secondary">{{ t('routing.errorRegistryColSources') }}</TableHead>
              <TableHead :class="COL.badge.cls" data-col-priority="secondary">{{ t('routing.errorRegistryColProtection') }}</TableHead>
              <TableHead :class="COL.num.cls">{{ t('routing.errorRegistryColSites') }}</TableHead>
              <TableHead :class="COL.action.cls">{{ t('routing.colAction') }}</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow
              v-for="r in filtered"
              :key="r.code"
              :data-testid="`error-registry-row-${r.code}`"
            >
              <TableCell :class="COL.text.cls">
                <TruncatedText class="font-mono text-xs" :text="r.code" />
              </TableCell>
              <TableCell :class="COL.num.cls">
                <span class="tabular-nums">{{ statusText(r) }}</span>
              </TableCell>
              <TableCell :class="COL.text.cls">
                <TruncatedText class="font-mono text-xs" :text="r.allowed_sources" />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <Badge v-if="r.is_protection === 1" variant="outline">
                  {{ t('routing.errorRegistryProtection') }}
                </Badge>
                <span v-else>{{ EMPTY_VALUE }}</span>
              </TableCell>
              <TableCell :class="COL.num.cls">
                <span class="tabular-nums">{{ r.sites }}</span>
              </TableCell>
              <TableCell :class="COL.action.cls">
                <div class="flex justify-end">
                  <!-- WO-118 令②(业主改判):行内动作钮恢复文本风格 -->
                  <Button
                    variant="ghost"
                    size="sm"
                    :data-testid="`error-registry-edit-${r.code}`"
                    @click="openEdit(r)"
                  >
                    {{ t('common.edit') }}
                  </Button>
                </div>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <Button
          v-if="totalFiltered > filtered.length"
          variant="outline"
          size="sm"
          class="self-start"
          @click="limit += PAGE"
        >
          {{ t('routing.errorRegistryMore') }}
        </Button>
      </template>

      <Dialog :open="editing !== null" @update:open="(v: boolean) => { if (!v) editing = null }">
        <DialogContent :class="DIALOG_WIDTH.lg">
          <DialogHeader>
            <DialogTitle>{{ t('routing.errorRegistryEditTitle', { code: editing?.code ?? '' }) }}</DialogTitle>
          </DialogHeader>
          <div class="flex flex-col gap-4">
            <Field>
              <FieldLabel for="error-registry-template">
                {{ t('routing.errorRegistryTemplate') }}
              </FieldLabel>
              <Textarea
                id="error-registry-template"
                v-model="draftTemplate"
                data-testid="error-registry-template"
                :placeholder="t('routing.errorRegistryTemplatePlaceholder')"
              />
            </Field>
            <Field>
              <FieldLabel for="error-registry-sources">{{ t('routing.errorRegistrySources') }}</FieldLabel>
              <div id="error-registry-sources" class="flex flex-wrap gap-2" data-testid="error-registry-sources">
                <Button
                  v-for="s in sources"
                  :key="s"
                  type="button"
                  size="sm"
                  :variant="draftSources.includes(s) ? 'default' : 'outline'"
                  @click="toggleSource(s)"
                >
                  {{ s }}
                </Button>
              </div>
            </Field>
            <Field orientation="horizontal">
              <FieldLabel for="error-registry-active">
                {{ t('routing.colActive') }}
              </FieldLabel>
              <Switch
                id="error-registry-active"
                :model-value="draftActive"
                @update:model-value="(v) => (draftActive = v === true)"
              />
            </Field>
          </div>
          <DialogFooter>
            <Button variant="outline" @click="editing = null">
              {{ t('common.cancel') }}
            </Button>
            <Button :disabled="saving" @click="save">
              {{ t('common.save') }}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <LoadingOverlay :active="loadedOnce && loading" />
    </CardContent>
  </Card>
</template>
