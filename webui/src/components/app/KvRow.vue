<script setup lang="ts">
/**
 * 「标签 + 值」行**唯一**载体(LUMEN_V1 D8;业主要求⑦ = 不变量 V28)。
 *
 * 存在理由是一条 CSS 事实,不是风格偏好:flex 子项缺省 `min-width: auto` 且**可收缩**,
 * 所以旧形态(版面各页手写 `flex items-center justify-between` + 裸 span)下,
 * 一个长值(19 字 `formatDateTime`、IPv6)会把标签挤到**按字换行 = 竖排** ——
 * 业主点名的「最近登录键名被压成纵向展示」正是这一条。
 * 本件把两轨约束固化:标签轨永不收缩、永不换行;值轨独占剩余宽并可省略(`min-w-0`)。
 * 结构单源而非逐处补 class 的理由:全仓该手写行 26+ 处,逐处补则第 27 处必然再漏
 * (同仓同教训:`sm:grid-cols-2` 手抄、`err.message` 直吐、列档 `w`/`cls` 分裂)。
 *
 * 值的省略形态随 V25:不可预测长值放 `TruncatedText`(真截断才挂提示);
 * 可预测值(时间/金额/整数)直接全值直出,禁挂省略件。
 *
 * **LUTETIUM_V2 D7(业主第六十九次令⑪,2026-10-15)**:纵向轴由 `baseline` 改
 * **`center`** —— 令⑪ 的「重力居中」是**纵向** middle(旧 YTTERBIUM 令⑧ 曾把
 * 「重力居中」读成横向居中;两根轴分工 = 纵向 `center`,横向仍「键左值右」:
 * 键轨 `shrink-0`,值轨 `flex-1` + 右贴)。`baseline` 在混排(文本 + 图标/徽标)
 * 下会让两轨的墨迹错位,`center` 是审计 LU-30 的整改方向。
 *
 * **NEPTUNIUM_V1 D4(第七十四次业主令⑤,2026-10-17)**：本件是「键左值右」契约的
 * **第二（也是唯一另一）载体** —— 第一载体 = `StackTable` 卡片档的伪元素键轨 + 生长臂。
 * 二者承担同一语义、都不可翻向（`StackTable` 的 `kvSide` 逃逸位已物理退役）：
 *   * 表格卡片档：宿主格的 `::before` 是键（左贴），值轨右贴（`StackTable` 的样式块）；
 *   * 本件：自带名的两轨 —— `kv-label` 左 + `kv-value` 右；**非表格语境**（详情弹层 /
 *     设置卡）同样走这里 ⇒ 令⑤ 的「一处实现处处生效」在表格宿主之外也成立。
 * 表格**宽档**下本件的值轨由 `StackTable` 的 `>=46rem` 块改回左贴（列头已命名，
 * 值推到格右缘 = 让内容离开它的标签）——这是**分域**而非第二份侧向：
 * 卡片档 = 键左值右；表格档 = 全部左贴（R6 通则）。两档各自单一来源。
 */
const props = defineProps<{
  /** 键名(一律调用方给 i18n 键的译文,禁字面量) */
  label: string
}>()
</script>

<template>
  <div data-slot="kv-row" class="flex items-center gap-4">
    <span class="kv-label shrink-0 whitespace-nowrap text-muted-foreground">{{ props.label }}</span>
    <span class="kv-value flex min-w-0 flex-1 items-center justify-end gap-2">
      <slot />
    </span>
  </div>
</template>
