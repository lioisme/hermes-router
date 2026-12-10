<script setup lang="ts">
/**
 * 只读代码值载体(MOLYBDENUM_V1 D5/D8;销 A-17/A-23 → XENON_V1 D11 增 `lg` 档)。
 *
 * 复制 affordance **不在本件** —— 需要复制的整值走 `CopyableValue`(组内复制钮,
 * 单源 `CopyButton`,V106/V107 的单复制点纪律不破)。本件服务的场景 = 「可读身份值」
 * (邀请码、设备码):用户手抄/对照,复制按钮另有唯一去处。
 *
 * 三档(XENON_V1 D11,第四十次业主后令⑦「邀请码的位置和设计太丑」):
 *  * `sm` = 行内身份值(缺省);`md` = 设备码档(更大字号,跨屏扫读);
 *  * **`lg` = 身份主体档**:整块独立成行的大号等宽 + 宽字距 + 可选全选,
 *    **不截断**(身份值被截 = 身份丢失;长码靠断字规则换行,`break-words` 保证
 *    永不出横向溢出)。截断律(V25/V124)的适用范围到 `sm`/`md` 为止 —— 这两档
 *    仍是「格内长值」,`lg` 是「这一屏的主角」。
 *
 * 旧形态 = 两处各写一份 `bg-muted rounded-md px-3 py-1 font-mono …`(邀请页码芯片
 * 与提供商编辑页设备码),样式散写、字号两档各一 ⇒ 单源收编。
 */
import TruncatedText from './TruncatedText.vue'

type CodeTextSize = 'sm' | 'md' | 'lg'

const props = withDefaults(defineProps<{
  value: string
  size?: CodeTextSize
  testId?: string
}>(), {
  size: 'sm',
  testId: undefined,
})

/** 档 → 容器 class(单源;禁调用点各写一份) */
const SIZE_CLASS: Record<CodeTextSize, string> = {
  sm: 'px-3 py-1 text-sm',
  md: 'px-3 py-1 text-base font-semibold',
  lg: 'block w-fit max-w-full px-4 py-2 text-2xl font-semibold tracking-widest',
}
</script>

<template>
  <code
    class="bg-muted rounded-md font-mono"
    :class="SIZE_CLASS[props.size]"
    :data-testid="props.testId"
  >
    <!-- sm/md:格内长值 ⇒ 单行截断 + 真截断才挂提示(V25 同径) -->
    <TruncatedText
      v-if="props.size !== 'lg'"
      class="block min-w-0 truncate"
      :text="props.value"
    />
    <!-- lg:身份主体 ⇒ 不截断;断字规则兜底长码(组间连字符即天然断点) -->
    <span v-else class="block break-words select-all">{{ props.value }}</span>
  </code>
</template>
