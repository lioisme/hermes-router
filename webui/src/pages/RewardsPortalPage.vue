<script setup lang="ts">
/**
 * Activity center: claim activities, redeem gift codes, review claims and
 * quota cards. No polling; claims re-fetch on demand.
 */
import { Gift, Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref } from 'vue'
import {
  rewardsApi,
  oauthErrorMessage,
  type QuotaCardDto,
  type RewardActivityDto,
  type RewardCardDetailDto,
  type RewardFailedTaskDto,
  type RewardIssueDto,
} from '@/api'
import { t, type MessageKey } from '@/locales'
import { useAsyncData } from '@/composables/useAsyncData'
import { formatNumber, formatUsd } from '@/lib/money'
import { formatDateTime, EMPTY_VALUE } from '@/lib/format'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { rewardErrorDetail, rewardFailedTasks } from '@/lib/domain/marketing'
import { notifyErrorText, notifyFromApiError, notifySuccess } from '@/lib/notify'
import { oauthApi } from '@/oauth/api'
import { useUiStore } from '@/stores/ui'
import { useSessionStore } from '@/stores/session'
import {
  ActivityCard,
  ActivityTasksDialog,
  CardSkeleton,
  KvRow,
  LoadingOverlay,
  PageHeader,
  PagerBar,
  PasswordInput,
  QuotaCardsTable,
  StackTable,
  StatCards,
  TablePanelSkeleton,
  TruncatedText,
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
const session = useSessionStore()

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
const claimBusy = computed(() => claiming.value !== null)

const reauthBusy = ref(false)
const reauthPasswordOpen = ref(false)
const reauthPassword = ref('')

/** T3(2026-12-15 令③):重新授权 = **绑定流**(登录流可能切换身份)。
 *  有密码账号先收当前密码;无密码账号直接跳转。 */
async function startGithubLink(password: string): Promise<void> {
  reauthBusy.value = true
  try {
    const res = await oauthApi.linkStart('github', password)
    if (res.authorize_url) window.location.href = res.authorize_url
  }
  catch (e) {
    notifyErrorText(oauthErrorMessage(e))
  }
  finally {
    reauthBusy.value = false
  }
}

function reauthGithub(): void {
  if (reauthBusy.value) return
  if (session.me?.password_set === false) {
    void startGithubLink('')
    return
  }
  reauthPassword.value = ''
  reauthPasswordOpen.value = true
}

async function confirmReauth(): Promise<void> {
  if (!reauthPassword.value) return
  await startGithubLink(reauthPassword.value)
  reauthPasswordOpen.value = false
}

const claimFailure = ref<{ message: string, tasks: RewardFailedTaskDto[] } | null>(null)

/** 任务清单 = 单例弹层(2026-12-15 令⑥);卡面只保留进度与入口。 */
const tasksOpen = ref(false)
const tasksActivity = ref<RewardActivityDto | null>(null)
function openTasks(activity: RewardActivityDto): void {
  tasksActivity.value = activity
  tasksOpen.value = true
}

function reportClaimFailure(e: unknown) {
  notifyFromApiError(e)
  const failed = rewardFailedTasks(e)
  // T3:324 仅「任务未达成」需要明细弹层;409/502 等校验错误由本地化吐司承载,
  // 不再把后端英文 message 直接铺进弹层。
  if (failed.length) {
    claimFailure.value = { message: rewardErrorDetail(e)?.message ?? '', tasks: failed }
  }
}

async function claim(activity: RewardActivityDto) {
  if (claimBusy.value) return
  claiming.value = activity.id
  try {
    await rewardsApi.claimActivity(activity.id)
    notifySuccess('rewards.claimSuccess')
    void Promise.all([activitiesHandle.run(), cardsHandle.run(), issuesHandle.run()])
  } catch (e) {
    reportClaimFailure(e)
  } finally {
    claiming.value = null
  }
}

// T4(2026-12-14 令④):兑换码核销已迁回钱包页(全站单一核销面),本页不再承载表单。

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
            <ActivityCard
              v-for="activity in activities"
              :key="activity.id"
              :activity="activity"
              :disabled="claimBusy"
              @claim="claim(activity)"
              @reauth="reauthGithub"
              @view-tasks="openTasks(activity)"
            />
          </div>
          <LoadingOverlay :active="activitiesHandle.loadedOnce.value && activitiesHandle.loading.value" />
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
                  <TableCell :class="COL.text.cls"><TruncatedText :text="row.gift_title || row.gift_code || EMPTY_VALUE" /></TableCell>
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

    <Dialog
      :open="reauthPasswordOpen"
      @update:open="(open: boolean) => { reauthPasswordOpen = open }"
    >
      <DialogContent data-testid="rewards-reauth-password">
        <DialogHeader>
          <DialogTitle>{{ t('rewards.reauthPasswordTitle') }}</DialogTitle>
        </DialogHeader>
        <div class="flex flex-col gap-2 text-sm">
          <p class="text-muted-foreground">{{ t('rewards.reauthPasswordBody') }}</p>
          <PasswordInput
            v-model="reauthPassword"
            :placeholder="t('settings.currentPassword')"
            :aria-label="t('settings.currentPassword')"
            autocomplete="current-password"
          />
        </div>
        <DialogFooter>
          <Button variant="outline" :disabled="reauthBusy" @click="reauthPasswordOpen = false">
            {{ t('common.cancel') }}
          </Button>
          <Button :disabled="!reauthPassword || reauthBusy" @click="confirmReauth">
            {{ t('common.confirm') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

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

    <ActivityTasksDialog
      :open="tasksOpen"
      :title="tasksActivity?.title ?? ''"
      :tasks="tasksActivity?.tasks ?? []"
      @update:open="(v: boolean) => (tasksOpen = v)"
    />
  </div>
</template>
