<script setup lang="ts">
/**
 * 指标口径提示(UNQUADUNIUM_V1 令②③):全站唯一「可聚焦提示图标」工厂。
 *
 * 三条硬事实:
 *  1. 触发器是**可聚焦 span**,不是 button —— `AppTooltip` 对可动作元素(button/
 *     role=button)在触屏上只执行动作、不开浮层;提示图标没有动作,必须能轻点开。
 *  2. 鼠标点击无按钮态/选中框:span 不吃 Button cva 的 `aria-expanded:bg-muted`
 *     与 3px 焦点环;键盘 `focus-visible` 才给 1px 细环。
 *  3. 颜色走 `text-muted-foreground`(明暗自适应),悬停提亮 —— 禁写死浅/深色。
 *
 * 复杂浮层内容用 `content` 插槽;纯文本只给 `label` 即可。
 */
import { computed } from 'vue'
import { Info } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import AppTooltip from './AppTooltip.vue'

const props = withDefaults(defineProps<{
  /** 无障碍名 + 默认浮层文本;数组 = 一行一个值(业主令⑪:禁 `·` 单行拼接) */
  label: string | string[]
  /** sm = 表格紧凑格(12px);md = 卡片标题行(16px,与 StatCards 同档) */
  size?: 'sm' | 'md'
  testId?: string
}>(), {
  size: 'md',
  testId: undefined,
})

const ariaLabel = computed(() => Array.isArray(props.label) ? props.label.join('；') : props.label)
</script>

<template>
  <AppTooltip :label="ariaLabel">
    <span
      role="img"
      :aria-label="ariaLabel"
      :data-testid="props.testId"
      tabindex="0"
      class="inline-flex shrink-0 cursor-help items-center justify-center rounded-full text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-1 focus-visible:ring-ring"
    >
      <slot>
        <MorphIcon
          :icon="Info"
          reducedMotion="user"
          :class="props.size === 'sm' ? 'size-3' : 'size-4'"
        />
      </slot>
    </span>
    <template #content>
      <slot name="content">
        <div
          v-if="Array.isArray(props.label)"
          class="flex flex-col gap-1"
        >
          <span
            v-for="line in props.label"
            :key="line"
          >{{ line }}</span>
        </div>
        <template v-else>{{ props.label }}</template>
      </slot>
    </template>
  </AppTooltip>
</template>
