<script setup lang="ts">
/**
 * 用量总览(PORTAL_V2 §5.6,D8/D9):概览与用量分析合并后的唯一用户侧用量页。
 * 四板块:
 *   A KPI 五卡(请求数 / 成功率 / 总 Token 消耗 / 缓存 Tokens / 活跃天数,近 30 天口径;
 *     图片/视频 KPI 已于历史批次退役 —— MENDELEVIUM_V1 D5 令⑪ 注释口径校正);
 *   B 活跃度热力图(近 52 周 × 星期,6 级强度;RECTIFY_V2 D2:窗口 ≤366 天上限);
 *   C 用量趋势(时间 × 类型双控件内嵌于趋势卡;页面级无时间控件);
 *   D 用量明细(最近一周按日汇总表;VANTAGE_V1 D1 业主要求① = 7 天窗 + 零纵滚)。
 * UI_V4 D8:页头仅保留套餐元信息,手动刷新按钮移除(数据挂载即取,
 * 各板块失败统一上浮页面 Alert,RECTIFY_V2 D2)。
 */
import { TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, watch } from 'vue'
import { gatewayApi, normalizeError } from '@/api'
import type { UsageDayPoint } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { notifyError } from '@/lib/notify'
import { copyText } from '@/lib/copy'
import { diagnosticsDump } from '@/lib/diagnostics'
import { t } from '@/locales'
import { formatPercent, localYmd, detailRangeYmd, EMPTY_VALUE } from '@/lib/format'
import { summaryCallSide, usageFilters } from '@/lib/domain/usage'
import { formatNumber } from '@/lib/money'
import { formatQty } from '@/lib/number'
import { ACTIVITY_WEEKS } from '@/lib/domain/activity'
import { ActivityHeatmap, UsageDailyTable } from '@/lib/components'
import { UsageTrendCard } from '@/lib/components'
import { PageHeader } from '@/lib/components'
import { StatCards, type StatItem } from '@/lib/components'
import { LoadingOverlay } from '@/lib/components'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Empty,
  EmptyContent,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'

// HARMONY_V1 D5:本地日组装单源 format.localYmd(替换本文件手写 fmtDate)
const fmtDate = (d: Date): string => localYmd(d)

/** 活跃度窗口起点 = 52 周热力图列首(RECTIFY_V2 D2):本周一往前推 51 周,
 * 与 lib/activity.ts 的 ACTIVITY_WEEKS=52 同源;区间 ≤364 天 ≤ 后端 366 上限
 * (旧 13 个月月初窗口 372 天必 400,系"活跃度无数据"根因) */
const activityFrom = computed<string>(() => {
  const today = new Date()
  const local = new Date(today.getFullYear(), today.getMonth(), today.getDate())
  const dow = (local.getDay() + 6) % 7 // 周一=0
  const monday = new Date(local)
  monday.setDate(local.getDate() - dow)
  const first = new Date(monday)
  first.setDate(monday.getDate() - 7 * (ACTIVITY_WEEKS - 1))
  return fmtDate(first)
})

// ---- A:KPI(全期累计,WO-123 令③:禁「近 30 天」口径;不传 from/to = 后端缺省全期) ----
const kpiHandle = useAsyncData(async (signal) => {
  return gatewayApi.usageSummaryRange(usageFilters({}), signal)
})

/** 平均 RPM/TPM 口径 = 近 30 天(业主 2026-12-11 确认):总请求/总 Token ÷ 30×1440。 */
const AVG_WINDOW_DAYS = 30
const avgWindow = computed(() => {
  const cutoff = new Date()
  cutoff.setDate(cutoff.getDate() - (AVG_WINDOW_DAYS - 1))
  const from = localYmd(cutoff)
  const rows = (daily13Handle.data.value ?? []).filter(r => r.date >= from)
  const calls = rows.reduce((n, r) => n + r.calls, 0)
  const tokens = rows.reduce((n, r) => n + r.total_tokens, 0)
  const minutes = AVG_WINDOW_DAYS * 24 * 60
  return { rpm: calls / minutes, tpm: tokens / minutes }
})

const kpiItems = computed<StatItem[]>(() => {
  // WO-152 追加(业主):五卡**恒有骨架/恒有占位** —— 旧形数据未到返回空数组,
  // 骨架 `v-for="i in kpiItems.length"` 跟着 0 枚 ⇒ 五板块整段消失到数据返回。
  // 现构造上恒 5 项(无数据时值 = —),加载态骨架 / 就绪态卡片同数。
  const raw = kpiHandle.data.value
  const s = raw ? summaryCallSide(raw) : undefined
  // 六卡 = 累计请求数 / 成功率 / 累计 Token / 平均 RPM / 平均 TPM / 活跃天数。
  // 峰值放总数的 tooltip(不再单列峰值卡,文案不用冒号)。
  const daily = daily13Handle.data.value ?? []
  const lastActive = daily
    .filter(r => r.calls > 0)
    .map(r => r.date)
    .sort()
    .at(-1)
  // 成功率分母(平台责任请求数)= 成功 ÷ 成功率(可复算即给值)
  const denom =
    s != null && s.success_rate != null && s.success_rate > 0
      ? Math.round((s.success_count ?? 0) / s.success_rate)
      : null
  const qty = (v: number | undefined): string => (s ? formatQty(v) : EMPTY_VALUE)
  const avg = avgWindow.value
  return [
    {
      label: t('usageKpi.kpiRequests'),
      value: qty(s?.calls),
      hint: s
        ? t('adminUsage.hintRequestsPeak', { n: formatQty(s.peak_requests) })
        : undefined,
    },
    // GERMANIUM_V1 D4(业主令② 改判 GALLIUM Q1 / V159):成功率**不是**责任划分
    // 工具 —— 主卡与折线图同吃后端 `AGG_METRICS` 唯一表达式(分母已排除客户端
    // 主责与保护性拒绝 = 平台责任口径)。口径定义住址 = TERMS §13.2;
    // 责任四分只在管理端审计面呈现。
    { label: t('usageKpi.kpiSuccessRate'), value: s ? formatPercent(s.success_rate) : EMPTY_VALUE, hint: denom == null ? undefined : t('usageKpi.hintSuccessRate', { n: formatQty(denom) }) },
    // 令③:Token 构成走 adminUsage 单数据槽键在页面侧拼装(V71 机检:词典值
    // 禁三枚数据挤一格;与全局用量页同一词面)。
    {
      label: t('usageKpi.kpiTokens'),
      value: qty(s?.total_tokens),
      hint: s
        ? [
            t('adminUsage.hintTokensInput', { n: formatQty(s.prompt_tokens) }),
            t('adminUsage.hintTokensOutput', { n: formatQty(s.completion_tokens) }),
            t('adminUsage.hintTokensCached', { n: formatQty(s.cached_tokens) }),
            t('usageKpi.hintPeakTokens', { n: formatQty(s.peak_tokens) }),
          ]
        : undefined,
    },
    { label: t('usageKpi.kpiAvgRpm'), value: s ? formatNumber(Number(avg.rpm.toFixed(2))) : EMPTY_VALUE, hint: t('usageKpi.hintAvgWindow', { days: String(AVG_WINDOW_DAYS) }) },
    { label: t('usageKpi.kpiAvgTpm'), value: s ? formatQty(Math.round(avg.tpm)) : EMPTY_VALUE, hint: t('usageKpi.hintAvgWindow', { days: String(AVG_WINDOW_DAYS) }) },
    { label: t('usageKpi.kpiActiveDays'), value: s ? formatNumber(s.active_days) : EMPTY_VALUE, hint: lastActive == null ? undefined : t('usageKpi.hintActiveDays', { date: lastActive }) },
  ]
})

// ---- B:活跃度(13 个月日序列;UTC_UI_V1 W4:tz 感知本地日桶) ----
const daily13Handle = useAsyncData(async (signal) => {
  const daily = await gatewayApi.usageDaily(
    usageFilters({ dateFrom: activityFrom.value, dateTo: fmtDate(new Date()) }),
    signal,
  )
  return daily.points
})

// AMERICIUM D11(令⑩):52 周日序列已是全窗口,7 天明细直接从同一份数据派生 ——
// 旧形态对同一窗口再发一次 `/api/v1/usage/daily`(重复请求),现零第二请求。
const heatmapRows = computed<UsageDayPoint[]>(() => daily13Handle.data.value ?? [])

// LANTHANUM_V1 D1(WO-110 TG10,Q-1 业主拍板):活跃度预加载骨架改**覆盖式** ——
// 组件恒挂载(数据未到先渲占位矩阵),骨架 = `absolute inset-0` 盖在内容盒上,
// 高度恒等于内容盒**真高**(格宽随提交宽拉伸后高度是宽度的函数,页面侧任何
// 公式复算都会跳变)。CURIUM CU-09「两态零跳变」由构造保持;SEABORGIUM D1
// 「零宽度观察源」维持(页面零 RO,宽度唯一观察源在组件内)。
// 旧 CURIUM「骨架高 = 内容高公式」随拉伸几何退役(页面侧复算必跳变)。

// ---- D:用量明细(最近一周,VANTAGE_V1 D1;倒序) ----
const detailRange = computed<[string, string]>(() => {
  const r = detailRangeYmd()
  return [r.from, r.to]
})

// POLONIUM_V1 D1:日明细源 = `/api/v1/usage/daily`(恒 day 粒度)⇒ 点位类型收窄为
// `UsageDayPoint`(带 `date`);旧注解 `UsagePoint[]` 把联合类型摊开,模板读 `row.date`
// 在 hour 变体上不成立 —— 生产构建(vue-tsc -b)会红,`--noEmit` 面不报(catch 面差异)。
const dailyRows = computed<UsageDayPoint[]>(() => {
  const [from, to] = detailRange.value
  return (daily13Handle.data.value ?? [])
    .filter(r => r.date >= from && r.date <= to)
    .sort((a, b) => b.date.localeCompare(a.date))
})

// SPECTRUM D7(V-D7-5):页级 destructive Alert 退役 —— 只读失败 = toast +
// 板块中性空态卡重试(ZENITH D2 口径,对齐 ProvidersPage 标杆);
// RECTIFY_V2 D2 的「错误可见化」语义由 toast + Empty 双通道满足。
// POLONIUM_V1 D2(NE-15):**取消档静默 + 逐板块上报** —— 旧实现只报第一条且不看档,
// 一块板块失败会盖住其它板块的失败,而用户主动切筛选触发的中止也会弹「失败」。
watch(
  () => [kpiHandle.error.value, daily13Handle.error.value] as const,
  (errs) => {
    const seen = new Set<string>()
    for (const e of errs) {
      if (!e) continue
      const normalized = normalizeError(e)
      if (normalized.kind === 'aborted') continue
      // T5 静默刷新:已有缓存则轮询失败不弹(门面同口径)
      if (kpiHandle.data.value !== null || daily13Handle.data.value !== null) continue
      // 同源失败(同一后端故障打三块)只报一次:签名 = 档 + 码 + 状态
      const sig = `${normalized.kind}:${normalized.code ?? ''}:${normalized.status}`
      if (seen.has(sig)) continue
      seen.add(sig)
      notifyError(normalized)
    }
  },
)

/** 复制现场(POLONIUM_V1 D2 / NE-12):**用户主动**取走完整诊断(状态码/稳定码/
 *  request-id 全在内),页面不出现任何内部标识文本 —— 与机制旁白禁令同口径。
 *  剪贴板写入与成败反馈走 `lib/copy.ts` 单源(禁各页自写 try/catch:CLARITY D4 教训)。 */
function copyDiagnostics(): void {
  void copyText(diagnosticsDump({ page: 'usage-portal' }))
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('usageKpi.title')"
    />

    <!-- A:KPI 五卡(CRAFT_V1 D10:常驻渲染 + 刷新 overlay;骨架仅首载。
         UNQUADQUADIUM 令①:骨架与卡片**互斥**(四相位范式,与全局用量页同形) -->
    <div class="relative">
      <StatCards
        :items="kpiItems"
        :loading="kpiHandle.phase.value === 'loading'"
        :skeleton-count="kpiItems.length"
        :columns="3"
      />
      <LoadingOverlay :active="kpiHandle.loadedOnce.value && kpiHandle.loading.value" />
    </div>

    <!-- B:活跃度(近 52 周 × 星期,6 级;RECTIFY_V2 D2 窗口收敛) -->
    <Card>
      <CardHeader>
        <CardTitle>
          {{ t('usageHub.activityTitle') }}
        </CardTitle>
      </CardHeader>
      <CardContent>
        <div
          class="relative"
        >
          <!-- LANTHANUM D1:组件恒挂载(宽度唯一观察源在其内);加载骨架 = 覆盖式
               absolute inset-0(高度 = 内容盒真高,两态零跳变由构造保持) -->
          <ActivityHeatmap
            v-if="!daily13Handle.error.value"
            :days="heatmapRows"
          />
          <!-- SPECTRUM D7:失败 = 中性空态 + 重试(toast 已通知);Alert 退役 -->
          <Empty
            v-if="daily13Handle.error.value"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
            <EmptyContent>
              <!-- POLONIUM_V1 D2(NE-12):用户主动复制完整现场(状态码/稳定码/request-id),
                   页面不渲染任何内部标识文本 ⇒ 与机制旁白禁令不冲突 -->
              <Button
                variant="ghost"
                size="sm"
                data-testid="usage-copy-diagnostics"
                @click="copyDiagnostics"
              >
                {{ t('common.copyDiagnostics') }}
              </Button>
            </EmptyContent>
          </Empty>
          <!-- LANTHANUM D1:加载骨架 = 覆盖层(高度 = 内容盒真高;零公式复算零宽源) -->
          <div
            v-if="daily13Handle.phase.value === 'loading'"
            class="absolute inset-0 z-10"
            data-testid="usage-activity-skeleton"
          >
            <Skeleton class="h-full w-full" />
          </div>
          <LoadingOverlay :active="daily13Handle.loadedOnce.value && daily13Handle.loading.value" />
        </div>
      </CardContent>
    </Card>

    <!-- C:用量趋势(时间 × 类型双控件内嵌于卡内;页面级无时间控件) -->
    <UsageTrendCard />

    <!-- MOLYBDENUM_V1 D17(业主令③):使用热度 = **分组 × 时间桶**堆叠柱
         (模型/模型厂商/客户端 × 天/周/月,全用户可见,热门指数可切)。
         旧「调用分布」卡(整区间排行条)随本件就绪**整链退役**(D14)。 -->

    <!-- D:用量明细(DUBNIUM_V1 D7 令⑩:标题与全局用量一致「用量明细（按日）」;
         「近 7 天」标签删除,数据窗口语义不变 — USAGE_DETAIL_DAYS 仍驱动取数) -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('usageKpi.dailyTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <!-- DUBNIUM_V1 D7(令⑩):用量明细 = 共享件 `UsageDailyTable`(与全局用量
             同一实现;列契约 time→requests→successRate→tokens→cost 单源)。 -->
        <UsageDailyTable
          :rows="dailyRows"
          :loading="daily13Handle.phase.value === 'loading'"
          :loaded-once="daily13Handle.loadedOnce.value"
          :error="!!daily13Handle.error.value"
          test-id="usage-detail"
        />
      </CardContent>
    </Card>
  </div>
</template>
