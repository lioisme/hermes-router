<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'
import { NumberField, NumberFieldContent, NumberFieldDecrement, NumberFieldIncrement, NumberFieldInput } from '@/components/ui/number-field'

/**
 * STACK_V1 FM-10:数值输入的唯一载体 = 官方 `ui/number-field` 组合(原生 number 输入归一于此)。
 *
 * 两处默认值必须全站一致,否则同格在甲页显示 0.0001、在乙页显示 0:
 *  ① `maximumFractionDigits` —— reka 缺省吃 `@internationalized/number` 的 3 位,
 *     而平台模型三价是 USD/1M 的 4 位小数(`step="0.0001"`)⇒ 失焦即成 `0` = 静默数据损坏;
 *  ② `stepSnapping:false` —— 缺省会把值改写到 step 最近倍数(0.00015 → 0.0002),
 *     服务端只校验「非负有限」⇒ 禁静默改数;`useGrouping:false` 防逗号进值轨。
 *
 * 值轨 = `number | undefined`(空输入即 undefined),故「逐键 looseToNumber ⇒ 文本缓冲」
 * 这条补丁链一并消失。
 */
const NUMBER_FORMAT: Intl.NumberFormatOptions = { useGrouping: false, maximumFractionDigits: 20 }

defineOptions({ inheritAttrs: false })

const props = withDefaults(defineProps<{
  /** 步进按钮(±);缺省隐藏 —— 多数数值格是「金额/限额」而非「调节量」 */
  readonly stepButtons?: boolean
  readonly min?: number
  readonly max?: number
  readonly step?: number
  readonly disabled?: boolean
  /** 外层(NumberField 根)版式 = 布局位;与 `PasswordInput` 的 `class`/`input-class` 两轨同形 */
  readonly class?: HTMLAttributes['class']
  readonly inputClass?: HTMLAttributes['class']
}>(), { stepButtons: false })

const model = defineModel<number | undefined>()
</script>

<template>
  <NumberField
    v-model="model"
    :class="cn('w-full', props.class)"
    :min="props.min"
    :max="props.max"
    :step="props.step"
    :disabled="props.disabled"
    :format-options="NUMBER_FORMAT"
    :step-snapping="false"
  >
    <NumberFieldContent>
      <NumberFieldDecrement v-if="props.stepButtons" />
      <!-- id/aria-*/其余属性一律落进**真 input**:label 的 `for` 指向 NumberField 的 div 根必然悬空。 -->
      <NumberFieldInput
        :class="props.inputClass"
        v-bind="$attrs"
      />
      <NumberFieldIncrement v-if="props.stepButtons" />
    </NumberFieldContent>
  </NumberField>
</template>
