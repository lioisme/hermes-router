<script setup lang="ts">
import HintIcon from '@/components/app/HintIcon.vue'
import { formatUsd } from '@/lib/money'
import KvRow from '@/components/app/KvRow.vue'
import { computed } from 'vue'
import { t } from '@/locales'
import { toneOf } from '@/lib/tone'

const props = withDefaults(defineProps<{
  mode: 'consumer' | 'producer' | 'own'
  /** 原价不可追溯时为 null，不从折后额反推。 */
  primary: number | null
  /** 钱包实际金额，0 是已结算零额，null 是未结算。 */
  secondary: number | null
  layout?: 'cell' | 'kv'
}>(), { layout: 'cell' })

// WO-118 令⑨(业主拍板):金额对每行只呈现两数 —— 消费 = 应付 + 实付,
// 生产 = 应收 + 实收;「应结额/应入账」第三概念呈现退役(DTO/DB 事实字段保留)。
const labels = {
  consumer: { primary: 'billing.payable', secondary: 'billing.charged' },
  producer: { primary: 'billing.receivable', secondary: 'billing.received' },
  // UNQUADPENTIUM_V1 令④⑤:调用模型 = 自有凭证免费直呼(两数恒 0,白色中性)。
  own: { primary: 'billing.payable', secondary: 'billing.charged' },
} as const
// 令⑤费用指标色:消费 = 绿(支出)/ 生产 = 红(收入)/ 调用 = 白(中性;单源 tone.ts)。
const toneClass = computed(() =>
  props.mode === 'producer' ? toneOf('income')
    : props.mode === 'own' ? toneOf('neutral')
      : toneOf('expense'),
)
function price(v: number | null): string {
  return v === null ? t('billing.unknownOriginalPrice') : formatUsd(v)
}
function actual(v: number | null): string {
  return v === null ? t('billing.unsettled') : formatUsd(v)
}
</script>

<template>
  <span class="items-center gap-1" :class="props.layout === 'kv' ? 'flex w-full' : 'inline-flex'">
    <span v-if="props.layout === 'kv'" class="flex min-w-0 flex-1 flex-col tabular-nums">
      <KvRow :label="`${t(labels[props.mode].primary)} (${t('billing.originalPrice')})`">
        <span>
          <span
            v-if="props.primary === null"
            class="text-muted-foreground"
            data-testid="amount-pair-unknown-kv"
          >{{ price(props.primary) }}</span>
          <span v-else>{{ price(props.primary) }}</span>
        </span>
      </KvRow>
      <KvRow :label="t(labels[props.mode].secondary)">
        <span :class="toneClass">{{ actual(props.secondary) }}</span>
      </KvRow>
    </span>
    <span v-else class="block tabular-nums">
      <!-- 格内紧凑形态:格内 = 应付/应收 + 实付/实收(令⑨两数呈现;原价不可知态在浮层可见) -->
      <span class="flex h-5 w-full items-center justify-start gap-1.5 leading-5 whitespace-nowrap">
        <span class="text-muted-foreground text-2xs">{{ t(labels[props.mode].primary) }}</span>
        <span :class="toneClass">{{ price(props.primary) }}</span>
      </span>
      <span class="flex h-5 w-full items-center justify-start gap-1.5 leading-5 whitespace-nowrap">
        <span class="text-muted-foreground text-2xs">{{ t(labels[props.mode].secondary) }}</span>
        <span :class="toneClass">{{ actual(props.secondary) }}</span>
      </span>
    </span>
    <HintIcon
      :label="t('billing.costDetail')"
      size="sm"
      :test-id="`amount-pair-tooltip-${props.mode}`"
    >
      <template #content>
        <div class="flex flex-col gap-1 text-xs">
          <KvRow :label="`${t(labels[props.mode].primary)} (${t('billing.originalPrice')})`">
            <span class="font-mono tabular-nums">
              <span
                v-if="props.primary === null"
                class="text-muted-foreground"
                data-testid="amount-pair-unknown"
              >{{ price(props.primary) }}</span>
              <span v-else>{{ price(props.primary) }}</span>
            </span>
          </KvRow>
          <KvRow :label="t(labels[props.mode].secondary)">
            <span class="font-mono tabular-nums">{{ actual(props.secondary) }}</span>
          </KvRow>
        </div>
      </template>
    </HintIcon>
  </span>
</template>
