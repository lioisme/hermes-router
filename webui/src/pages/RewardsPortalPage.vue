<script setup lang="ts">
/**
 * 奖励中心门户页(WO-162 建域;WO-165 原子条件 + 投放)。
 *
 * 任务卡 = 原子条件事实 + 进度;投放卡 = 门槛事实 + 直接领取;
 * 额度卡 = 列表 + 详情。零轮询;领取成功后按需重取。
 */
import { CheckCircle2, Gift, Inbox, KeyRound, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, reactive, ref, watch } from 'vue'
import {
  rewardsApi,
  type QuotaCardDto,
  type RewardCardDetailDto,
  type RewardDropDto,
  type RewardFailedGateDto,
  type RewardGateProgressDto,
  type RewardTaskDto,
} from '@/api'
import { t, type MessageKey } from '@/locales'
import { useAsyncData } from '@/composables/useAsyncData'
import { formatNumber, formatUsd } from '@/lib/money'
import { formatDateTime, EMPTY_VALUE } from '@/lib/format'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { rewardErrorDetail, rewardFailedGates } from '@/lib/domain/marketing'
import { notifyFromApiError, notifySuccess } from '@/lib/notify'
import { oauthApi } from '@/oauth/api'
import { useUiStore } from '@/stores/ui'
import {
  CardSkeleton,
  KvRow,
  LoadingOverlay,
  RewardDropCard,
  RewardGatesDialog,
  PageHeader,
  PagerBar,
  QuotaCardsTable,
  StatCards,
  StackTable,
  TablePanelSkeleton,
} from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Progress } from '@/components/ui/progress'
import { Skeleton } from '@/components/ui/skeleton'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { COL } from '@/lib/columns'

const ui = useUiStore()

const tasksHandle = useAsyncData(signal => rewardsApi.tasks(signal))
const tasks = computed(() => tasksHandle.data.value ?? [])

const dropsHandle = useAsyncData(signal => rewardsApi.drops(signal))
const drops = computed(() => dropsHandle.data.value ?? [])

const cardPage = ref(1)
const cardPageSize = computed({
  get: () => ui.listPageSize,
  set: (v: number) => { ui.listPageSize = v; cardPage.value = 1; void cardsHandle.run() },
})
const cardsHandle = useAsyncData(
  signal => rewardsApi.cards(cardPage.value, cardPageSize.value, signal),
  { arrayKey: 'data', queryKey: ['rewards', 'cards', cardPage.value, cardPageSize.value] },
)
const cards = computed(() => cardsHandle.data.value?.data ?? [])
const cardsTotal = computed(() => cardsHandle.data.value?.total ?? 0)

const stats = computed(() => {
  const active = cards.value.filter(c => c.status === 'active')
  const remaining = active.reduce((n, c) => n + c.tokens_remaining, 0)
  const claimable = tasks.value.filter(x => x.claimable).length + drops.value.filter(x => x.claimable).length
  const claimed = tasks.value.filter(x => x.claimed).length + drops.value.filter(x => x.claimed).length
  return [
    { label: t('rewards.stats.cards'), value: String(active.length) },
    { label: t('rewards.stats.remaining'), value: formatNumber(remaining) },
    { label: t('rewards.stats.claimable'), value: String(claimable) },
    { label: t('rewards.stats.claimed'), value: String(claimed) },
  ]
})

const claiming = ref<number | null>(null)
const claimingDrop = ref<number | null>(null)
/** 全局领取单飞:任一任务/投放领取中,其余领取入口一律禁用。 */
const claimBusy = computed(() => claiming.value !== null || claimingDrop.value !== null)
const dropState = reactive<Record<number, 'idle' | 'opening' | 'revealed'>>({})
const dropAwarded = reactive<Record<number, number>>({})
// 业主令①:服务端重取后若该投放已恢复可领(跨业务日/每日多份),揭示面必须
// 复位,否则「已领取」会压住新一日的可领态。
watch(drops, (rows) => {
  for (const d of rows) {
    if (d.claimable && !d.claimed && dropState[d.id] === 'revealed') dropState[d.id] = 'idle'
  }
})
const reauthBusy = ref(false)

/** 绑定令牌失效/不可解时：直接重新走 GitHub 登录，而不是展示令牌或报错。 */
async function reauthGithub() {
  if (reauthBusy.value) return
  reauthBusy.value = true
  try {
    const res = await oauthApi.start('github')
    if (res.authorize_url) window.location.href = res.authorize_url
  }
  catch (e) {
    notifyFromApiError(e)
  }
  finally {
    reauthBusy.value = false
  }
}

/** 门槛详情对话框:任务/投放卡只留入口,条目不再铺在视图里。 */
const gatesOpen = ref(false)
const gatesTitle = ref('')
const gatesConditions = ref<RewardGateProgressDto[]>([])

function openGates(title: string, gates: RewardGateProgressDto[]) {
  gatesTitle.value = title
  gatesConditions.value = gates
  gatesOpen.value = true
}

/** 领取失败的具体原因(422 `failed_gates` / 后端 message),不再只弹通用文案。 */
const claimFailure = ref<{ message: string, gates: RewardFailedGateDto[] } | null>(null)

function reportClaimFailure(e: unknown) {
  notifyFromApiError(e)
  const gates = rewardFailedGates(e)
  const detail = rewardErrorDetail(e)
  if (gates.length || detail?.message) {
    claimFailure.value = { message: detail?.message ?? '', gates }
  }
}

function taskTitle(task: RewardTaskDto): string {
  return task.title || task.code
}

function needsBindingToken(task: RewardTaskDto): boolean {
  return task.gates.some(c => c.action === 'binding_token')
}

function progressPct(task: RewardTaskDto): number {
  const target = task.progress.target ?? 0
  if (target <= 0) return 0
  return Math.min(100, Math.round((task.progress.current / target) * 100))
}

async function claim(task: RewardTaskDto) {
  if (claimBusy.value) return
  claiming.value = task.id
  try {
    const out = await rewardsApi.claim(task.id)
    notifySuccess('rewards.claimSuccess', { cards: String(out.cards.length) })
    await Promise.all([tasksHandle.run(), cardsHandle.run()])
  } catch (e) {
    reportClaimFailure(e)
  } finally {
    claiming.value = null
  }
}

async function claimDrop(drop: RewardDropDto) {
  if (claimBusy.value) return
  claimingDrop.value = drop.id
  dropState[drop.id] = 'opening'
  try {
    const out = await rewardsApi.claimDrop(drop.id)
    dropAwarded[drop.id] = out.cards.reduce((sum, c) => sum + c.tokens_total, 0)
    dropState[drop.id] = 'revealed'
    notifySuccess('rewards.drops.claimSuccess', { cards: String(out.cards.length) })
    // 已领取态保持揭示面(不再 900ms 翻回);刷新只更新库存/可领性。
    void Promise.all([dropsHandle.run(), cardsHandle.run()])
  } catch (e) {
    dropState[drop.id] = 'idle'
    reportClaimFailure(e)
  } finally {
    claimingDrop.value = null
  }
}

const detailOpen = ref(false)
const detail = ref<RewardCardDetailDto | null>(null)
const detailBusy = ref(false)

/** 状态词表(静态映射:动态键禁裸拼) */
const STATUS_KEY: Record<QuotaCardDto['status'], MessageKey> = {
  active: 'rewards.status.active',
  exhausted: 'rewards.status.exhausted',
  expired: 'rewards.status.expired',
  revoked: 'rewards.status.revoked',
}

async function openCard(card: QuotaCardDto) {
  detailBusy.value = true
  detailOpen.value = true
  detail.value = null
  try {
    detail.value = await rewardsApi.card(card.id)
  } catch (e) {
    notifyFromApiError(e)
    detailOpen.value = false
  } finally {
    detailBusy.value = false
  }
}

const usageRows = computed(() => detail.value?.usage ?? [])
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('rewards.title')"
      :subtitle="t('rewards.subtitle')"
    />

    <StatCards
      :items="stats"
      :loading="tasksHandle.phase.value === 'loading' || dropsHandle.phase.value === 'loading'"
      :skeleton-count="stats.length || 4"
    />

    <Card>
      <CardHeader>
        <CardTitle>{{ t('rewards.tasksTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <div class="relative">
          <div
            v-if="tasksHandle.phase.value === 'loading'"
            class="grid gap-4 @min-stack/main:grid-cols-2 @5xl/main:grid-cols-3"
          >
            <CardSkeleton v-for="i in 6" :key="i" :rows="3" />
          </div>
          <Empty v-else-if="tasksHandle.error.value" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty v-else-if="tasks.length === 0" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="Inbox" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('rewards.tasksEmpty') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <div v-else class="grid gap-4 @min-stack/main:grid-cols-2 @5xl/main:grid-cols-3">
            <Card v-for="task in tasks" :key="task.id" class="@container/card">
              <CardHeader>
                <CardTitle class="leading-snug">{{ taskTitle(task) }}</CardTitle>
                <CardAction>
                  <Badge v-if="task.claimed" variant="secondary">
                    <MorphIcon :icon="CheckCircle2" reducedMotion="user" data-icon="inline-start" />
                    {{ t('rewards.claimed') }}
                  </Badge>
                  <Badge v-else-if="task.claimable" variant="default">
                    {{ t('rewards.claimable') }}
                  </Badge>
                </CardAction>
              </CardHeader>
              <CardContent class="flex flex-col gap-3">
                <div class="flex flex-col gap-1">
                  <KvRow :label="t('rewards.progressLabel')">
                    <span class="tabular-nums">
                      {{ formatNumber(task.progress.current) }} / {{ formatNumber(task.progress.target ?? 0) }}
                    </span>
                  </KvRow>
                  <Progress :model-value="progressPct(task)" class="h-1.5" />
                </div>
                <div v-if="task.daily_limit" class="text-xs text-muted-foreground tabular-nums">
                  {{ t('rewards.dailyProgress', { used: String(task.claimed_today), limit: String(task.daily_limit) }) }}
                </div>
                <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                  <MorphIcon :icon="Gift" reducedMotion="user" data-icon="inline-start" />
                  <template v-for="item in task.rewards" :key="item.id">
                    <Badge variant="outline">
                      {{ item.title || t('marketing.unnamedReward') }}
                    </Badge>
                    <Badge variant="outline">{{ t('rewards.rewardQuota', { tokens: formatNumber(item.tokens) }) }}</Badge>
                    <Badge variant="outline">
                      {{ item.valid_days > 0 ? t('rewards.rewardDays', { days: String(item.valid_days) }) : t('rewards.rewardNoExpiry') }}
                    </Badge>
                    <Badge v-if="item.stock_remaining !== null" variant="outline">
                      {{ t('rewards.stockRemaining', { n: String(item.stock_remaining) }) }}
                    </Badge>
                  </template>
                </div>
                <div class="flex items-center justify-end gap-2">
                  <Button
                    v-if="task.gates.length"
                    variant="ghost"
                    size="sm"
                    data-testid="reward-task-gates"
                    @click="openGates(taskTitle(task), task.gates)"
                  >
                    {{ t('rewards.viewGates', { n: String(task.gates.length) }) }}
                  </Button>
                  <span
                    v-if="task.verification_required && !task.claimed"
                    class="text-xs text-muted-foreground"
                  >
                    {{ t('rewards.verifyOnClaim') }}
                  </span>
                  <Button
                    v-if="needsBindingToken(task) && !task.claimed"
                    variant="ghost"
                    size="sm"
                    :disabled="reauthBusy"
                    @click="reauthGithub"
                  >
                    <MorphIcon :icon="KeyRound" reducedMotion="user" data-icon="inline-start" />
                    {{ t('rewards.reauthGithub') }}
                  </Button>
                  <Button
                    :disabled="task.claimed || !task.claimable || claimBusy"
                    size="sm"
                    @click="claim(task)"
                  >
                    {{ task.claimed ? t('rewards.claimed') : t('rewards.claim') }}
                  </Button>
                </div>
              </CardContent>
            </Card>
          </div>
          <LoadingOverlay :active="tasksHandle.loadedOnce.value && tasksHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <Card>
      <CardHeader>
        <CardTitle>{{ t('rewards.drops.title') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <div
          v-if="dropsHandle.phase.value === 'loading'"
          class="grid gap-4 @min-stack/main:grid-cols-2 @5xl/main:grid-cols-3"
        >
          <CardSkeleton v-for="i in 3" :key="i" :rows="3" />
        </div>
        <Empty v-else-if="drops.length === 0" class="py-10">
          <EmptyHeader>
            <EmptyMedia variant="icon"><MorphIcon :icon="Gift" reducedMotion="user" /></EmptyMedia>
            <EmptyTitle>{{ t('rewards.drops.empty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <div v-else class="grid gap-4 @min-stack/main:grid-cols-2 @5xl/main:grid-cols-3">
          <RewardDropCard
            v-for="drop in drops"
            :key="drop.id"
            :drop="drop"
            :state="dropState[drop.id] ?? 'idle'"
            :awarded="dropAwarded[drop.id] ?? 0"
            :disabled="claimBusy"
            @claim="claimDrop(drop)"
            @view-gates="openGates(drop.title || drop.code, drop.gates)"
            @reauth="reauthGithub"
          />
        </div>
        <LoadingOverlay :active="dropsHandle.loadedOnce.value && dropsHandle.loading.value" />
      </CardContent>
    </Card>

    <Card>
      <CardHeader>
        <CardTitle>{{ t('rewards.cards.title') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <div class="relative">
          <TablePanelSkeleton
            v-if="cardsHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="cardPageSize"
            row-height="two-line"
            :toolbar="false"
          />
          <Empty v-else-if="cardsHandle.error.value" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty v-else-if="cards.length === 0" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="Gift" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('rewards.cards.empty') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <template v-else>
            <QuotaCardsTable :rows="cards" @select="openCard" />
            <PagerBar
              class="mt-4"
              :page="cardPage"
              :page-size="cardPageSize"
              :total="cardsTotal"
              @update:page="(p: number) => { cardPage = p; void cardsHandle.run() }"
              @update:page-size="(s: number) => { cardPageSize = s }"
            />
          </template>
          <LoadingOverlay :active="cardsHandle.loadedOnce.value && cardsHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <Dialog v-model:open="detailOpen">
      <DialogContent :class="DIALOG_WIDTH['3xl']">
        <DialogHeader>
          <DialogTitle>{{ t('rewards.detail.title') }}</DialogTitle>
        </DialogHeader>
        <div v-if="detailBusy || !detail" class="flex flex-col gap-2">
          <Skeleton v-for="i in 5" :key="i" class="h-8" />
        </div>
        <div v-else class="flex flex-col gap-4">
          <div class="flex flex-col gap-2">
            <KvRow :label="t('rewards.detail.card')">{{ detail.card.title || EMPTY_VALUE }}</KvRow>
            <KvRow :label="t('rewards.detail.models')">{{ detail.card.models.map(m => m.name).join(', ') || EMPTY_VALUE }}</KvRow>
            <KvRow :label="t('rewards.detail.usage')">
              {{ formatNumber(detail.card.tokens_used) }} / {{ formatNumber(detail.card.tokens_total) }}
            </KvRow>
            <KvRow :label="t('rewards.cards.colExpiry')">
              {{ detail.card.expires_at ? formatDateTime(detail.card.expires_at) : t('rewards.cards.noExpiry') }}
            </KvRow>
            <KvRow :label="t('rewards.cards.colStatus')">
              <Badge variant="secondary">{{ t(STATUS_KEY[detail.card.status]) }}</Badge>
            </KvRow>
          </div>
          <div class="flex flex-col gap-2">
            <div class="text-sm font-medium">{{ t('rewards.detail.recentUsage') }}</div>
            <Empty v-if="usageRows.length === 0" class="py-6">
              <EmptyHeader><EmptyTitle>{{ t('rewards.detail.noUsage') }}</EmptyTitle></EmptyHeader>
            </Empty>
            <StackTable v-else :caption="t('rewards.detail.recentUsage')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.text.cls" data-col-display="identity">{{ t('rewards.detail.request') }}</TableHead>
                  <TableHead :class="COL.num.cls">{{ t('rewards.detail.tokens') }}</TableHead>
                  <TableHead :class="COL.num.cls">{{ t('rewards.detail.covered') }}</TableHead>
                  <TableHead :class="COL.datetime.cls">{{ t('rewards.detail.at') }}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow v-for="u in usageRows" :key="u.request_id">
                  <TableCell :class="COL.text.cls"><span class="font-mono text-xs">{{ u.request_id }}</span></TableCell>
                  <TableCell :class="COL.num.cls">{{ formatNumber(u.tokens) }}</TableCell>
                  <TableCell :class="COL.num.cls">{{ formatUsd(u.covered_micros / 1_000_000) }}</TableCell>
                  <TableCell :class="COL.datetime.cls">{{ formatDateTime(u.created_at) }}</TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
          </div>
        </div>
      </DialogContent>
    </Dialog>

    <RewardGatesDialog
      v-model:open="gatesOpen"
      :title="gatesTitle"
      :gates="gatesConditions"
    />

    <Dialog
      :open="!!claimFailure"
      @update:open="(open: boolean) => { if (!open) claimFailure = null }"
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{{ t('rewards.claimFailed') }}</DialogTitle>
        </DialogHeader>
        <div v-if="claimFailure" class="flex flex-col gap-3 text-sm">
          <p v-if="claimFailure.message" class="text-muted-foreground">{{ claimFailure.message }}</p>
          <div v-if="claimFailure.gates.length" class="flex flex-col gap-2">
            <div class="font-medium">{{ t('rewards.unmetGates') }}</div>
            <ul class="flex flex-col gap-2">
              <li
                v-for="gate in claimFailure.gates"
                :key="gate.id"
                class="flex flex-col gap-0.5 rounded-md border px-3 py-2"
              >
                <span class="font-medium">{{ gate.title || gate.code }}</span>
                <span v-if="gate.description" class="text-xs text-muted-foreground">{{ gate.description }}</span>
                <span class="text-xs text-muted-foreground tabular-nums">
                  {{ gate.progress.known ? `${gate.progress.current}/${gate.progress.target ?? 0}` : t('rewards.progressUnknown') }}
                </span>
              </li>
            </ul>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  </div>
</template>
