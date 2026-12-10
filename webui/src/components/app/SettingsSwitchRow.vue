<script setup lang="ts">
/**
 * 开关行(PALLADIUM_V1 D5 · V80「一卡一骨架」)。
 *
 * 设置面的开关历史上长在**两种**形态上:四组 `divide-y` 裸行(手搓 `flex justify-between`
 * + 两行文本)与两组 `rounded-lg border p-3` 盒装行。同一件事两种载体 = 业主点名的「乱」。
 * 现统一走官方 `Field orientation="horizontal"`(RHODIUM_V1 D14 已在 OAuth 平台编辑页确立的同族形),
 * 本件只是它的**行级封装**:左键右控、描述可省、无障碍名与标签同源。
 *
 * 分隔线交给**容器**(`divide-y`)而不是每行自描边框 —— 每行自己写 `border-b` 会长出不一致的
 * 首末行补偿(`first:pt-0 last:pb-0`),那正是旧形态的复杂度来源。
 */
import { cn } from '@/lib/utils'
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Switch } from '@/components/ui/switch'

const props = withDefaults(defineProps<{
  /** 行身份(同时作为开关的无障碍名 ⇒ 一键一槽位,V83) */
  label: string
  description?: string
  checked: boolean
  disabled?: boolean
  /** 与外部控件 id 对应(label/for 配对;键盘可达与点标签即切) */
  forId?: string
  class?: string
}>(), {
  description: undefined,
  disabled: false,
  forId: undefined,
  class: undefined,
})

const emit = defineEmits<{ 'update:checked': [boolean] }>()
</script>

<template>
  <!-- CERIUM_V1 D3(业主令③「身份与安全板块,板块名和其他组件是横向排列的,
       导致在移动端等场景文本严重错位」):恒 `horizontal` 在窄档把长标签/两行描述
       与开关挤进同一行 ⇒ 描述竖排错位。官方 `responsive` 档的断点单位是
       `@md/field-group` **named container**,而本件的宿主是 `SWITCH_GROUP`
       (`divide-y` 裸行组,无 FieldGroup 容器)⇒ 该档在主要消费面恒纵排(桌面回退)。
       故走官方 `form-row` 同律的视口断点(DESIGN.md:319 在册先例:弹层/裸容器
       无 @container 祖先时必须用视口断点):`flex-col sm:flex-row` —— 窄档纵排
       修复错位,`sm` 起恢复官方横排几何。 -->
  <Field
    orientation="responsive"
    :class="cn('switch-row flex-col sm:flex-row sm:items-center py-3', props.class)"
  >
    <div class="flex min-w-0 flex-1 flex-col gap-1">
      <FieldLabel :for="props.forId">{{ props.label }}</FieldLabel>
      <FieldDescription v-if="props.description">
        {{ props.description }}
      </FieldDescription>
    </div>
    <Switch
      :id="props.forId"
      :model-value="props.checked"
      :disabled="props.disabled"
      :aria-label="props.label"
      @update:model-value="emit('update:checked', $event)"
    />
  </Field>
</template>
