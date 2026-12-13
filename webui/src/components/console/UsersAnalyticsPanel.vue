<script setup lang="ts">
/**
 * 用户域数据分析(MAGNESIUM_V1 D5;业主令⑤)。
 *
 * 一次请求四维并出(`GET /admin/users/analytics?days=7|30|90`):
 *  * 用户增长 = 日新增柱 + 累计 KPI(注册唯一,可求和);
 *  * 活跃度 = 日活跃折线(纵轴人数、横轴时间;窗口值服务端去重);
 *  * 邮箱 = 已验证 / 未验证 / 未绑定三扇(未绑定也入图,业主点名);
 *  * 第三方平台 = 逐平台绑定人数横向柱(未绑定走 KPI,不与平台同尺)。
 *
 * 图形语言单源:`BarChart` / `TrendChart` / `PieChart`(全部 `@unovis` 薄装配);
 * 零自绘 SVG、零第二引擎。四相:首载同形骨架 → 就绪;刷新常驻 + `LoadingOverlay`。
 */
import { computed, ref, watch } from 'vue'
import { TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { usersApi } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { formatPercent } from '@/lib/format'
import { formatQty } from '@/lib/number'
import { chartSeriesColor } from '@/lib/chart'
import { RANGE_LABEL, RANGE_ORDER, type RangeKey } from '@/lib/ranges'
import type { TrendSeries } from '@/lib/domain/trend'
import {
  activityRows as toActivityRows,
  emailSlices as toEmailSlices,
  growthItems as toGrowthItems,
  oauthItems as toOauthItems,
  ratio,
} from '@/lib/domain/userAnalytics'
import {
  BarChart,
  CardSkeleton,
  ChartCard,
  FilterBar,
  FilterSelect,
  LoadingOverlay,
  MailDomainPie,
  PieChart,
  StatCards,
  TrendChart,
  type StatItem,
} from '@/lib/components'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'

const range = ref<RangeKey>('30d')
const rangeFilterOptions = computed(() => RANGE_ORDER.analytics.map(key => ({ value: key, label: t(RANGE_LABEL[key]) })))
const daysOf = (key: RangeKey): 7 | 30 | 90 => (key === '7d' ? 7 : key === '90d' ? 90 : 30)
const handle = useAsyncData(
  signal => usersApi.analytics(daysOf(range.value), signal),
  { arrayKey: 'growth' },
)

watch(range, () => { void handle.run() })

const data = computed(() => handle.data.value)
const totalUsers = computed(() => data.value?.email.total ?? 0)
const withEmail = computed(() =>
  (data.value?.email.with_email_verified ?? 0) + (data.value?.email.with_email_unverified ?? 0),
)

const kpis = computed<StatItem[]>(() => {
  const d = data.value
  if (!d) return []
  return [
    { label: t('usersAnalytics.kpiTotalUsers'), value: formatQty(totalUsers.value) },
    { label: t('usersAnalytics.kpiNewUsers'), value: formatQty(d.new_users_total) },
    { label: t('usersAnalytics.kpiActiveUsers'), value: formatQty(d.active_users_window) },
    {
      label: t('usersAnalytics.kpiEmailBinding'),
      value: formatPercent(ratio(withEmail.value, totalUsers.value)),
    },
    {
      label: t('usersAnalytics.kpiOauthBinding'),
      value: formatPercent(ratio(d.oauth.bound_users, totalUsers.value)),
    },
  ]
})

const growthItems = computed(() => (data.value ? toGrowthItems(data.value) : []))
const activityRows = computed(() => (data.value ? toActivityRows(data.value) : []))
const activitySeries = computed<TrendSeries[]>(() => [{
  key: 'active_users',
  label: 'usersAnalytics.seriesActiveUsers',
  color: chartSeriesColor(0),
  value: p => Number((p as unknown as { active_users?: number }).active_users ?? 0),
}])

const emailSlices = computed(() => (data.value
  ? toEmailSlices(data.value, {
      verified: t('users.emailVerified'),
      unverified: t('users.emailUnverified'),
      unbound: t('users.emailUnbound'),
    })
  : []))

const oauthItems = computed(() => (data.value ? toOauthItems(data.value) : []))
</script>

<template>
  <div class="relative flex flex-col gap-4">
    <FilterBar class="sm:justify-end">
      <FilterSelect
        :model-value="range"
        :options="rangeFilterOptions"
        :label="t('logs.filterDateRange')"
        testid="users-analytics-range"
        @update:model-value="(v) => { range = v as RangeKey }"
      />
    </FilterBar>

    <div
      v-if="handle.phase.value === 'loading'"
      class="flex flex-col gap-4"
      data-testid="users-analytics-loading"
    >
      <StatCards :items="[]" loading :skeleton-count="5" />
      <div class="grid gap-4 @3xl/main:grid-cols-2">
        <CardSkeleton :rows="3" />
        <CardSkeleton :rows="3" />
      </div>
      <CardSkeleton :rows="5" />
    </div>

    <Empty
      v-else-if="handle.error.value"
      class="py-10"
      data-testid="users-analytics-error"
    >
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
      </EmptyHeader>
    </Empty>

    <template v-else-if="data">
      <StatCards :items="kpis" />

      <div class="flex flex-col gap-4">
        <ChartCard
          :title="t('usersAnalytics.growthTitle')"
          test-id="users-analytics-growth"
        >
          <BarChart
            :items="growthItems"
            orientation="vertical"
            :series-label="t('usersAnalytics.seriesNewUsers')"
            :value-format="formatQty"
            :min-bar-width="28"
          />
        </ChartCard>

        <ChartCard
          :title="t('usersAnalytics.activityTitle')"
          test-id="users-analytics-activity"
        >
          <TrendChart
            :points="[]"
            view="requests"
            granularity="day"
            :series="activitySeries"
            :rows="activityRows"
          />
        </ChartCard>
      </div>

      <!-- 业主令④:三类分布同卡三扇;每扇独立题名,文本换行不截断。
           第三方单位 = 绑定关系数(同一用户可绑多平台);界面不写说明小字。 -->
      <ChartCard
        :title="t('usersAnalytics.distributionTitle')"
        test-id="users-analytics-distribution"
        content-class="flex flex-col gap-6"
      >
        <div class="grid gap-6 @3xl/main:grid-cols-3">
          <section
            class="flex min-w-0 flex-col gap-3"
            data-testid="users-analytics-email"
          >
            <h3 class="text-sm font-medium">
              {{ t('usersAnalytics.emailTitle') }}
            </h3>
            <div class="min-w-0">
              <PieChart
                :items="emailSlices"
                :value-format="formatQty"
              />
            </div>
          </section>

          <section
            class="flex min-w-0 flex-col gap-3"
            data-testid="users-analytics-provider"
          >
            <h3 class="text-sm font-medium">
              {{ t('usersAnalytics.providerTitle') }}
            </h3>
            <MailDomainPie />
          </section>

          <section
            class="flex min-w-0 flex-col gap-3"
            data-testid="users-analytics-oauth"
          >
            <h3 class="text-sm font-medium">
              {{ t('usersAnalytics.oauthTitle') }}
            </h3>
            <div class="min-w-0">
              <PieChart
                :items="oauthItems"
                :value-format="formatQty"
              />
            </div>
          </section>
        </div>
      </ChartCard>

      <LoadingOverlay :active="handle.loadedOnce.value && handle.loading.value" />
    </template>
  </div>
</template>
