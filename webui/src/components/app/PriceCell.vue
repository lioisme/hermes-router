<script setup lang="ts">
/**
 * 价格单元格(AMERICIUM_V1 D4 建立;CURIUM_V1 D3 第九十三次业主令②改判;
 * **BERKELIUM_V1 D6 第九十四次业主令⑤图标化**)。
 *
 * 改判链:URANIUM D5「三价纵向 KvRow」→ AMERICIUM D4「三价横排」→
 * CURIUM 令②「账单 Token 指标同款双行制」→ **本令「价格禁文字标注,用图标」**:
 * 行 1 = 输入 + 输出,行 2 = 缓存(可选缓存写价)—— 与账单 Token 指标
 * **同一份图标集与双行骨架**(度量单源 MetricTwoLine):输入 `ArrowDown`、
 * 输出 `ArrowUp`、缓存 `DatabaseZap`、缓存写 `DatabaseBackup`;视觉标签退场,
 * 可访问名由 sr-only 承载全称(`virtualModels.column*Price` 五语在册,禁第二套称呼),
 * 悬停浮层保留全称 KvRow —— 信息零损失。
 *
 *  - 模式 = 独立列(`PricingModeBadge`),本件不再渲染模式徽标;
 *  - per_request = 单值;free = 「免费」;
 *  - 完整模式名/提示与全价仍在浮层(读屏与悬停可得)。
 */
import { computed } from 'vue'
import { t, type MessageKey } from '@/locales'
import { formatUsd } from '@/lib/money'
import AppTooltip from '@/components/app/AppTooltip.vue'
import KvRow from '@/components/app/KvRow.vue'
import MetricTwoLine, { type MetricTwoLineItem } from '@/components/app/MetricTwoLine.vue'

const props = defineProps<{
  input: number
  output: number
  cache: number
  /** URANIUM D5:缓存写价(USD/1M;094 落库;缺省 0 = 未单独配置) */
  cacheWrite?: number
  /** FLEROVIUM_V1 D6(令⑥):原价(划线);缺省/与有效价相等 = 不划线 */
  baseInput?: number | null
  baseOutput?: number | null
  baseCache?: number | null
  baseCacheWrite?: number | null
  /** 15D D02:计价模式;per_request = 主显按次单价 */
  mode?: 'per_token' | 'per_request'
  /** 15D D02:按次单价(per_request 主显值) */
  perRequest?: number
  /** 按次原价(FLEROVIUM D6) */
  basePerRequest?: number | null
  /** ROENTGENIUM TG07:档位 prop 退役 —— 本件只渲染入参价格;目录出参已是
   *  有效售价(基准 × 倍率),free 档倍率 0 自然显示 $0.00,档位语境归徽标列 */
}>()

/** 原价与有效价不同才划线;相同 = 无折扣,不造重复噪声 */
function original(base: number | null | undefined, value: number): string | undefined {
  if (base === null) return t('billing.unknownOriginalPrice')
  return base !== undefined && base !== value ? formatUsd(base) : undefined
}

const isPerRequest = computed(() => props.mode === 'per_request')
const modeFull = computed(() =>
  t(isPerRequest.value ? 'virtualModels.pricingMode_per_request' : 'virtualModels.pricingMode_per_token'),
)
/** 缓存写价显示口径:未配置(0)或与命中价同值 ⇒ 不造第二档噪声 */
const showCacheWrite = computed(
  () => !isPerRequest.value && ((props.cacheWrite ?? 0) > 0 || (props.baseCacheWrite ?? 0) > 0) && ((props.cacheWrite ?? 0) !== props.cache || props.baseCacheWrite !== props.baseCache),
)
/** 全价浮层条目(与主显同源;含缓存写) */
const rows = () =>
  ([
    { label: 'virtualModels.columnInputPrice', value: props.input, base: props.baseInput },
    { label: 'virtualModels.columnOutputPrice', value: props.output, base: props.baseOutput },
    { label: 'virtualModels.columnCachePrice', value: props.cache, base: props.baseCache },
    ...(showCacheWrite.value
      ? [{ label: 'virtualModels.columnCacheWritePrice', value: props.cacheWrite ?? 0, base: props.baseCacheWrite }]
      : []),
  ] as const)
/** 双行主显:行 1 = 输入(↓) + 输出(↑);全称走 sr-only,浮层另有 KvRow 全称。
 *  字形由 MetricTwoLine 的 `iconKind` 单源供给(消费面零 lucide 直引)。 */
const primary = computed<MetricTwoLineItem[]>(() => [
  {
    iconKind: 'input',
    srOnly: t('virtualModels.columnInputPrice'),
    original: original(props.baseInput, props.input),
    originalUnknown: props.baseInput === null,
    value: formatUsd(props.input),
    testid: 'price-cell-input',
  },
  {
    iconKind: 'output',
    srOnly: t('virtualModels.columnOutputPrice'),
    original: original(props.baseOutput, props.output),
    originalUnknown: props.baseOutput === null,
    value: formatUsd(props.output),
    testid: 'price-cell-output',
  },
])
/** 双行次显:行 2 = 缓存(读库图标) (+ 缓存写,独立配置且异值时) */
const secondary = computed<MetricTwoLineItem[]>(() => [
  {
    iconKind: 'cache',
    srOnly: t('virtualModels.columnCachePrice'),
    original: original(props.baseCache, props.cache),
    originalUnknown: props.baseCache === null,
    value: formatUsd(props.cache),
    testid: 'price-cell-cache',
  },
  ...(showCacheWrite.value
    ? [{
        iconKind: 'cacheWrite' as const,
        srOnly: t('virtualModels.columnCacheWritePrice'),
        original: original(props.baseCacheWrite, props.cacheWrite ?? 0),
        originalUnknown: props.baseCacheWrite === null,
        value: formatUsd(props.cacheWrite ?? 0),
        testid: 'price-cell-cache-write',
      }]
    : []),
])
</script>

<template>
  <AppTooltip content-class="min-w-36 p-2">
    <!-- per_request:单值(模式在独立列) -->
    <span
      v-if="isPerRequest"
      class="inline-flex items-baseline gap-1"
    >
      <span
        v-if="original(basePerRequest, perRequest ?? 0)"
        class="font-mono text-muted-foreground text-2xs"
        :class="basePerRequest === null ? '' : 'line-through'"
        data-testid="price-cell-per-request-original"
      >{{ original(basePerRequest, perRequest ?? 0) }}</span>
      <span
        class="font-mono tabular-nums"
        data-testid="price-cell-per-request"
      >{{ formatUsd(perRequest ?? 0) }}</span>
      <span class="text-2xs text-muted-foreground">{{ t('virtualModels.pricingModeShortPerRequest') }}</span>
    </span>
    <!-- per_token:双行制(账单 Token 指标同语法;CURIUM 令② 改判) -->
    <MetricTwoLine
      v-else
      :primary="primary"
      :secondary="secondary"
    />
    <template #content>
      <div class="flex flex-col gap-1 text-xs">
        <KvRow :label="t('metrics.billingMode')">
          <span class="font-mono tabular-nums">{{ modeFull }}</span>
        </KvRow>
        <template v-if="isPerRequest">
          <KvRow :label="`${t('virtualModels.fieldPricePerRequest')} · ${t('billing.originalPrice')}`">
            <span class="font-mono tabular-nums">{{ basePerRequest == null ? t('billing.unknownOriginalPrice') : formatUsd(basePerRequest) }}</span>
          </KvRow>
          <KvRow :label="t('billing.effectivePrice')">
            <span class="font-mono tabular-nums">{{ formatUsd(perRequest ?? 0) }}</span>
          </KvRow>
        </template>
        <template v-else>
          <template v-for="r in rows()" :key="r.label">
            <KvRow :label="`${t(r.label as MessageKey)} · ${t('billing.originalPrice')}`">
              <span class="font-mono tabular-nums">{{ r.base == null ? t('billing.unknownOriginalPrice') : formatUsd(r.base) }}</span>
            </KvRow>
            <KvRow :label="t('billing.effectivePrice')">
              <span class="font-mono tabular-nums">{{ formatUsd(r.value) }}</span>
            </KvRow>
          </template>
        </template>
      </div>
    </template>
  </AppTooltip>
</template>
