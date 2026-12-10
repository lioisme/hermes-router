<script setup lang="ts">
/**
 * 排行榜页(TECHNETIUM_V1 D3 立面 + YTTRIUM_V1 D3 重构;第三十七/三十八次业主后令):
 * 独立页 = **全体登录用户**可见的站内使用榜(模型 / 模型厂商 / 客户端)。
 *
 * 页级**一次取数**共享三榜(ADR-TK4:一 HTTP、一处四相位、零 N+1 编排);
 * YTTRIUM_V1 D3(业主令④⑤⑥):
 *  * 时间档 = 今天(近 24h)/ 近 7 天 / 近 30 天 / 近一年;**今天 = hour 粒度**
 *    (24 桶小时柱;旧形 today 落日粒度 = 单柱病灶,R-01);粒度随档自动对齐
 *    (今天 = hour、7/30 天 = 日桶、近一年 = 月桶 —— 桶数有界,移动端横滚不失控);
 *  * 口径档 = 调用量 / Token 用量(服务端 metric 直出,V223 扩面;切换即重取);
 *  * **每行一卡**(业主令⑥:三榜单列纵排,`lg:grid-cols-2` 并排形态退役);
 *  * **全部内容入卡**(业主令④:控制行/四相位全部 Card 化 —— 控制卡内嵌
 *    两枚 ToggleGroup(UsageTrendCard 控制住 CardHeader 的同范式),骨架/错误/
 *    关闸/空态不再裸置页面背景,R-06)。
 * 总闸关(403 `analytics_disabled`)= 中性「未开放」态且零重试钮(运营决定,
 * 重试不可能改变结果;V113 空/错双分同律)。
 */
import { computed, ref, watch } from 'vue'
import { Inbox, Lock, RotateCw } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { gatewayApi } from '@/api'
import type { AnalyticsRankBoard, AnalyticsGranularity, AnalyticsRankMetric } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import AuthShell from '@/components/layout/AuthShell.vue'
import { FilterBar, PageHeader } from '@/lib/components'
import { formatQty } from '@/lib/number'
import { RangeToggle } from '@/lib/components'
import { RankingBoard } from '@/lib/components'
import { EcosystemMarquee } from '@/lib/components'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { CardSkeleton } from '@/lib/components'
import { RANGE_ORDER, calendarRangeYmd, isRollingRange, rollingWindowEpoch, type RangeKey } from '@/lib/ranges'
import { dayEndExclusiveEpoch, dayStartEpoch, usageTzOffset, usageTzTransitions, usageTzTransitionsEpoch } from '@/lib/domain/usage'
import { t, type MessageKey } from '@/locales'

/** 时间档 = 业主点名四档;档位定义与词面单源 `lib/ranges.ts`(SILICON_V1 D4/V274) */
const RANGES = RANGE_ORDER.ranking

/** 口径档(名次/占比分母的服务端口径;原值恒并出,切换只是换尺;
 *  UNBIHEXIUM_V1 D4 令⑤:users = 去重使用人数) */
const METRICS: Array<{ value: AnalyticsRankMetric, label: MessageKey }> = [
  { value: 'calls', label: 'ranking.metricCalls' },
  { value: 'tokens', label: 'ranking.metricTokens' },
  { value: 'users', label: 'ranking.metricUsers' },
]

const range = ref<RangeKey>('30d')
/**
 * 口径档缺省 = Token(XENON_V1 D2,业主第四十次后令②⑨:模型榜纵轴以 Token 数值
 * 展示热门度)。开关保留(YTTRIUM D3 是上期业主令产物,单方删除属越权 ——
 * 见任务书 §9 Q1 裁决)。
 */
const metric = ref<AnalyticsRankMetric>('tokens')

/**
 * 档 → UTC epoch 秒区间(SILICON_V1 D4):
 *  * 「近 24 小时」= **滚动窗**(`now-86400 .. now`,末桶 = 当前小时),不是本地日历日
 *    「今天」—— 旧形态凌晨 1 点只有 1 根柱有数据,业主读作「用量崩了」;
 *  * 7/30 天、近一年 = 自然日窗(本地日历日,日切界由后端按 tz 日程归一)。
 * 时间档与粒度对齐:24h = hour(24 桶)/ 7·30 天 = day / 近一年 = month。
 */
function windowOf(r: RangeKey): { from: number, to: number, transitions: string | undefined } {
  if (isRollingRange(r)) {
    const { from, to } = rollingWindowEpoch()
    return { from, to, transitions: usageTzTransitionsEpoch(from, to) || undefined }
  }
  const ymd = calendarRangeYmd(r)
  if (!ymd) return { from: 0, to: 0, transitions: undefined }
  return {
    from: dayStartEpoch(ymd[0]) ?? 0,
    to: dayEndExclusiveEpoch(ymd[1]) ?? 0,
    transitions: usageTzTransitions(ymd[0], ymd[1]) || undefined,
  }
}

/** 粒度随档对齐:近 24 小时 = 小时柱(24 桶);7/30 天 = 日桶;近一年 = 月桶 */
const granularity = computed<AnalyticsGranularity>(() =>
  range.value === '24h' ? 'hour' : range.value === '365d' ? 'month' : 'day',
)

const handle = useAsyncData(async (signal) => {
  const w = windowOf(range.value)
  return gatewayApi.analyticsRankings(
    {
      granularity: granularity.value,
      metric: metric.value,
      from: w.from,
      to: w.to,
      tz_offset_minutes: usageTzOffset(),
      tz_transitions: w.transitions,
    },
    signal,
  )
})

watch([range, metric], () => {
  void handle.run()
})

const boards = computed<AnalyticsRankBoard[]>(() => handle.data.value?.boards ?? [])

/** 总闸关(`usage_analytics_public` = false ⇒ 403 `analytics_disabled`)是**运营决定**,
 *  不是故障 ⇒ 中性「未开放」态且无重试钮(重试只会再撞同一道闸)。 */
const disabled = computed(() => handle.error.value?.code === 'analytics_disabled')

/** PLUMBUM_V1 D11:统计口径读数 = 模型榜那条服务端直出记录(零前端求和)。 */
const modelBoard = computed(() => boards.value.find(b => b.dim === 'model'))
</script>

<template>
  <AuthShell wide brand-to="/">
  <div class="flex flex-col gap-6">
    <!-- 页头零动作位(NICKEL_V1 D7 / 令⑦「管理界面入口禁入用户领域与公共领域」):
         本页在 `rankings_public=true` 时匿名可达 ⇒ 禁挂管理入口(`NK-07a` 臂禁用户/
         公共域源码出现 `/console` 字面量)。LUTETIUM_V2 D6(令⑩)再收一枚:图鉴番外
         入口(旧 `#actions` 内链)退役 —— 公共入口唯一载体 = Appbar 的 NavigationMenu
         (`lib/publicNav.ts` 单源),页面内不再自挂同目的地入口。 -->
    <PageHeader :title="t('nav.rankings')" />

    <!-- 控制卡(业主令④:内容恒在卡内;UsageTrendCard 同范式 = 控制住 CardHeader)。
         XENON_V1 D4/V250:卡描述(轴语义/悬停读法说明)整条删除 —— 业主第四十次
         后令⑨「不需要显示解释性文本,没有解释的义务」;控件自明,文本不承载信息。 -->
    <Card data-testid="ranking-controls">
      <CardHeader>
        <CardTitle>{{ t('ranking.controlsTitle') }}</CardTitle>
        <!-- DUBNIUM_V1 D7(令⑨):总 Token 读数迁卡头右上角(CardAction 槽;
             testid 恒定,宪审 XN-05 锚零扰动;数值源不变 = 模型榜 total_tokens)。 -->
        <CardAction
          v-if="modelBoard"
          class="text-xs text-muted-foreground tabular-nums"
          data-testid="ranking-controls-total-tokens"
        >
          {{ t('ranking.totalTokens') }}
          <span class="font-medium text-foreground">{{ formatQty(modelBoard.total_tokens) }}</span>
        </CardAction>
      </CardHeader>
      <CardContent>
        <!-- MAGNESIUM_V1 D6:控制行 = FilterBar(筛选行唯一容器;移动档单列满宽) -->
        <FilterBar class="sm:gap-x-6">
          <!-- 时间档 = `RangeToggle` 单源(SILICON_V1 D10.4;旧形态三处各写一份) -->
          <RangeToggle
            v-model="range"
            :ranges="RANGES"
            test-id-prefix="ranking-range"
          />
          <ToggleGroup
            type="single"
            size="sm"
            class="gap-1"
            :model-value="metric"
            @update:model-value="(v) => { if (v) metric = v as AnalyticsRankMetric }"
          >
            <ToggleGroupItem
              v-for="opt in METRICS"
              :key="opt.value"
              :value="opt.value"
              :data-testid="`ranking-metric-${opt.value}`"
              class="px-2.5 py-1 text-xs"
            >
              {{ t(opt.label) }}
            </ToggleGroupItem>
          </ToggleGroup>
        </FilterBar>
      </CardContent>
    </Card>

    <!-- 四相位(V113):骨架 / 错误重试 / 关闸中性态 / 空态 / 就绪三榜 —— 全部单列卡 -->
    <div
      v-if="handle.phase.value === 'loading'"
      class="flex flex-col gap-4"
      data-testid="ranking-loading"
    >
      <CardSkeleton v-for="i in 3" :key="i" block="h-64 w-full" />
    </div>
    <Card v-else-if="handle.phase.value === 'error'">
      <CardContent
        class="flex h-72 flex-col items-center justify-center gap-3"
        :data-testid="disabled ? 'ranking-disabled' : 'ranking-error'"
      >
        <Empty class="h-auto border-none p-0">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <!-- 空态双形态(disabled/error)共用单实例:固定图标经 MorphIcon 渲染(文档 §9.2) -->
              <MorphIcon :icon="disabled ? Lock : RotateCw" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t(disabled ? 'ranking.disabled' : 'ranking.loadFailed') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
      </CardContent>
    </Card>
    <Card v-else-if="boards.every(b => b.rank.length === 0)">
      <CardContent class="flex h-72 items-center justify-center" data-testid="ranking-empty">
        <Empty class="h-auto border-none p-0">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('ranking.empty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
      </CardContent>
    </Card>
    <div v-else class="flex flex-col gap-4" data-testid="ranking-boards">
      <!-- SILICON_V1 D1:首屏卡不加 `cv-auto`(估高与实际不符会在首帧引入跳动);
           第 2 枚起离屏卡跳过渲染(零 JS)。 -->
      <RankingBoard
        v-for="(b, i) in boards"
        :key="b.dim"
        :class="{ 'cv-auto': i > 0 }"
        :board="b"
        :gran="granularity"
        :metric="metric"
      />
      <!-- THALLIUM_V1 D2.2(业主令⑥):页尾厂商徽标流动墙(第一排向左/第二排向右);
           素材 = lobe 徽记/字标变体(池单源),装饰性 aria-hidden,零横滚。
           TOPAZ_V1 D12(令⑳):**禁 `cv-auto`** —— `content-visibility:auto` 令离屏
           子树跳过渲染,重入视口时 CSS 动画可能被暂停/重启 ⇒ 流动中断。流动墙自持
           `contain: content` 已足够隔离(见 EcosystemMarquee),此处零类。 -->
      <EcosystemMarquee />
    </div>
  </div>
  </AuthShell>
</template>
