<script setup lang="ts">
/**
 * Activity center: claim activities, redeem gift codes, review claims and
 * quota cards. No polling; claims re-fetch on demand.
 */
import { Gift, Inbox, KeyRound, Ticket, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, reactive, ref, watch } from 'vue'
import {
  rewardsApi,
  type QuotaCardDto,
  type RewardActivityDto,
  type RewardCardDetailDto,
  type RewardCodeRedeemResultDto,
  type RewardConditionDto,
  type RewardFailedTaskDto,
  type RewardIssueDto,
} from '@/api'
import { t, type MessageKey } from '@/locales'
import { usePublicConfigStore } from '@/stores/public-config'
import { useAsyncData } from '@/composables/useAsyncData'
import { formatNumber, formatUsd } from '@/lib/money'
import { formatDateTime, EMPTY_VALUE } from '@/lib/format'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { rewardErrorDetail, rewardFailedTasks } from '@/lib/domain/marketing'
import { notifyFromApiError, notifySuccess } from '@/lib/notify'
import { oauthApi } from '@/oauth/api'
import { useUiStore } from '@/stores/ui'
import {
  ActivityCard,
  QrCode,
  CardSkeleton,
  KvRow,
  LoadingOverlay,
  PageHeader,
  PagerBar,
  QuotaCardsTable,
  ActivityTasksDialog,
  StackTable,
  StatCards,
  TablePanelSkeleton,
} from '@/lib/components'
import { Badge } from '@/components/ui/badge'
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
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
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
const config = usePublicConfigStore()

const activitiesHandle = useAsyncData(signal => rewardsApi.activities(signal))
const activities = computed(() => activitiesHandle.data.value ?? [])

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

const issuePage = ref(1)
const issuesHandle = useAsyncData(
  signal => rewardsApi.issues(issuePage.value, ui.listPageSize, signal),
  { arrayKey: 'data', queryKey: ['rewards', 'issues', issuePage.value, ui.listPageSize] },
)
const issues = computed(() => issuesHandle.data.value?.data ?? [])
const issuesTotal = computed(() => issuesHandle.data.value?.total ?? 0)

const stats = computed(() => {
  const active = cards.value.filter(c => c.status === 'active')
  const remaining = active.reduce((n, c) => n + c.tokens_remaining, 0)
  const claimable = activities.value.filter(a => a.claimable).length
  const claimed = activities.value.filter(a => a.claimed).length
  return [
    { label: t('rewards.stats.cards'), value: String(active.length) },
    { label: t('rewards.stats.remaining'), value: formatNumber(remaining) },
    { label: t('rewards.stats.claimable'), value: String(claimable) },
    { label: t('rewards.stats.claimed'), value: String(claimed) },
  ]
})

const claiming = ref<number | null>(null)
const claimStates = reactive<Record<number, 'idle' | 'opening' | 'revealed'>>({})
const awarded = reactive<Record<number, number>>({})
const claimBusy = computed(() => claiming.value !== null)

// Clear the reveal face once the server says the activity is claimable again.
watch(activities, (rows) => {
  for (const a of rows) {
    if (a.claimable && !a.claimed && claimStates[a.id] === 'revealed') claimStates[a.id] = 'idle'
  }
})

const reauthBusy = ref(false)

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

const tasksOpen = ref(false)
const tasksTitle = ref('')
const tasksConditions = ref<RewardConditionDto[]>([])

function openTasks(title: string, tasks: RewardConditionDto[]) {
  tasksTitle.value = title
  tasksConditions.value = tasks
  tasksOpen.value = true
}

const claimFailure = ref<{ message: string, tasks: RewardFailedTaskDto[] } | null>(null)

function reportClaimFailure(e: unknown) {
  notifyFromApiError(e)
  const failed = rewardFailedTasks(e)
  const detail = rewardErrorDetail(e)
  if (failed.length || detail?.message) {
    claimFailure.value = { message: detail?.message ?? '', tasks: failed }
  }
}

function needsBindingToken(activity: RewardActivityDto): boolean {
  return activity.tasks.some(x => x.action === 'binding_token')
}

function progressPct(activity: RewardActivityDto): number {
  const target = activity.progress.target ?? 0
  if (target <= 0) return 0
  return Math.min(100, Math.round((activity.progress.current / target) * 100))
}

async function claim(activity: RewardActivityDto) {
  if (claimBusy.value) return
  claiming.value = activity.id
  claimStates[activity.id] = 'opening'
  try {
    const out = await rewardsApi.claimActivity(activity.id)
    awarded[activity.id] = out.gift.kind === 'balance'
      ? (out.balance_micros ?? 0)
      : (out.cards[0]?.tokens_total ?? out.gift.tokens ?? 0)
    claimStates[activity.id] = 'revealed'
    notifySuccess('rewards.claimSuccess')
    void Promise.all([activitiesHandle.run(), cardsHandle.run(), issuesHandle.run()])
  } catch (e) {
    claimStates[activity.id] = 'idle'
    reportClaimFailure(e)
  } finally {
    claiming.value = null
  }
}

// ─── Gift-code redemption ───────────────────────────────────────────────────
const redeemCode = ref('')
const redeemBusy = ref(false)
const redeemResult = ref<RewardCodeRedeemResultDto | null>(null)

async function submitRedeem() {
  const code = redeemCode.value.trim()
  if (!code || redeemBusy.value) return
  redeemBusy.value = true
  try {
    const out = await rewardsApi.redeemCode(code)
    redeemResult.value = out
    notifySuccess('rewards.redeemSuccess', { title: out.gift.title || out.gift.code })
    redeemCode.value = ''
    await Promise.all([cardsHandle.run(), issuesHandle.run()])
  } catch (e) {
    notifyFromApiError(e)
  } finally {
    redeemBusy.value = false
  }
}

function redeemedValue(): string {
  const gift = redeemResult.value?.gift
  if (!gift) return ''
  if (gift.kind === 'balance') return formatUsd((redeemResult.value?.balance_micros ?? 0) / 1_000_000)
  return `${formatNumber(redeemResult.value?.cards[0]?.tokens_total ?? gift.tokens ?? 0)} Token`
}

// ─── Quota card detail ──────────────────────────────────────────────────────
const detailOpen = ref(false)
const detail = ref<RewardCardDetailDto | null>(null)
const detailBusy = ref(false)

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

const ISSUE_STATUS_KEY: Record<string, MessageKey> = {
  pending: 'rewards.issueStatus.pending',
  issued: 'rewards.issueStatus.issued',
  failed: 'rewards.issueStatus.failed',
}

function issueStatusText(row: RewardIssueDto): string {
  const key = ISSUE_STATUS_KEY[row.status]
  return key ? t(key) : row.status
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('rewards.title')" :subtitle="t('rewards.subtitle')" />

    <StatCards
      :items="stats"
      :loading="activitiesHandle.phase.value === 'loading' || cardsHandle.phase.value === 'loading'"
      :skeleton-count="stats.length || 4"
    />

    <Card>
      <CardHeader>
        <CardTitle>{{ t('rewards.activitiesTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <div class="relative">
          <div
            v-if="activitiesHandle.phase.value === 'loading'"
            class="grid gap-4 @min-stack/main:grid-cols-2 @5xl/main:grid-cols-3"
          >
            <CardSkeleton v-for="i in 6" :key="i" :rows="3" />
          </div>
          <Empty v-else-if="activitiesHandle.error.value" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty v-else-if="activities.length === 0" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="Inbox" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('rewards.activitiesEmpty') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <div v-else class="grid gap-4 @min-stack/main:grid-cols-2 @5xl/main:grid-cols-3">
            <div v-for="activity in activities" :key="activity.id" class="flex flex-col gap-2">
              <ActivityCard
                :activity="activity"
                :state="claimStates[activity.id] ?? 'idle'"
                :awarded="awarded[activity.id] ?? 0"
                :disabled="claimBusy"
                @claim="claim(activity)"
                @view-tasks="openTasks(activity.title || activity.code, activity.tasks)"
                @reauth="reauthGithub"
              />
              <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <Badge v-if="activity.popup" variant="secondary">{{ t('rewards.popupBadge') }}</Badge>
                <span class="tabular-nums">{{ formatNumber(activity.progress.current) }} / {{ formatNumber(activity.progress.target ?? 0) }}</span>
                <span v-if="activity.daily_limit" class="tabular-nums">
                  {{ t('rewards.dailyProgress', { used: String(activity.claimed_today), limit: String(activity.daily_limit) }) }}
                </span>
                <span v-if="activity.verification_required && !activity.claimed">{{ t('rewards.verifyOnClaim') }}</span>
              </div>
              <Progress :model-value="progressPct(activity)" class="h-1.5" />
              <div class="flex items-center justify-end gap-2">
                <span v-if="needsBindingToken(activity) && !activity.claimed" class="text-xs text-muted-foreground">
                  {{ t('rewards.bindingTokenHint') }}
                </span>
                <Button
                  v-if="needsBindingToken(activity) && !activity.claimed"
                  variant="ghost"
                  size="sm"
                  :disabled="reauthBusy"
                  @click="reauthGithub"
                >
                  <MorphIcon :icon="KeyRound" reducedMotion="user" data-icon="inline-start" />
                  {{ t('rewards.reauthGithub') }}
                </Button>
                <Button
                  :disabled="activity.claimed || !activity.claimable || claimBusy"
                  size="sm"
                  @click="claim(activity)"
                >
                  {{ activity.claimed ? t('rewards.claimed') : t('rewards.claim') }}
                </Button>
              </div>
            </div>
          </div>
          <LoadingOverlay :active="activitiesHandle.loadedOnce.value && activitiesHandle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <Card>
      <CardHeader>
        <CardTitle>{{ t('rewards.redeemTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <form class="flex flex-wrap items-end gap-2" novalidate @submit.prevent="submitRedeem">
          <div class="flex w-full max-w-sm flex-col gap-2">
            <FieldLabel for="rewards-redeem-code">{{ t('rewards.redeemPlaceholder') }}</FieldLabel>
            <Input
              id="rewards-redeem-code"
              v-model="redeemCode"
              :placeholder="t('rewards.redeemPlaceholder')"
              autocomplete="off"
              class="font-mono"
              data-testid="rewards-redeem-input"
            />
          </div>
          <Button
            type="submit"
            data-testid="rewards-redeem-submit"
            :disabled="redeemBusy || !redeemCode.trim()"
          >
            {{ t('rewards.redeemAction') }}
          </Button>
        </form>
        <div
          v-if="config.redeemCodeUrl"
          class="mt-4 flex flex-col items-start gap-2 sm:flex-row sm:items-center"
          data-testid="rewards-redeem-qr"
        >
          <QrCode :value="config.redeemCodeUrl" :alt="t('rewards.redeemWhere')" :size="120" />
          <div class="flex flex-col gap-1 text-sm">
            <span class="font-medium">{{ t('rewards.redeemWhere') }}</span>
            <span v-if="config.redeemCodeNote" class="text-muted-foreground" data-testid="rewards-redeem-note">{{ config.redeemCodeNote }}</span>
          </div>
        </div>
        <div v-if="redeemResult" class="mt-4 flex flex-wrap items-center gap-2 text-sm" data-testid="rewards-redeem-result">
          <Badge variant="secondary"><MorphIcon :icon="Ticket" reducedMotion="user" data-icon="inline-start" />{{ redeemResult.gift.title || redeemResult.gift.code }}</Badge>
          <span class="tabular-nums">{{ redeemedValue() }}</span>
          <span v-if="redeemResult.gift.valid_days > 0" class="text-muted-foreground">{{ t('rewards.rewardDays', { days: String(redeemResult.gift.valid_days) }) }}</span>
        </div>
      </CardContent>
    </Card>

    <Card>
      <CardHeader>
        <CardTitle>{{ t('rewards.issuesTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <div class="relative">
          <TablePanelSkeleton
            v-if="issuesHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="ui.listPageSize"
            :toolbar="false"
          />
          <Empty v-else-if="issuesHandle.error.value" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="TriangleAlert" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty v-else-if="issues.length === 0" class="py-10">
            <EmptyHeader>
              <EmptyMedia variant="icon"><MorphIcon :icon="Inbox" reducedMotion="user" /></EmptyMedia>
              <EmptyTitle>{{ t('rewards.issuesEmpty') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <template v-else>
            <StackTable :caption="t('rewards.issuesTitle')">
              <TableHeader>
                <TableRow>
                  <TableHead :class="COL.text.cls" data-col-display="identity">{{ t('rewards.colSource') }}</TableHead>
                  <TableHead :class="COL.text.cls">{{ t('rewards.colGift') }}</TableHead>
                  <TableHead :class="COL.badge.cls">{{ t('rewards.colStatus') }}</TableHead>
                  <TableHead :class="COL.datetime.cls">{{ t('rewards.colIssuedAt') }}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow v-for="row in issues" :key="row.id">
                  <TableCell :class="COL.text.cls">
                    <Badge variant="outline">
                      {{ row.source === 'activity' ? t('rewards.sourceActivity') : t('rewards.sourceCode') }}
                    </Badge>
                  </TableCell>
                  <TableCell :class="COL.text.cls"><span class="break-all">#{{ row.gift_id }}</span></TableCell>
                  <TableCell :class="COL.badge.cls">
                    <Badge :variant="row.status === 'issued' ? 'default' : row.status === 'failed' ? 'destructive' : 'secondary'">
                      {{ issueStatusText(row) }}
                    </Badge>
                  </TableCell>
                  <TableCell :class="COL.datetime.cls">{{ formatDateTime(row.issued_at || row.created_at) }}</TableCell>
                </TableRow>
              </TableBody>
            </StackTable>
            <PagerBar
              class="mt-4"
              :page="issuePage"
              :page-size="ui.listPageSize"
              :total="issuesTotal"
              @update:page="(p: number) => { issuePage = p; void issuesHandle.run() }"
            />
          </template>
          <LoadingOverlay :active="issuesHandle.loadedOnce.value && issuesHandle.loading.value" />
        </div>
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

    <ActivityTasksDialog
      v-model:open="tasksOpen"
      :title="tasksTitle"
      :tasks="tasksConditions"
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
          <div v-if="claimFailure.tasks.length" class="flex flex-col gap-2">
            <div class="font-medium">{{ t('rewards.unmetTasks') }}</div>
            <ul class="flex flex-col gap-2">
              <li
                v-for="task in claimFailure.tasks"
                :key="task.id"
                class="flex flex-col gap-0.5 rounded-md border px-3 py-2"
              >
                <span class="font-medium">{{ task.title || task.code }}</span>
                <span v-if="task.description" class="text-xs text-muted-foreground">{{ task.description }}</span>
                <span class="text-xs text-muted-foreground tabular-nums">
                  {{ task.progress.known ? `${task.progress.current}/${task.progress.target ?? 0}` : t('rewards.progressUnknown') }}
                </span>
              </li>
            </ul>
          </div>
        </div>
        <DialogFooter>
          <Button @click="claimFailure = null">{{ t('common.confirm') }}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </div>
</template>
