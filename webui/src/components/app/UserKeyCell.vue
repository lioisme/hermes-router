<script setup lang="ts">
/**
 * 用户身份紧凑单元格(EUROPIUM_V1 D2,第六十一次业主令①/③;
 * **HOLMIUM_V1 D5 改判**,第六十五次业主令⑤)。
 *
 * 格内**双行恒显**:行 1 = 用户名、行 2 = Key 名称;两行**直写值、零前置标签**
 * (业主令⑤「直接写用户名和 Key 名称,不需要『用户名…Key 名称…』」)——
 * 列头已命名(全局用量表头 = 「消费者」),卡片档列名由 `StackTable` 的
 * `data-col-label` 同步机制提供(LUMEN D10 同屏不重复语义维持)。
 * 层级由排版区分:行 1 正文档、行 2 `muted + text-2xs` 弱化,双行可辨。
 * 值为空以 `EMPTY_VALUE` 占位 —— 缺值不塌行(令②「必须双行显示数据」)。
 * 值可能较长(用户名上限 / Key 名称自填)⇒ 走 `TruncatedText`(真截断才挂提示),
 * 禁裸插值无声裁切(V124);列宽由 `COL.name` 档承载。
 */
import { TruncatedText } from '@/lib/components'
import { EMPTY_VALUE } from '@/lib/format'

const props = defineProps<{
  username: string | null
  keyName: string | null
}>()
</script>

<template>
  <span class="flex min-w-0 flex-col items-end gap-0.5">
    <!-- ERBIUM_V1 D1/D9(令①⑤):宽档行列居中裁撤 → 恒左对齐直写双值;
         卡片档键/值侧向由 StackTable 卡片档单源改判(令⑤⑥)承载,本件零随动。 -->
    <!-- **LUTETIUM_V2 D8(业主第六十九次令⑬,2026-10-15)**:两枚值行**各自**
         右贴 —— 旧形态只有外层根(`flex-col`)吃右贴,而行盒是 `w-full` ⇒
         `justify-content`/`align-items` 的方向被整宽子盒吞掉、`TruncatedText`
         被 flex-start 打包在行首(审计 LU-35 实测:用户名墨迹距格右 202.5px)。
         现每行自管行内主轴 = 右贴 ⇒ 值墨迹右缘贴格右缘(AC-15,卡片档)。
         **宽档例外在册**:`@min-stack` 起恢复起始对齐 —— 令⑪ 的「横向左对齐」
         是**全表**通则(宽档有列概念,值右贴会让该列成为全表唯一的右贴列 = 缺陷);
         卡片档无列概念,右贴是令⑬ 指定的层级表达。
         键(卡片档的列名伪元素)仍行首左贴 —— 「键左值右」两轨各在自主轴上。 -->
    <span class="flex h-5 w-full min-w-0 items-center justify-end gap-1.5 leading-5 @min-stack:justify-start">
      <TruncatedText class="min-w-0" :text="props.username || EMPTY_VALUE" />
    </span>
    <span class="flex h-5 w-full min-w-0 items-center justify-end gap-1.5 leading-5 @min-stack:justify-start">
      <TruncatedText
        class="min-w-0 text-muted-foreground text-2xs"
        :text="props.keyName || EMPTY_VALUE"
      />
    </span>
  </span>
</template>
