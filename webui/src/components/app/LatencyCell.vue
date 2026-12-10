<script setup lang="ts">
/**
 * 延迟单元格(OSMIUM_V1 D10 三名三值;RUBIDIUM_V1 D4/V363 双行;
 * **CERIUM_V1 D2 重设计**,第五十三次业主令②「延迟参数要求重做,目前的竖线太丑
 * 且错位和文本重叠了」;**TERBIUM_V1 D1 再改判**,第六十三次业主令⑤)。
 *
 * 单元格**双行恒显**:行 1 = 首字(`ttft_ms`,用户感知主面),行 2 = 耗时
 * (`duration_ms`);两行**左贴**(EUROPIUM_V1 D3/D4 的「左对齐」→ YTTERBIUM_V1
 * D8 令⑧ 改判居中 → **LUTETIUM_V2 D7 令⑪ 改判回左贴**,2026-10-15:列档摘居中
 * 令牌,格内主轴同批左贴,两处不同向即「td 左贴、格内仍居中」)——
 * 耗时缺失照显占位 `—`,缺值不塌行;**上游段**(`latency_ms`)退居浮层 —— 三名三值契约不变(V21)。
 *
 * **TERBIUM_V1 D1(业主令⑤)改判**:①行 1 前置「首字」文字标签(与行 2「耗时」对称,
 * 全列仅费用/延迟两指标带标注);②前置**双段竖线** —— 上半段 = 首字色档、下半段 =
 * 耗时色档,**两段各自独立定档**(`lib/status.ts::ttftTone`/`durationTone`,不复用
 * 回退逻辑),「颜色标准不同」= 首字吃 ttft 阈值(<1s 绿/<3s 黄)、耗时吃 duration 阈值
 * (<5s 绿/<15s 黄),两段可同色可异色;任一段缺值该段不显,两者皆缺整条不渲染。
 * 竖线 = 装饰性指示,语义由 sr-only + 浮层承担。浮层内不写机制旁白。NULL → —(BIL-01)。
 * 宿主与触屏开合归 AppTooltip(要求⑪)。
 */
import { computed } from 'vue'
import { formatLatency } from '@/lib/format'
import { durationTone, ttftTone } from '@/lib/status'
import { t } from '@/locales'
import AppTooltip from '@/components/app/AppTooltip.vue'
import KvRow from '@/components/app/KvRow.vue'
import MetricTwoLine, { type MetricTwoLineItem } from '@/components/app/MetricTwoLine.vue'

const props = defineProps<{
  /** 上游延迟(ms);NULL = 未采集 */
  latency: number | null
  /** 首 Token 延迟(ms);省略 = 该表无 TTFT 维度(如非流式台账) */
  ttft?: number | null
  /** 端到端耗时(ms);省略 = 该轨未下发(迁移 041 前的存量行为 null) */
  duration?: number | null
}>()

const rows = [
  { label: () => t('metrics.latency'), value: () => props.latency },
  { label: () => t('billing.columnTtft'), value: () => props.ttft },
  { label: () => t('metrics.duration'), value: () => props.duration },
]

/** 双段独立定档(TERBIUM D1):上段 = 首字色、下段 = 耗时色;缺值段不显 */
const ttft = computed(() => ttftTone(props.ttft))
const duration = computed(() => durationTone(props.duration))

const toneClassOf = (tone: ReturnType<typeof ttftTone>): string => {
  switch (tone) {
    // FRANCIUM_V1 D1(令③):快绿 / 慢红;黄档仍是「可接受」状态,不参与方向双极。
    case 'success': return 'bg-latency-fast'
    case 'warning': return 'bg-warning'
    case 'destructive': return 'bg-latency-slow'
    default: return 'bg-transparent'
  }
}
const ttftToneClass = computed(() => toneClassOf(ttft.value))
const durationToneClass = computed(() => toneClassOf(duration.value))

/** CURIUM_V1 D3:双行骨架收敛 MetricTwoLine 单源;本件只声明内容(纯计数,不吃等宽默认) */
const metricPrimary = computed<MetricTwoLineItem[]>(() => [
  { label: t('billing.columnTtft'), value: formatLatency(props.ttft), valueClass: '' },
])
const metricSecondary = computed<MetricTwoLineItem[]>(() => [
  { label: t('metrics.duration'), value: formatLatency(props.duration), valueClass: '' },
])
</script>

<template>
  <AppTooltip content-class="min-w-40 p-2">
    <!-- 双行:行 1 = 首字(前置文字标签 + 双段竖线上段),行 2 = 耗时(下段)。
         触发器吃满单元格(`block`);竖线是装饰性指示,语义由 sr-only + 浮层承担。 -->
    <!-- PROMETHIUM_V1 D1(令①):行高锁死(`h-5 leading-5`/`h-4 leading-4`),
         与数字同 `items-center` 对齐 —— `items-baseline` 在圆点(空文字盒)
         上取基线漂移 = 延迟行「文本重叠」的同类根因(TokenUsageCell 同批修)。 -->
    <!-- PROMETHIUM_V1 D11(令⑯):触发器收窄为行内数字串(具体文本锚,禁整格盲区) -->
    <!-- LUTETIUM_V2 D7(业主第六十九次令⑪,2026-10-15):格内**值左贴** ——
         列档(`COL.metric`)已摘居中令牌,但格内两行是 flex 纵向堆叠、自管横向轴
         (父级 text-align 管不到 flex 子项的主轴)⇒ 本件两行主轴与列档同向取左
         (与 TokenUsageCell / CostCell 同判据 = 三格度量一致的起始锚)。
         外层 `items-start` 是**装饰竖线**的纵向对齐(竖线贴行首上缘,不是文本方向),
         保留;竖线语义仍由 sr-only + 浮层承担(V21 不变)。
         ⚠ 注释内禁出现被 `metrics.spec` 扫的类名字面量(同词自红教训)。 -->
    <span class="inline-flex min-w-0 items-start gap-1.5 tabular-nums">
      <!-- TERBIUM D1:双段竖线(h-9 = 两行合计 36px;`flex-1` 平分;缺值段不显,整条缺 = 不渲染) -->
      <span
        v-if="ttft || duration"
        aria-hidden="true"
        class="mt-1.5 flex h-9 w-1 shrink-0 flex-col overflow-hidden rounded-full"
      >
        <span
          v-if="ttft"
          class="flex-1"
          :class="ttftToneClass"
        />
        <span
          v-if="duration"
          class="flex-1"
          :class="durationToneClass"
        />
      </span>
      <!-- CURIUM_V1 D3:两行骨架 = MetricTwoLine 单源(行盒/字号/左贴只在骨架声明) -->
      <MetricTwoLine
        :primary="metricPrimary"
        :secondary="metricSecondary"
      />
    </span>
    <template #content>
      <div class="flex flex-col gap-1 text-xs">
        <KvRow
          v-for="r in rows"
          :key="r.label()"
          v-show="r.value() !== undefined"
          :label="r.label()"
        >
          <span class="font-mono tabular-nums">
            {{ formatLatency(r.value()) }}
          </span>
        </KvRow>
      </div>
    </template>
  </AppTooltip>
</template>
