<script setup lang="ts">
/**
 * 排行榜卡(TECHNETIUM_V1 D3 立面 + YTTRIUM_V1 D3 重构 + XENON_V1 D1-D3 改造):
 * 一件三用(模型 / 模型厂商 / 客户端)—— 维由 props 声明,三实例单列纵排,
 * 共享页级一次取数(ADR-TK4),**零维切换钮**(VU-01 根治)。
 *
 * 呈现契约(XENON_V1 D1-D3,第四十次业主后令①②⑨):
 *  * **柱区上方零文本**(业主令①「不要在柱状图上方显示模型名称,每个柱状图是
 *    一个整体」)—— THALLIUM D2.1 的恒显段身份胶囊行**已作废**;段身份改由
 *    **悬停 tooltip** 承载(桶时间 = 数据行 label,段名 + 段值 = 逐序列行,
 *    见 `BarChart` 的十字线模板)。无障碍等值轨(sr-only 表)是另一条腿,保留。
 *  * **值轴语义分维**(业主令②⑨,`lib/ranking.ts::rankModeOf` 单源):
 *      - 模型榜 = **绝对量**(纵轴 = Token 数值,展示热门度);值轴域 =
 *        `linearScale(逐桶峰值)`,单位轨 `formatAxisQty`;
 *      - 厂商榜 / 客户端榜 = **逐桶 100% 满高**(每根柱 = 该时段市场份额,
 *        柱柱等高等价、互不影响);值轴域 = `percentScale`。
 *  * **榜头区间全量**(业主令⑨):模型榜右上角展示区间总 Token 用量 ——
 *    服务端直出(`board.total_tokens`,V252),前端零求和。
 *  * 横轴时段柱带 `minBarWidth` = 内容宽随数据增长,横滚宿主 = 图表容器自身。
 *    CERIUM_V1 D1(业主令①「市场观测界面就不符合规范」):地板 36px 曾让 30 天档
 *    (30 桶 × 36 = 1080px)在**桌面内容区(≈992px)也进入横滚** —— 卡内横滑是
 *    窄档的挤压对策(令⑧),不是宽屏的常驻形态。28px 仍是可辨柱宽,四档桶数
 *    (24h=24 / 7d=7 / 30d=30 / 365d=12)在桌面全档归一,窄档照旧由宿主单向滑动。
 *  * 可见名次行退役(业主令⑦,YTTRIUM):等值文本轨改 sr-only 表(V228′)。
 */
import { computed } from 'vue'
import BarChart from '@/components/app/BarChart.vue'
import ChartCard from '@/components/app/ChartCard.vue'
import BrandIcon from '@/components/app/BrandIcon.vue'
import AppTooltip from '@/components/app/AppTooltip.vue'
import { boardParts, boardScaleFor, hasTailOf, othersLabelOf, rankRowsWithTail, rankIconKeyOf, REST_KEY, seriesColorsOf } from '@/lib/domain/ranking'
import { formatNumber } from '@/lib/money'
import { formatAxisQty } from '@/lib/number'
import { formatPercent } from '@/lib/format'
import { t } from '@/locales'
import type { AnalyticsRankBoard, AnalyticsGranularity, AnalyticsRankMetric } from '@/api'

const props = defineProps<{
  board: AnalyticsRankBoard
  gran: AnalyticsGranularity
  metric: AnalyticsRankMetric
}>()

/** 维 → 卡题键(rank 维是唯一分支键) */
const TITLE_KEY = {
  model: 'ranking.byModel',
  model_vendor: 'ranking.byModelVendor',
  client: 'ranking.byClient',
} as const

const drawn = computed(() => boardParts(props.board, props.gran, props.metric))
/** sr 等值轨 = 名次行 + 末段行(图面段数 == 行数,V333;末段文案与柱段同源) */
const ranks = computed(() => rankRowsWithTail(props.board, othersLabelOf()))
const hasData = computed(() => ranks.value.length > 0)

/**
 * 逐段色板(OPAL_V1 D9 单源 `lib/ranking.ts::seriesColorsOf`):模型/厂商维 =
 * 厂商色(`brandAssetColor(vendor_key) ?? deriveColorOf(vendor_key)`,色随**键**
 * 不随排序位,刷新/切档不变色;禁回落取模色板);客户端维 = 白名单登记色(D11 起)
 * ?? 派生色;哨兵键与「其余」段 = 中性(--muted)。柱色与 tooltip 色点同吃本表。
 */
const seriesColors = computed<string[]>(() => seriesColorsOf(props.board))

/**
 * 序列名(与 `seriesColors` 逐位对齐):前五段 = 服务端权威名,末位 = **唯一尾段**
 * (「其它」,文案单源 `othersLabelOf`)—— 它就是 tooltip 的**段身份唯一出口**
 * (业主令①),缺它则末段在十字线里无名(且因 `ChartTooltipContent` 按 config 键过滤
 * 而整行消失)。NICKEL_V1 D2:旧「其余」+ 哨兵投影三名并存的形态整链退役。
 * COBALT_V1 D2:`rest` 无量则不追加尾段(段数 < 6,禁空「其它」段)。
 */
const seriesNames = computed<string[]>(() => {
  const names = [...drawn.value.seriesNames]
  if (hasTailOf(props.board)) names.push(othersLabelOf())
  return names
})

/**
 * COBALT_V1 D5(第四十九次业主后令⑤):**段图标实际渲染** —— 图标键解析单源
 * `rankIconKeyOf`(客户端同名键恒等回落,`Application` 类显式归侧),在此**可见面**
 * 消费(禁 sr-only 独享,臂 CT-05a)。图标置于**图下方**且**纯图标**(名走 tooltip)
 * —— 不违反 XENON D1「柱区上方零段名文本」。仅渲染池内命中的品牌(未命中 = 不渲染)。
 */
const legendItems = computed(() =>
  props.board.rank
    .map((r, i) => ({
      key: r.key ?? r.name ?? '',
      label: seriesNames.value[i] ?? '',
      icon: rankIconKeyOf(props.board.dim, r.key, r.icon_key),
    }))
    .filter((x): x is { key: string, label: string, icon: string } => Boolean(x.icon)),
)

/** 值轨:绝对量档走轴单位轨(不缩写到丢失量级),份额档走百分比 */
const valueFormat = computed<(v: number) => string>(() =>
  (drawn.value.mode === 'absolute' ? (v: number) => formatAxisQty(v) : (v: number) => formatPercent(v / 100, 0)),
)

/** 值轴域:维语义单源(V251;禁无参调用 —— 三榜同域正是本令拆掉的病灶) */
const scale = computed(() => boardScaleFor(props.board.dim, drawn.value.rows))

/**
 * SILICON_V1 D3/V275:零量桶标记**只对份额维**下发 —— 份额维的柱必须恒满高,
 * 零量桶画中性满高轨(「无数据」≠「份额 0」);绝对量维的 0 高柱是**正确读数**
 * (模型榜看热门度规模,0 高就是 0),故不传。
 */
const emptyFlags = computed(() => (drawn.value.mode === 'share' ? drawn.value.empties : undefined))

/** sr 等值文本轨列头(V228′;名称列带哨兵投影 = rankRows.label) */
const srRows = computed(() => ranks.value)
</script>

<template>
  <ChartCard
    :title="t(TITLE_KEY[board.dim])"
    content-class="flex flex-col gap-3"
    test-id="ranking-board"
    :data-ranking-dim="board.dim"
  >
    <!-- PLUMBUM_V1 D11(第七十一次业主令⑨ / 审计 PB-38):「总 Token 用量」原住
         本榜卡头右上角,现移入「统计口径」卡(RankingsPage 的控制卡)——口径读数
         与口径控件同址,少一处「同一份数出现在两处」的漂移面。 -->
    <template v-if="hasData">
      <div class="h-64">
        <BarChart
          :series="drawn.rows"
          :series-label="seriesNames"
          :series-colors="seriesColors"
          orientation="vertical"
          :scale="scale"
          :min-bar-width="28"
          :value-format="valueFormat"
          :empty="emptyFlags"
          :metric="metric"
          :granularity="gran"
          highlight
          data-testid="ranking-chart"
        />
      </div>
      <!-- COBALT_V1 D5:段图标可见面(纯图标 + tooltip 名;位于图下方,非柱区上方) -->
      <div
        v-if="legendItems.length"
        class="flex flex-wrap items-center gap-2"
        data-testid="ranking-icon-legend"
      >
        <AppTooltip v-for="it in legendItems" :key="it.key" :label="it.label">
          <BrandIcon :icon-key="it.icon" :label="it.label" size="size-4" :warn-on-miss="false" />
        </AppTooltip>
      </div>
      <!-- DUBNIUM_V1 D7(令⑨):可见名次纯文字行退役 —— 三榜「仅保留图表和图标」;
           NOBELIUM D6 移动端读数语义由图内 tooltip + sr-only 等值表承载(读屏全量可达)。 -->
      <!-- V228′:等值文本轨 = sr-only 表(可见名次行经业主令⑦退役;
           rank = 服务端序,禁重排;双口径数值随行,读屏逐格可达) -->
      <table class="sr-only" data-testid="ranking-sr-table">
        <caption>{{ t(TITLE_KEY[board.dim]) }} · {{ t('ranking.srCaption') }}</caption>
        <thead>
          <tr>
            <th scope="col">{{ t('ranking.srRank') }}</th>
            <th scope="col">{{ t('ranking.srName') }}</th>
            <th scope="col">{{ t('ranking.srCalls') }}</th>
            <th scope="col">{{ t('ranking.srTokens') }}</th>
            <th scope="col">{{ t('ranking.srShare') }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="(r, i) in srRows"
            :key="r.key"
            :data-testid="`ranking-rank-${i + 1}`"
            :data-ranking-tail="r.key === REST_KEY ? '1' : undefined"
          >
            <td>{{ i + 1 }}</td>
            <td>{{ r.label }}</td>
            <td>{{ formatNumber(r.calls) }}</td>
            <td>{{ formatNumber(r.tokens) }}</td>
            <td>{{ formatPercent(r.share) }}</td>
          </tr>
        </tbody>
      </table>
    </template>
    <p v-else class="text-xs text-muted-foreground">{{ t('ranking.empty') }}</p>
  </ChartCard>
</template>
