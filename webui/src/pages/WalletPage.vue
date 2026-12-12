<script setup lang="ts">
/**
 * 钱包页(ZENITH D11):余额 / 兑换码核销 / 完整流水(服务端分页,时间倒序)。
 * 数据源(仅 JWT,AURUM_V1 D3):GET /v1/wallet、GET /v1/wallet/transactions、
 * POST /v1/wallet/redeem。
 * 金额展示单源 formatUsd(R11);流水表体 = 统一件 WalletTransactionsTable
 * (UNTRITRIUM 批2 B2:与管理面交易流水 Tab 同件同款,kind/着色单源随件);
 * 兑换成功 = 余额快照就地更新 + 流水局部重取,零整页刷新。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { notifyError, notifySuccess, notifyWarn } from '@/lib/notify'
import { gatewayApi } from '@/api'
import { useSessionStore } from '@/stores/session'
import { t } from '@/locales'
import { formatUsd } from '@/lib/money'
import { newIdempotencyKey } from '@/lib/idempotency'
import { useAsyncData } from '@/composables/useAsyncData'
import { LoadingOverlay, NumberInput, PageHeader, PagerBar, QrCode, TablePanelSkeleton, WalletTransactionsTable } from '@/lib/components'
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
import { Input } from '@/components/ui/input'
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

// ZENITH D2:只读加载失败 → toast(错误细节不上页面)
watch(() => txHandle.error.value, (err) => {
  if (err) notifyError(err)
})

/** POLONIUM_V1 D2:键 → 文案经呈现单源(旧动态键 `wallet.kind.${kind}` 在词典缺键时
 *  静默显示原始键串;现由穷尽映射 + 三向闭集门禁保证每枚枚举值都有词条)。
 *  UNTRITRIUM 批2 B2:表体上收统一件,kind 词条/着色随件(单源不搬家)。 */

// ── 兑换码核销(无效/已用/停用稳定 code 由 apiErrorMessage 归一)──
const redeemCode = ref('')
const redeemBusy = ref(false)

async function submitRedeem() {
  const code = redeemCode.value.trim()
  if (!code) return
  redeemBusy.value = true
  try {
    const res = await gatewayApi.walletRedeem(code)
    // SPECTRUM D5 exempt(承 ZENITH D1 豁免,补标记):walletRedeem 响应不含流水行快照,
    // 余额以响应就地更新;流水区局部重取(回第 1 页),零整页刷新
    balance.value = res.balance
    // SUMMIT D3(业主要求③,F7 整改):兑换即回写会话余额(旧缺口 = 资料页旧余额)
    session.patchMe({ balance: res.balance })
    notifySuccess('wallet.redeemSuccess', { value: formatUsd(res.value) })
    redeemCode.value = ''
    page.value = 1
    void txHandle.run()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    redeemBusy.value = false
  }
}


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
// MOSCOVIUM_V1 D7(令⑦):兑换码获取地址二维码(管理员设置;URL 空 = 零新增元素;
// 说明空 = 回落内置词典提示)。出码单源 = QrCode(本地编码,零第三方)。
const redeemCodeUrl = computed(() => publicConfig.redeemCodeUrl)
const redeemCodeNote = computed(() => publicConfig.redeemCodeNote)
const withdrawEnabled = computed(() => publicConfig.publicConfig.withdraw_enabled)

function goCheckout() {
  void router.push('/checkout')
}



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

    <!-- 兑换码核销 -->
    <Card>
      <CardHeader>
        <CardTitle>
          {{ t('wallet.redeemTitle') }}
        </CardTitle>
      </CardHeader>
      <CardContent>
        <!-- MOSCOVIUM_V1 D7(令⑦):获取地址二维码 + 说明(管理员在系统设置配置;
             未配置 = 本块整体不渲染,零新增元素)。 -->
        <div
          v-if="redeemCodeUrl"
          class="mb-4 flex flex-wrap items-center gap-4"
          data-testid="wallet-redeem-qr"
        >
          <QrCode
            :value="redeemCodeUrl"
            :alt="t('wallet.redeemQrAlt')"
            :size="160"
            class="size-40 shrink-0 rounded-md border bg-card"
          />
          <p v-if="redeemCodeNote" class="min-w-0 flex-1 text-sm text-muted-foreground" data-testid="wallet-redeem-note">
            {{ redeemCodeNote }}
          </p>
        </div>
        <form
          class="flex flex-wrap items-center gap-2"
          novalidate
          @submit.prevent="submitRedeem"
        >
          <Input
            v-model="redeemCode"
            :placeholder="t('wallet.redeemPlaceholder')"
            data-testid="wallet-redeem-input"
            autocomplete="off"
            class="w-full max-w-xs font-mono"
          />
          <Button
            type="submit"
            data-testid="wallet-redeem-submit"
            :disabled="redeemBusy || !redeemCode.trim()"
          >
            {{ t('wallet.redeemAction') }}
          </Button>
        </form>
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
