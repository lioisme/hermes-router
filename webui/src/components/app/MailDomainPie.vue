<script setup lang="ts">
/**
 * 邮箱域名/提供商分布扇形(纯图件,无卡壳)。
 *
 * 由 `MailDomainDistributionCard` 与用户分析页「分布」板块共用:
 * 数据单源 = `GET /admin/mail/email-domain-stats`;识别语义 = `email_domain_rules`
 * 按 priority 现场匹配,未命中归「其他」。
 *
 * 四相位归本件;卡题/卡壳归调用方。
 */
import { computed } from 'vue'
import { Mail, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { mailApi } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { MAIL_DOMAIN_STATS_QUERY_KEY } from '@/lib/query'
import { t } from '@/locales'
import { formatNumber } from '@/lib/money'
import { PieChart } from '@/lib/components'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'

const props = withDefaults(defineProps<{
  /** 图下显示总数(邮件中心卡沿用;分析页三扇并排时隐藏) */
  showTotal?: boolean
}>(), { showTotal: false })

// T6:共享键(分析面板 setup 预取)⇒ 与主分析请求并行;缓存内命中即零骨架。
const stats = useAsyncData(
  signal => mailApi.emailDomainStats(signal),
  { arrayKey: 'domains', queryKey: MAIL_DOMAIN_STATS_QUERY_KEY, staleTime: 60_000, gcTime: 300_000 },
)

const total = computed(() => stats.data.value?.total ?? 0)

function providerLabel(row: { label?: string }): string {
  return row.label?.trim() || t('mailHub.domainProviderOther')
}

const slices = computed(() => {
  const rows = (stats.data.value?.providers ?? []).map(p => ({
    label: providerLabel(p),
    value: p.count,
  }))
  // MAGNESIUM_V1 D5:未绑定邮箱也作为一类进图(分母 = 全量用户)。
  const noEmail = stats.data.value?.no_email ?? 0
  if (noEmail > 0) rows.push({ label: t('users.emailUnbound'), value: noEmail })
  return rows
})
</script>

<template>
  <div class="flex min-w-0 flex-col gap-4">
    <div
      v-if="stats.phase.value === 'loading'"
      class="flex flex-col gap-3"
    >
      <Skeleton class="h-64" />
    </div>
    <Empty
      v-else-if="stats.error.value"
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
      v-else-if="total === 0 || slices.length === 0"
      class="py-10"
    >
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="Mail" reducedMotion="user" />
        </EmptyMedia>
        <EmptyTitle>{{ t('mailHub.domainDistEmpty') }}</EmptyTitle>
      </EmptyHeader>
    </Empty>
    <template v-else>
      <div class="min-w-0">
        <PieChart
          :items="slices"
          :value-format="formatNumber"
          data-testid="mail-domain-distribution-chart"
        />
      </div>
      <p
        v-if="props.showTotal"
        class="text-sm text-muted-foreground"
      >
        {{ t('mailHub.domainDistTotal') }}: <span class="font-semibold tabular-nums text-foreground">{{ formatNumber(total) }}</span>
      </p>
    </template>
  </div>
</template>
