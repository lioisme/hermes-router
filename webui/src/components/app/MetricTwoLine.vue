<script setup lang="ts">
/**
 * 双行度量骨架单源(CURIUM_V1 D3;第九十三次业主令②)。
 *
 * 账单 Token 指标自 RUBIDIUM 双行制确立的语法:「行 1 = 主度量、行 2 = 次度量」,
 * 两行恒显、行高锁死、左贴(三格度量一致的起始锚纪律,LUTETIUM_V2 D7)。
 * 本件把该骨架从三个各写一份的单元格(TokenUsageCell / LatencyCell / PriceCell)
 * 收敛为**唯一声明位** —— 行盒、字号、锚向只在此处出现一次,消费面只声明内容。
 *
 * 条目契约 `{ icon?, srOnly?, label?, value, testid?, valueClass? }`:
 *  - `icon` + `srOnly`:语义图标形态(账单 Token 面;可访问名由 sr-only 承载,
 *    图标是视觉紧凑化不删可访问名,V83 同律);
 *  - `label`:文字标签形态(价格/延迟面;主行显式次级小号,次行继承行色);
 *  - `testid`:icon 在场时钉在图标上(运行期 e2e 锚),否则钉在值上;
 *  - `value`:缺省等宽数字(金额/单价面);纯计数面传空串覆承容器 tabular。
 *
 * ⚠ 注释内**禁出现**行盒类名字面量(仓内「注释与被扫串同词自红」教训);
 * 行高契约以本模板为准,此处以文字描述:主行盒高 20px 行高 20px、次行盒高 16px
 * 行高 16px 次级色小号。
 */
import { ArrowDown, ArrowUp, DatabaseBackup, DatabaseZap } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import type { IconInput } from 'morphicons/vue'

/** BERKELIUM_V1 D6(令⑤):价格语义图标单源 —— 数据件只声明语义(`iconKind`),
 *  字形与渲染器(`MorphIcon` + lucide 数据包)只住骨架,消费面零 lucide 直引。 */
export type MetricIconKind = 'input' | 'output' | 'cache' | 'cacheWrite'
const ICON_OF: Record<MetricIconKind, IconInput> = {
  input: ArrowDown,
  output: ArrowUp,
  cache: DatabaseZap,
  cacheWrite: DatabaseBackup,
}

export interface MetricTwoLineItem {
  icon?: IconInput
  /** 语义图标(与 `icon` 二选一;优先 `icon`) */
  iconKind?: MetricIconKind
  srOnly?: string
  label?: string
  /** FLEROVIUM_V1 D6(令⑥):原价(划线);仅倍率 ≠1 时传入 */
  original?: string
  originalUnknown?: boolean
  value: string
  testid?: string
  valueClass?: string
}

function iconOf(item: MetricTwoLineItem): IconInput | undefined {
  return item.icon ?? (item.iconKind ? ICON_OF[item.iconKind] : undefined)
}

defineProps<{ primary: MetricTwoLineItem[], secondary: MetricTwoLineItem[] }>()
</script>

<template>
  <span class="inline-flex min-w-0 flex-col items-center tabular-nums">
    <span class="flex h-5 w-full items-center justify-start gap-1.5 whitespace-nowrap leading-5">
      <template
        v-for="(item, i) in primary"
        :key="`p-${i}`"
      >
        <MorphIcon
          v-if="iconOf(item)"
          :icon="iconOf(item)!"
          reducedMotion="user"
          class="size-3 shrink-0 text-muted-foreground"
          :data-testid="item.testid"
          aria-hidden="true"
        />
        <span
          v-if="item.srOnly"
          class="sr-only"
        >{{ item.srOnly }}</span>
        <span
          v-if="item.label"
          class="text-2xs text-muted-foreground"
        >{{ item.label }}</span>
        <span
          v-if="item.original"
          class="font-mono text-muted-foreground text-2xs"
          :class="item.originalUnknown ? '' : 'line-through'"
          data-testid="metric-original-price"
        >{{ item.original }}</span>
        <span
          :class="item.valueClass ?? 'font-mono tabular-nums'"
          :data-testid="iconOf(item) ? undefined : item.testid"
        >{{ item.value }}</span>
      </template>
    </span>
    <span
      class="flex h-4 w-full items-center justify-start gap-1.5 whitespace-nowrap leading-4 text-2xs text-muted-foreground"
    >
      <template
        v-for="(item, i) in secondary"
        :key="`s-${i}`"
      >
        <MorphIcon
          v-if="iconOf(item)"
          :icon="iconOf(item)!"
          reducedMotion="user"
          class="size-3 shrink-0"
          :data-testid="item.testid"
          aria-hidden="true"
        />
        <span
          v-if="item.srOnly"
          class="sr-only"
        >{{ item.srOnly }}</span>
        <span v-if="item.label">{{ item.label }}</span>
        <span
          v-if="item.original"
          class="font-mono text-2xs"
          :class="item.originalUnknown ? '' : 'line-through'"
          data-testid="metric-original-price"
        >{{ item.original }}</span>
        <span
          :class="item.valueClass ?? 'font-mono tabular-nums'"
          :data-testid="iconOf(item) ? undefined : item.testid"
        >{{ item.value }}</span>
      </template>
    </span>
  </span>
</template>
