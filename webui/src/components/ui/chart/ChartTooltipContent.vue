<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import type { ChartConfig } from '.'
import { computed } from 'vue'
import { MorphIcon } from 'morphicons/vue'
import { cn } from '@/lib/utils'

const props = withDefaults(defineProps<{
  hideLabel?: boolean
  hideIndicator?: boolean
  indicator?: 'line' | 'dot' | 'dashed'
  nameKey?: string
  labelKey?: string
  labelFormatter?: (d: number | Date) => string
  /** 数值通道格式化(UI_V4 G-V1b):由调用方注入(NU-01 起缺省轨随语种制式,见 lib/number.ts) */
  valueFormatter?: (value: number) => string
  payload?: Record<string, any>
  config?: ChartConfig
  class?: HTMLAttributes['class']
  color?: string
  x?: number | Date
}>(), {
  payload: () => ({}),
  config: () => ({}),
  indicator: 'dot',
})

// TODO: currently we use `createElement` and `render` to render the
// const chartContext = useChart(null)

const payload = computed(() => {
  return Object.entries(props.payload).map(([key, value]) => {
    // const key = `${props.nameKey || item.name || item.dataKey || "value"}`
    const itemConfig = props.config[key]
    const indicatorColor = props.config[key]?.color ?? props.payload.fill

    return { key, value, itemConfig, indicatorColor }
  }).filter(i => i.itemConfig)
})

const nestLabel = computed(() => Object.keys(props.payload).length === 1 && props.indicator !== 'dot')

/**
 * CLARITY D9(V26):基元层禁依赖业务轨格式化模块。
 * 数字制式属调用方语义(千分位 / 百分比 / 缩写各不同),一律经 `valueFormatter` 注入;
 * 缺省只保证「不崩」而不保证「好看」—— 注册表副本可原样重放。
 */
const fmt = (value: number): string =>
  props.valueFormatter ? props.valueFormatter(value) : String(value)

const tooltipLabel = computed(() => {
  if (props.hideLabel)
    return null
  if (props.labelFormatter && props.x !== undefined) {
    return props.labelFormatter(props.x)
  }
  return props.labelKey ? props.config[props.labelKey]?.label || props.payload[props.labelKey] : props.x
})
</script>

<template>
  <div
    :class="cn(
      'border-border/50 bg-background gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs shadow-xl grid min-w-32 items-start',
      props.class,
    )"
  >
    <slot>
      <div v-if="!nestLabel && tooltipLabel" class="font-medium">
        {{ tooltipLabel }}
      </div>
      <div class="grid gap-1.5">
        <div
          v-for="{ value, itemConfig, indicatorColor, key } in payload"
          :key="key"
          :class="
            cn('[&>svg]:text-muted-foreground flex w-full flex-wrap items-stretch gap-2 [&>svg]:h-2.5 [&>svg]:w-2.5',
               indicator === 'dot' && 'items-center')"
        >
          <MorphIcon :icon="itemConfig.icon" reducedMotion="user" v-if="itemConfig?.icon" />
          <template v-else-if="!hideIndicator">
            <div
              :class="cn(
                'shrink-0 rounded-xs border-(--color-border) bg-(--color-bg)',
                {
                  'h-2.5 w-2.5': indicator === 'dot',
                  'w-1': indicator === 'line',
                  'w-0 border-[1.5px] border-dashed bg-transparent':
                    indicator === 'dashed',
                  'my-0.5': nestLabel && indicator === 'dashed',
                },
              )"
              :style="{
                '--color-bg': indicatorColor,
                '--color-border': indicatorColor,
              }"
            />
          </template>

          <div
            :class="cn('flex flex-1 items-center justify-between gap-x-3 min-w-0 leading-none', nestLabel ? 'items-end' : 'items-center')"
          >
            <div class="grid min-w-0 gap-1.5">
              <div v-if="nestLabel" class="break-words font-medium">
                {{ tooltipLabel }}
              </div>
              <span class="break-words text-muted-foreground">
                <!-- 标签缺失/为空时回落**字段键**(稳定可读);绝不回落数值 ——
                     数值当标签会把「模型请求数」读成「请求数→请求数」。 -->
                {{ itemConfig?.label || key }}
              </span>
            </div>
            <!-- HORIZON_V1 D9(TRD-03):`!= null` 判空 —— 0 值照出(缓存命中
                 为 0 的桶是真实信息),仅无流量桶的 null(断线口径)隐藏 -->
            <span
              v-if="value != null"
              class="shrink-0 whitespace-nowrap text-foreground font-mono font-medium tabular-nums"
            >
              {{ fmt(Number(value)) }}
            </span>
          </div>
        </div>
      </div>
    </slot>
  </div>
</template>
