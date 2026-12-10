<script setup lang="ts">
/**
 * Token 用量紧凑单元格(HORIZON_V1 D10 建立;OBSIDIAN_V2 D3/D9 净化;
 * RUBIDIUM_V1 D4/V362 双行制;**CERIUM_V1 D2 重设计**,第五十三次业主令②)。
 *
 * 单元格**双行恒显**:行 1 = 输入 + 输出(计量主面),行 2 = 缓存;
 * 两行**左对齐**(EUROPIUM_V1 D4,第六十一次业主令⑤);缓存为 0 也照显(`0`)——
 * 缺值不塌行(令②「必须双行显示数据」)。
 * 悬停/轻点仍展开四项精确值(含全部/未缓存)。
 *
 * **CERIUM_V1 D2(业主令②「Token 用量要求不要再写『输入、输出、缓存』等,
 * 而是用合适的、贴切的图标来表示」)**:格内文字标签整链退役,改挂语义图标 ——
 * 输入 = `ArrowDown`(进入)、输出 = `ArrowUp`(产出)、
 * 缓存 = `DatabaseZap`(缓存命中即读库)。图标 = `MorphIcon` 全站范式
 * (reducedMotion 恒 user);语义由 sr-only 文案 + 悬停浮层承载(图标是视觉
 * 紧凑化,不删可访问名 —— V83 同律)。四行的标签与取值器仍直接吃
 * `lib/trend.ts::TOKEN_SERIES`(与折线 Tooltip、图例同一份定义)。
 *
 * **TERBIUM_V1 D1(第六十三次业主令①「账单列表 Token 的输入是不包含缓存的」)**:
 * 行 1 输入值由 `props.prompt`(全量输入,含缓存命中)改判为
 * `uncachedInput(prompt, cached)`(= prompt − cached,钳非负;口径单源
 * `lib/trend.ts::uncachedInput`,与弹窗/折线的 `uncached_input` 同值)——
 * 旧形态 sr-only 文案已是 `seriesUncachedInput` 而值轨却是全量 prompt =
 * 同一指标两个值(V21 违例);现文案与值同源。
 */
import { ArrowDown, ArrowUp, DatabaseZap } from 'lucide'
import { formatNumber } from '@/lib/money'
import { formatQty } from '@/lib/number'
import { t } from '@/locales'
import HintIcon from '@/components/app/HintIcon.vue'
import KvRow from '@/components/app/KvRow.vue'
import MetricTwoLine, { type MetricTwoLineItem } from '@/components/app/MetricTwoLine.vue'
import { TOKEN_SERIES, type TokenPoint, uncachedInput } from '@/lib/domain/trend'

const props = defineProps<{
  total: number
  prompt: number
  completion: number
  cached: number
}>()

/** 与折线同源:四项由 TOKEN_SERIES 的取值器派生(含 uncached = prompt − cached 口径) */
const point = (): TokenPoint => ({
  total_tokens: props.total,
  prompt_tokens: props.prompt,
  completion_tokens: props.completion,
  cached_tokens: props.cached,
})
/** TERBIUM D1:输入轨 = 未命中缓存的输入(prompt − cached;弹窗/折线同值) */
const uncached = (): number => uncachedInput(point())
/** CURIUM_V1 D3:双行骨架收敛到 MetricTwoLine 单源;本件只声明内容。
 *  计数面值保持原纯文本形(valueClass 置空 = 不吃等宽默认)。 */
const primary = (): MetricTwoLineItem[] => [
  { icon: ArrowDown, srOnly: t('usageKpi.seriesUncachedInput'), value: formatQty(uncached()), testid: 'token-input-arrow', valueClass: '' },
  { icon: ArrowUp, srOnly: t('usageKpi.seriesOutput'), value: formatQty(props.completion), testid: 'token-output-arrow', valueClass: '' },
]
const secondary = (): MetricTwoLineItem[] => [
  { icon: DatabaseZap, srOnly: t('usageKpi.seriesCached'), value: formatQty(props.cached), valueClass: '' },
]
</script>

<template>
  <span class="inline-flex items-center gap-1">
    <!-- 双行:行 1 = 输入/输出(语义图标,零文字标签),行 2 = 缓存。
         PROMETHIUM_V1 D1:行盒锁死 + 数字不换行,避免基线取图标空盒顶行。
         EUROPIUM_V1 D3/D4:行 2 **恒显**(去条件渲染)。
         LUTETIUM_V2 D7:两行主轴**左贴**(三格度量一致的起始锚;纵向堆叠取中)。
         CURIUM_V1 D3(第九十三次业主令②):骨架收敛 MetricTwoLine 单源 ——
         行盒/字号/锚向只在骨架处声明一次,本件零行盒样式(防三面漂移)。
         ⚠ 注释内**禁出现**被扫的行盒类名字面量(旧 ERBIUM 期
         「注释与被扫串同词自红」教训);描述用自然语言。 -->
    <MetricTwoLine
      :primary="primary()"
      :secondary="secondary()"
    />
    <!-- 15D D15:Tooltip 只由右侧独立信息图标触发;悬停/点数字不再弹浮层。
         UNQUADUNIUM_V1 令②:触发器收口 HintIcon(可聚焦 span,鼠标点击无焦点框;
         触屏可轻点开;颜色明暗自适应)。 -->
    <HintIcon
      :label="t('usageKpi.tokenDetail')"
      size="sm"
      test-id="token-tooltip-trigger"
    >
      <template #content>
        <div class="flex flex-col gap-1 text-xs">
          <KvRow
            v-for="s in TOKEN_SERIES"
            :key="s.key"
            :label="t(s.label)"
          >
            <span class="font-mono tabular-nums">{{ formatNumber(s.value(point())) }}</span>
          </KvRow>
        </div>
      </template>
    </HintIcon>
  </span>
</template>
