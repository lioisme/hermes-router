<script setup lang="ts">
/**
 * 钱包页(ZENITH D11):余额 / 完整流水(服务端分页,时间倒序)。
 * 数据源(仅 JWT,AURUM_V1 D3):GET /v1/wallet、GET /v1/wallet/transactions。
 * 金额展示单源 formatUsd(R11);流水表体 = 统一件 WalletTransactionsTable
 * (UNTRITRIUM 批2 B2:与管理面交易流水 Tab 同件同款,kind/着色单源随件)。
 * T4(2026-12-14 令④):兑换码核销归钱包页(全站单一核销面)。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { notifyError, notifySuccess, notifyWarn } from '@/lib/notify'
import { gatewayApi, rewardsApi } from '@/api'
import type { RewardCodeRedeemResultDto } from '@/api'
import { useSessionStore } from '@/stores/session'
import { t } from '@/locales'
import { formatUsd, formatNumber } from '@/lib/money'
import { Badge } from '@/components/ui/badge'
import { Input } from '@/components/ui/input'
import { Ticket } from 'lucide'
import { QrCode } from '@/lib/components'
import { notifyFromApiError } from '@/lib/notify'
import { newIdempotencyKey } from '@/lib/idempotency'
import { useAsyncData } from '@/composables/useAsyncData'
import { LoadingOverlay, NumberInput, PageHeader, PagerBar, TablePanelSkeleton, WalletTransactionsTable } from '@/lib/components'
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
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Field, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { useUiStore } from '@/stores/ui'
import { usePublicConfigStore } from '@/stores/public-config'

// ── 余额(加载态 Skeleton;数值禁中性占位串,失败呈现中性重试入口)──
// SUMMIT_V1 D3(业主要求③):余额权威值同步回写会话快照(session.me.balance),
// 个人资料页等同源消费面零刷新即见新余额
const ui = useUiStore()
const router = useRouter()
const session = useSessionStore()
const balance = ref<number | null>(null)
const balanceLoading = ref(true)

async function loadBalance() {
  balanceLoading.value = true
  try {
    const w = await gatewayApi.wallet()
    balance.value = w.balance
    // SUMMIT D3:权威余额回写会话快照(个人资料等同源面零刷新生效)
    session.patchMe({ balance: w.balance })
  }
  catch (e) {
    // ZENITH D2 建;UNTRITRIUM 批2 令⑦改判:只读加载失败 → toast + 中性错误空态,禁重试钮
    notifyError(e)
  }
  finally {
    balanceLoading.value = false
  }
}

// ── 流水(服务端分页,默认 20/页;时间倒序由后端保证)──
const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })
const txHandle = useAsyncData(signal =>
  gatewayApi.walletTransactions(page.value, pageSize.value, signal),
)
const txRows = computed(() => txHandle.data.value?.transactions ?? [])
const txTotal = computed(() => txHandle.data.value?.total ?? 0)

// T5 静默刷新(2026-12-14 令⑤):与账单口径一致——首载失败响亮,轮询失败静默保旧。
watch(() => txHandle.error.value, (err) => {
  if (err && txHandle.data.value === null) notifyError(err)
})

/** POLONIUM_V1 D2:键 → 文案经呈现单源(旧动态键 `wallet.kind.${kind}` 在词典缺键时
 *  静默显示原始键串;现由穷尽映射 + 三向闭集门禁保证每枚枚举值都有词条)。
 *  UNTRITRIUM 批2 B2:表体上收统一件,kind 词条/着色随件(单源不搬家)。 */

// T4:兑换码核销卡在本页(单一核销面);活动中心不再承载表单。

// ── 提现(FERRUM_V1 D7;URANIUM D3 令③⑤改判)────────────────────────────
// 入口收敛余额卡按钮;单活动单与余额校验是服务端权威(409 `withdrawal_active_exists`
// 经 notifyError 以稳定码文案呈现,前端不预判、不隐藏入口)。单状态/凭证/驳回原因
// 归流水单账本承载(管理面决定时回写 withdraw 流水行说明)——「我的提现」独立
// 清零退役(业主第九十一次令③:充值、提现、消费、生产仅仅归钱包流水管)。
const withdrawOpen = ref(false)
const withdrawAmount = ref<number | undefined>(undefined)
const withdrawBusy = ref(false)

async function submitWithdrawal() {
  // LANTHANUM D2(TG10):金额守卫显式 >0(旧 truthiness 早退把合法 0 与空值混判;
  // 上限不预判 —— 单活动单与余额校验是服务端权威,旧硬编码上限魔数退役)
  // 提交键保持可点(NumberInput 失焦提交语义,见下方模板注释);空/非正金额给警告,
  // 不再静默早退。
  if (withdrawBusy.value) return
  if (!withdrawAmount.value || withdrawAmount.value <= 0) {
    notifyWarn('wallet.withdrawAmountInvalid')
    return
  }
  withdrawBusy.value = true
  try {
    const w = await gatewayApi.requestWithdrawal(withdrawAmount.value, newIdempotencyKey())
    notifySuccess('wallet.withdrawSubmitted', { no: w.withdrawal_no })
    withdrawOpen.value = false
    withdrawAmount.value = undefined
    await loadBalance()
    page.value = 1
    void txHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    withdrawBusy.value = false
  }
}

// ── 充值/提现入口启停(URANIUM D3 令⑤):/public/config 匿名面为显隐单源,
// 后端 403(topup_disabled / withdraw_disabled)为真值裁决。
// WO-153 令②:缺省口径**单源 = 后端 fail-closed**(缺行/脏值 = 停用,
// `entry_gate_enabled`)+ `publicConfigDefaults.ts` 的 false;此处禁再写放行型
// 回退(`?? true`)—— 三口径并存正是「开关显示开着、点进去 403」的根因。
const publicConfig = usePublicConfigStore()
const topupEnabled = computed(() => publicConfig.publicConfig.topup_enabled)
const withdrawEnabled = computed(() => publicConfig.publicConfig.withdraw_enabled)

function goCheckout() {
  void router.push('/checkout')
}

// T4 兑换码核销(迁自活动中心;成功回单余额+流水同源刷新)。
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
    await Promise.all([loadBalance(), txHandle.run()])
  } catch (e) {
    notifyFromApiError(e)
  } finally {
    redeemBusy.value = false
  }
}

const redeemBalance = computed(() => redeemResult.value?.balance_micros ?? null)
const redeemTokens = computed(() =>
  (redeemResult.value?.cards ?? []).reduce((n, c) => n + c.tokens_total, 0),
)



onMounted(() => {
  void loadBalance()
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('wallet.title')"
    />

    <!-- 余额(ZENITH D11:大数 formatUsd;URANIUM D3 令⑤:充值/提现 = 同一资金
         底座的两种表达,按钮入余额卡,启停感知 /public/config 同名键) -->
    <Card>
      <CardHeader>
        <CardTitle>
          {{ t('wallet.balance') }}
        </CardTitle>
        <CardAction class="flex items-center gap-2">
          <!-- WO-118 令⑥:启停 = 呈现闸(停用不渲染按钮,非 disabled);真值裁决仍归后端 403 闸 -->
          <Button
            v-if="topupEnabled"
            size="sm"
            data-testid="wallet-topup-open"
            @click="goCheckout"
          >
            {{ t('wallet.topupAction') }}
          </Button>
          <Button
            v-if="withdrawEnabled"
            size="sm"
            variant="outline"
            data-testid="wallet-withdraw-open"
            @click="withdrawOpen = true"
          >
            {{ t('wallet.withdrawAction') }}
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent>
        <Skeleton
          v-if="balanceLoading"
          class="h-9 w-44 max-w-full"
        />
        <!-- SPECTRUM D7:加载完成仍无余额 = 真错误态(非空数据),统一走 Empty+重试 -->
        <Empty
          v-else-if="balance === null"
          class="py-4"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <p
          v-else
          class="font-semibold text-3xl tabular-nums"
          data-testid="wallet-balance"
        >
          {{ formatUsd(balance) }}
        </p>
      </CardContent>
    </Card>

    <!-- T4:兑换码核销卡(全站单一核销面;表单/结果/二维码同归钱包) -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('rewards.redeemTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <form class="flex flex-wrap items-end gap-2" novalidate @submit.prevent="submitRedeem">
          <div class="flex w-full max-w-sm flex-col gap-2">
            <FieldLabel for="wallet-redeem-code">{{ t('rewards.redeemPlaceholder') }}</FieldLabel>
            <Input
              id="wallet-redeem-code"
              v-model="redeemCode"
              :placeholder="t('rewards.redeemPlaceholder')"
              autocomplete="off"
              class="font-mono"
              data-testid="wallet-redeem-input"
            />
          </div>
          <Button
            type="submit"
            data-testid="wallet-redeem-submit"
            :disabled="redeemBusy || !redeemCode.trim()"
          >
            {{ t('rewards.redeemAction') }}
          </Button>
        </form>
        <div
          v-if="publicConfig.publicConfig.redeem_code_url"
          class="mt-4 flex flex-col items-start gap-2 sm:flex-row sm:items-center"
          data-testid="wallet-redeem-qr"
        >
          <QrCode :value="publicConfig.publicConfig.redeem_code_url" :alt="t('rewards.redeemWhere')" :size="120" />
          <div class="flex flex-col gap-1 text-sm">
            <span class="font-medium">{{ t('rewards.redeemWhere') }}</span>
            <span v-if="publicConfig.publicConfig.redeem_code_note" class="text-muted-foreground" data-testid="wallet-redeem-note">{{ publicConfig.publicConfig.redeem_code_note }}</span>
          </div>
        </div>
        <div v-if="redeemResult" class="mt-4 flex flex-wrap items-center gap-2 text-sm" data-testid="wallet-redeem-result">
          <Badge variant="secondary"><MorphIcon :icon="Ticket" reducedMotion="user" data-icon="inline-start" />{{ redeemResult.gift.title || redeemResult.gift.code }}</Badge>
          <Badge v-if="redeemResult.gifts.length > 1" variant="outline">{{ t('rewards.giftCount', { n: redeemResult.gifts.length }) }}</Badge>
          <span v-if="redeemBalance" class="tabular-nums">{{ t('wallet.balance') }} {{ formatUsd(redeemBalance / 1_000_000) }}</span>
          <span v-if="redeemTokens > 0" class="tabular-nums">{{ formatNumber(redeemTokens) }} Token</span>
          <span v-if="!redeemBalance && redeemTokens === 0" class="tabular-nums">{{ t('rewards.giftCount', { n: redeemResult.gifts.length }) }}</span>
          <span v-if="redeemResult.gifts.length === 1 && redeemResult.gift.valid_days > 0" class="text-muted-foreground">{{ t('rewards.rewardDays', { days: String(redeemResult.gift.valid_days) }) }}</span>
        </div>
      </CardContent>
    </Card>

    <!-- URANIUM D3(令③⑤):「申请提现」卡与「我的提现」卡退役 —— 入口收敛余额卡,
         状态承载归流水单账本(管理面决定时回写 withdraw 流水行说明);Dialog 保留在文末 -->

    <!-- 流水(完整分页表格;amount 正负着色走语义 token) -->
    <Card>
      <CardHeader>
        <CardTitle>
          {{ t('aurum.wallet.transactions') }}
        </CardTitle>
      </CardHeader>
      <CardContent>
        <!-- CRAFT_V1 D10:内容常驻,刷新 overlay;骨架仅首载 -->
        <div class="relative">
          <TablePanelSkeleton
            v-if="txHandle.phase.value === 'loading'"
            bare
            :gap="0"
            :rows="pageSize"
            :toolbar="false"
          />
          <!-- SPECTRUM D7:错误/空双分 —— 「重试」仅在失败态出现 -->
          <Empty
            v-else-if="txHandle.error.value"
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
            v-else-if="txRows.length === 0"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="Inbox" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('wallet.noTransactions') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <template v-else>
            <!-- UNTRITRIUM 批2 B2(令③):统一流水表业务件 —— 与管理面交易流水 Tab 同件同款 -->
            <WalletTransactionsTable :rows="txRows" />
            <PagerBar
              class="mt-4"
              :page="page"
              :page-size="pageSize"
              :total="txTotal"
              @update:page="(p: number) => { page = p; void txHandle.run() }"
              @update:page-size="(s: number) => { pageSize = s; page = 1; void txHandle.run() }"
            />
          </template>
          <LoadingOverlay
            :active="txHandle.loadedOnce.value && txHandle.loading.value"
          />
        </div>
      </CardContent>
    </Card>

    <!-- 申请提现(FERRUM_V1 D7;金额 USD,服务端校验余额与单活动单) -->
    <Dialog
      :open="withdrawOpen"
      @update:open="(v: boolean) => { withdrawOpen = v }"
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{{ t('wallet.withdrawTitle') }}</DialogTitle>
        </DialogHeader>
        <form
          novalidate
          class="flex flex-col gap-4"
          @submit.prevent="submitWithdrawal"
        >
          <Field>
            <FieldLabel for="wallet-withdraw-amount">{{ t('wallet.withdrawAmount') }}</FieldLabel>
            <NumberInput
              id="wallet-withdraw-amount"
              v-model="withdrawAmount"
              :min="0.01"
              :step="0.01"
              class="w-40 tabular-nums"
              data-testid="wallet-withdraw-amount"
            />
          </Field>
          <DialogFooter>
            <!-- FERRUM_V1 D7 修正:提交键**不得**以 `!withdrawAmount` 设禁用 —— `NumberInput`
                 的值提交发生在**失焦**(reka NumberField `applyInputValue`),而禁用键收不到
                 mousedown ⇒ 键永不失焦、值永不提交 = 鼠键用户的死局(实测回填 1.25 后键恒禁用)。
                 键可点后:点击先触发失焦 → 值提交 → 表单提交读到值;空值由 submitWithdrawal 早退兜住。 -->
            <Button
              type="button"
              variant="outline"
              @click="withdrawOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              data-testid="wallet-withdraw-submit"
              :disabled="withdrawBusy"
            >
              {{ t('wallet.withdrawSubmit') }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </div>
</template>
