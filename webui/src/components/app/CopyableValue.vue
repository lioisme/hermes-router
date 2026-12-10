<script setup lang="ts">
/**
 * 「值 + 组内复制」唯一载体(NIOBIUM_V1 D1,第二十二次后令① = 不变量 V118)。
 *
 * 存在理由是一条实测:两处调用点(密钥页接入地址行 / 邀请门户链接行)此前各抄同一串
 * class,把**可换行的长值**装进 `InputGroup` 的 `h-9` 单行控件盒 —— 375px 实测墨迹 100px
 * 对盒 36px,上下各溢出 32px 并被 Card 的 `overflow-hidden` 裁掉 8px(首尾行不可读)。
 * 盒高契约与内容形态冲突 ⇒ 收进本件:盒随墨(`min-h-9 h-auto` + 值轨 `py-0.5`),窄视口把键名抬到
 * 值上方让值轨独占总宽(`@media` 而非 `@container`:本页可能在弹层内渲染,Portal 挂 body
 * 下没有 `@container/main` 祖先 —— 与 LUMEN D6 `form-row` 同一取舍)。
 *
 * 值轨 = **单行截断 + 提示**(CHROMIUM D6,业主 R3:禁字符级硬折)。
 * 复制钮住**组内**(V106)且恰一枚(V107);附加件(如测速槽)走 `trailing` 槽,
 * 由调用方自带 testid,本件不复述业务语义。
 */
import CopyButton from '@/components/app/CopyButton.vue'
import KvRow from '@/components/app/KvRow.vue'
import TruncatedText from '@/components/app/TruncatedText.vue'
import { InputGroup, InputGroupAddon } from '@/components/ui/input-group'

const props = withDefaults(defineProps<{
  /** 完整值(等宽呈现,可换行,永不无声裁切) */
  value: string
  /** 键名译文(一律调用方给 `t()` 结果,禁字面量 —— V28 口径) */
  label: string
  /** 值轨的可访问名键;缺省 = 与键名同词 */
  copyLabelKey?: string
  testId?: string
  valueTestId?: string
  copyTestId?: string
  /**
   * SILICON_V1 D9(业主第四十二次后令⑨「邀请链接标签与链接值不应横排,应纵排」):
   * 形状轴(与尺寸轴正交,符合官方 cva 惯例)。
   *  * `inline`(缺省)= 键左值右(表格化属性行,如密钥页接入地址)—— 现行为,零回归;
   *  * `stacked` = 键名独占一行、值轨占满下一行(邀请页「身份 + 行动」的纵向叙事;
   *    **宽屏也纵排** —— 旧形态只在 `<64rem` 媒体查询里成立,宽屏恒横排 = 业主所见病灶)。
   * 窄档(`<64rem`)两档一律纵排(值轨需整行宽才不被 `truncate` 压死)。
   */
  layout?: 'inline' | 'stacked'
}>(), {
  copyLabelKey: 'common.copy',
  testId: undefined,
  valueTestId: undefined,
  copyTestId: undefined,
  layout: 'inline',
})
</script>

<template>
  <KvRow
    :label="props.label"
    data-copyable-value
    :data-layout="props.layout"
  >
    <InputGroup
      class="min-h-9 h-auto w-full"
      :data-testid="props.testId"
    >
      <!-- CHROMIUM_V1 D6(业主 R3「URL 在输入框中换行显示太丑」):
           值轨从「字符级硬折」改为 **单行截断 + 真截断才挂提示**(V25 同径):
           375px 下 38 字 URL 此前折成 3 行并把输入组撑高;`TruncatedText` 承担
           截断判定与全值提示,复制钮同组 ⇒ 看不全也不影响取值。
           盒高维持 `min-h-9 h-auto`(`h-9` 单行上限与可换行长值冲突 = V118 病灶):
           单行后盒恒 36px,这两枚类不再改变几何,保留是为窄档键上置规则同源。 -->
      <TruncatedText
        class="min-w-0 flex-1 items-baseline justify-start truncate py-0.5 pr-0.5 pl-2.5 font-mono text-foreground"
        :text="props.value"
        :aria-label="props.label"
        :data-testid="props.valueTestId"
      />
      <InputGroupAddon align="inline-end">
        <slot name="trailing" />
        <CopyButton
          :text="props.value"
          :label-key="props.copyLabelKey"
          :data-testid="props.copyTestId"
        />
      </InputGroupAddon>
    </InputGroup>
  </KvRow>
</template>

<style scoped>
/* 未分层是必须的(v4 分层序 utilities > 无层作者样式 ⇒ 写进 `@layer` 被 KvRow 自带的
   纵向轴声明压掉,同 `V51-UNLAYERED` 教训)。 */

/* 纵排档换轴向的同时必须**显式 `stretch`**:KvRow 根自带纵向轴声明(LUTETIUM_V2 D7
   起 = 居中;此前 = 基线),它在**纵排**下按该轴对齐 ⇒ 子项交叉轴尺寸 = fit-content
   ⇒ 值轨/输入组按内容撑开。
   而值轨里的单行 `truncate` 其 min-content = 整行文本宽 ⇒ 360 实测右缘 519px
   (e2e m01 [ii] 抓到)。本规则须留在 Tailwind 分层之外且特异度高于 KvRow 根的行内
   对齐类,否则按内容对齐回来、盒又按内容长;键名仍左贴(缺省 text-align),值轨独占整行宽。 */
[data-copyable-value][data-layout='stacked'] {
  align-items: stretch;
  flex-direction: column;
}

/* 窄档自动降级(D9):两档一律纵排 —— 值轨需整行宽才不被 `truncate` 压死。
   CSS 无「跨 at-rule 共享声明块」机制(不引预处理器),故与上块同两条声明;
   语义不同(上 = 调用方显式选择,本 = 几何所迫),不是同一件事的第二份实现。 */
@media (width < 64rem) {
  [data-copyable-value] {
    align-items: stretch;
    flex-direction: column;
  }
}
</style>
