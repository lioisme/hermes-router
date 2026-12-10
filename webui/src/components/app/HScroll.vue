<script setup lang="ts">
/**
 * 横向滚动宿主唯一实现(SILICON_V1 D10.4;不变量 V277 附例)。
 *
 * 存在理由(业主要求⑪「组件工厂化,禁任何孤儿实现」):同一职责此前在
 * `BarChart` / `TrendChart` / `ActivityHeatmap` **三处各写一遍**
 * (`w-full overflow-x-auto` + `data-hscroll` 锚 + `overscroll-behavior-x`),
 * 于是「横滚条出现是否改变容器高度」这类几何纪律没有任何单一声明位。
 *
 * 契约:
 *  * `data-hscroll` 锚**只由本件写**(m01 页级零横滚门禁按此锚豁免内容件);
 *    `active=false` 时不挂锚(内容当前无横向溢出 = 不该被豁免);
 *  * `scrollbar-gutter: stable` —— 横滚条出现/消失不得改变本宿主高度
 *    (不变量 V276 几何稳定律;旧形态切档引起整页位移的成因);
 *  * `overscroll-behavior-x: contain` —— 滑表/滑图不得把整页带走
 *    (HORIZON D3;`index.css` 的 `[data-hscroll]` 规则是 backstop,本件是声明位)。
 */
import { cn } from '@/lib/utils'

const props = withDefaults(defineProps<{
  /** 是否登记为横滚宿主(缺省 true);false = 当前无横向溢出,不挂豁免锚 */
  active?: boolean
  class?: string
}>(), { active: true, class: undefined })
</script>

<template>
  <div
    :class="cn('hscroll-host w-full overflow-x-auto', props.class)"
    :data-hscroll="props.active ? '' : undefined"
  >
    <slot />
  </div>
</template>

<style scoped>
/* 未分层(v4 分层序 utilities > 无层作者样式,写进 @layer 会被类名同等特异度压掉):
   V51-UNLAYERED 同律。 */
.hscroll-host {
  scrollbar-gutter: stable;
  overscroll-behavior-x: contain;
}
</style>
