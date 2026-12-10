<script setup lang="ts">
/**
 * 投递记录与死信(TERRA_V1 D3/VM-04)—— 邮件中心的「发信到底出去了没有」面。
 *
 * 出参**零载荷**(投递载荷是含验证码明文的密文,只在 worker 投递腿解密),
 * 验证码永不进本卡。**UNTRISEPTIUM_V1 令⑤改判**:表体列 = 业主点名的四枚
 * —— 收件地址 / 发件地址 / 状态 / 时间(同一指标两行:入队时间 + 送达时间);
 * 收/发件地址是明文运维元数据列(收件人入队时写、发件人投递成功腿回填,
 * 旧行 NULL = 缺值占位);失败因由与尝试次数收进「状态」浮层(排版规范:
 * 筛选左、动作右、分页底)。清理钮只作用超出保留窗的终态行(与小时级维护闸
 * 同一常量,单源在 mail_outbox)。
 */
import { computed, ref, watch } from 'vue'
import { useTimeoutFn } from '@vueuse/core'
import { Eraser, Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { mailApi, type MailOutboxRow } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useConfirm } from '@/composables/useConfirm'
import { t, type MessageKey } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import PagerBar from '@/components/app/PagerBar.vue'
import FilterBar from '@/components/app/FilterBar.vue'
import TruncatedText from '@/components/app/TruncatedText.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { COL } from '@/lib/columns'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import AppTooltip from '@/components/app/AppTooltip.vue'
import StackTable from '@/components/app/StackTable.vue'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import LoadingOverlay from '@/components/app/LoadingOverlay.vue'
import { useUiStore } from '@/stores/ui'

type OutboxFilter = 'all' | MailOutboxRow['status']
const FILTERS: OutboxFilter[] = ['all', 'queued', 'sent', 'dead']

const ui = useUiStore()
const { ask } = useConfirm()
const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })
const filter = ref<OutboxFilter>('all')

const list = useAsyncData(
  signal => mailApi.mailOutbox(filter.value, page.value, pageSize.value, signal),
  { arrayKey: 'outbox' },
)

function reload() {
  void list.run()
}

function onFilter(v: OutboxFilter) {
  filter.value = v
  page.value = 1
  reload()
}

watch(pageSize, () => {
  page.value = 1
  reload()
})

const rows = computed(() => list.data.value?.outbox ?? [])
const total = computed(() => list.data.value?.total ?? 0)
const retainDays = computed(() =>
  Math.round((list.data.value?.retain_secs ?? 7 * 86_400) / 86_400),
)

function statusVariant(s: MailOutboxRow['status']): 'default' | 'secondary' | 'destructive' {
  return s === 'dead' ? 'destructive' : s === 'sent' ? 'secondary' : 'default'
}

const purging = ref(false)
const purgeReset = useTimeoutFn(() => (purging.value = false), 1_200, { immediate: false })

async function purge(): Promise<void> {
  const ok = await ask({
    title: t('mailHub.outboxPurgeTitle'),
    body: t('mailHub.outboxPurgeBody', { days: retainDays.value }),
    confirmText: t('common.confirm'),
  })
  if (!ok) return
  purging.value = true
  purgeReset.start()
  try {
    const purged = await mailApi.purgeMailOutbox()
    notifySuccess('mailHub.outboxPurged', { n: purged })
    reload()
  }
  catch (e) {
    notifyError(e)
  }
}
</script>

<template>
  <Card>
    <!-- UNHEXBIUM W1(令①):筛选左、动作右 —— 旧形态 CardAction 缺 flex 使 gap/右对齐静默失效 -->
    <CardContent class="flex flex-col gap-4 pt-6">
      <FilterBar>
        <!-- V65/HORIZON D6:可选筛选用显式「全部」值,禁 placeholder 充当全选 -->
        <Select
          :model-value="filter"
          @update:model-value="(v) => onFilter(v as OutboxFilter)"
        >
          <SelectTrigger
            class="w-full sm:w-36"
            :aria-label="t('mailHub.outboxStatusFilter')"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem
              v-for="f in FILTERS"
              :key="f"
              :value="f"
            >
              {{ t(`mailHub.outboxFilter.${f}` as MessageKey) }}
            </SelectItem>
          </SelectContent>
        </Select>
        <template #actions>
          <Button
            variant="outline"
            :disabled="purging"
            @click="purge"
          >
            <MorphIcon :icon="Eraser" reducedMotion="user" data-icon="inline-start" />
            {{ t('mailHub.outboxPurge') }}
          </Button>
        </template>
      </FilterBar>
      <div class="relative">
        <div
          v-if="list.phase.value === 'loading'"
          class="flex flex-col gap-2"
        >
          <Skeleton
            v-for="i in 4"
            :key="i"
            class="h-10"
          />
        </div>
        <!-- SPECTRUM D7:错误/空双分 -->
        <Empty
          v-else-if="list.error.value"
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
          v-else-if="rows.length === 0"
          class="py-10"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('mailHub.outboxEmpty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <StackTable
          v-else
          data-list-exempt="metrics-only: delivery ledger rows"
        >
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.text.cls">
                {{ t('mailHub.outboxColumnTo') }}
              </TableHead>
              <TableHead :class="COL.text.cls">
                {{ t('mailHub.outboxColumnFrom') }}
              </TableHead>
              <TableHead :class="COL.badge.cls">
                {{ t('mailHub.outboxColumnStatus') }}
              </TableHead>
              <!-- 令⑤:同一指标两行 = 入队时间 + 送达时间(multi = 卡片档独占整行) -->
              <TableHead :class="COL.datetime.cls" data-col-display="multi">
                {{ t('mailHub.outboxColumnTime') }}
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow
              v-for="r in rows"
              :key="r.id"
            >
              <TableCell :class="COL.text.cls">
                <TruncatedText :text="r.to_addr || EMPTY_VALUE" />
              </TableCell>
              <TableCell :class="COL.text.cls">
                <TruncatedText :text="r.from_addr || EMPTY_VALUE" />
              </TableCell>
              <TableCell :class="COL.badge.cls">
                <!-- 失败因由/尝试次数收进浮层(令⑤:表体只留四枚点名指标);
                     浮层走 AppTooltip 单源(RH-12a:组件域禁第二浮层宿主) -->
                <AppTooltip :label="`#${r.attempts} ${r.last_error || EMPTY_VALUE}`.trim()">
                  <Badge :variant="statusVariant(r.status)">
                    {{ t(`mailHub.outboxStatus.${r.status}` as MessageKey) }}
                  </Badge>
                </AppTooltip>
              </TableCell>
              <TableCell
                :class="COL.datetime.cls"
                class="text-muted-foreground"
              >
                <div class="tabular-nums">
                  {{ t('mailHub.outboxColumnCreated') }}: {{ formatDateTime(r.created_at) }}
                </div>
                <div class="tabular-nums">
                  {{ t('mailHub.outboxColumnSent') }}: {{ formatDateTime(r.sent_at) }}
                </div>
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <LoadingOverlay :active="list.loadedOnce.value && list.loading.value" />
      </div>
      <!-- WO-131 批3 C2(令⑥):空态/错误态/骨架态不渲染分页器(总数 > 0 才挂载) -->
      <PagerBar
        v-if="total > 0"
        v-model:page="page"
        v-model:page-size="pageSize"
        :total="total"
        @update:page="reload"
        
      />
    </CardContent>
  </Card>
</template>
