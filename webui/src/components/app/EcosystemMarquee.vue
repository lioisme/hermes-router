<script setup lang="ts">
/**
 * 生态流动墙(XENON_V1 D5,第四十次业主后令③⑤;`/rankings` 页尾;
 * NEODYMIUM_V1 N-03 正名 → SILICON_V1 D6a 再正名:内容 = lobe **全池素材**
 * (Provider/Model/Application 三类),故与图鉴页同源同名为「生态」
 * (`EcosystemMarquee` / 卡题「生态」/ 路由 `/ecosystem`);「模型厂商」一词自此
 * **只指归因维** `model_vendor`(一名一义,`docs/TERMS.md` §18 同律):
 * 两轨反向流动 —— 第一排向左、第二排向右,内容 = lobe 全量池的
 * **彩色图标**。
 *
 * 现态与在册改判(必需读):
 *  * **素材轨彩色 + mono 随主题**(业主令③ + CERIUM_V1 D15/令⑰改判):tile 引用
 *    主 sprite 的 `#{key}` —— color 档键(226 枚)= 上游品牌色素材(硬编码 fill);
 *    mono 档**恒随主题前景**(currentColor,禁再吃品牌主色 —— 深色品牌色在暗档
 *    不可见,业主点名「单色纯黑在夜间模式下影响观看」)。旧形态走 `t:`/`b:` 单色
 *    字标变体 ⇒ 48 枚取材轨**整体退役**(`components/app/brand-variants.svg`
 *    物理删除;变体全量轨归图鉴页懒载)。
 *  * **零底衬**(业主令⑤):tile 无边框、无背景 —— 旧形态给每个官方标套一枚
 *    圆角卡底(半透明底 + 描边)= 「给官方标加卡片」的二次加工;mono 档的
 *    白底 chip 同源退役(BrandIcon,V253)。
 *
 * 取材:哨兵键排除(「其它/未知」不是品牌,V247)+ **等距跨池抽样**(stride =
 * ⌊池/24⌋,第二轨偏移半个 stride)—— 确定性、跨字母表铺开、零人工挑选;
 * 全量 340 枚的完整目录(带名称/分类/官网)归图鉴页,墙只是装饰面。
 *
 * 动画:**TERBIUM_V1 D6(第六十三次业主令⑰)** —— 业主点名「禁止手写手搓,必须
 * 使用成熟的开源方案」:自研 CSS 关键帧动画整链退役,换 **`vue3-marquee@4.2.2`**
 * (Vue 3 官方生态、零依赖;内部复制两份内容 + 自身回绕闭环,`clone` 保证无缝;
 * `direction` 表达流向 —— normal = 向左 / reverse = 向右,两轨反向由 prop 声明,
 * 零手写动画)(ADR-TB-1)。`prefers-reduced-motion: reduce` 由全站兜底
 * (index.css AC-02)压制为静态;`aria-hidden` 装饰语义保持。
 *
 * 可达性:动效内容 = 装饰性(真实数据在三榜),整体 `aria-hidden`;
 * `overflow-hidden` 由组件自带(horizontal 档)⇒ 页级零横滚纪律(HZ-01)不破。
 */
import { computed, ref } from 'vue'
import { Vue3Marquee } from 'vue3-marquee'
// UNTRIHEXIUM_V1 令⑦:常驻双排 CSS 动画的合成器占用治理 —— 悬停暂停 +
// prefers-reduced-motion 停摆 + 离屏 IntersectionObserver 停摆。
import { useIntersectionObserver, usePreferredReducedMotion } from '@vueuse/core'
import { BRAND_ASSETS } from '@/lib/brandAssets.gen'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { t } from '@/locales'

/** 哨兵键(V247):「其它/未知」不是品牌,不入墙 */
const SENTINELS = new Set(['other', 'unknown'])

/**
 * 池内可上墙键集(PROMETHIUM_V1 D4 业主第五十五次令⑧「完全重构」建立;
 * **THULIUM_V1 D10 第六十七次业主令⑥改判**):旧形态**仅 color 档**上墙
 * (彩墙取品牌色连贯)⇒ 与本令「徽标统一白色和黑色」冲突,改判为**全键上墙 +
 * mono 符号渲染** —— color 键引 `#{k}-mono`(sprite 产线增发),mono 键引
 * `#{k}`;统一 currentColor ⇒ 亮档黑 / 暗档白,彩墙改黑白墙,档位混排断层
 * (PROMETHIUM 期根因)随「全部同档」自然消解。排序稳定 ⇒ 取材确定性不变。
 */
const WALL_KEYS = Object.keys(BRAND_ASSETS)
  // UNHEXTRIUM W2(令②):装饰墙与图鉴同池 —— 仅 lobe AI 项目,排除 dashboard
  // 通用键与无项目元数据的派生/空壳键。
  .filter((k) => {
    const a = BRAND_ASSETS[k]
    return !!a && !SENTINELS.has(k) && a.channel === 'lobe' && a.title !== null
  })
  .sort((a, b) => a.localeCompare(b))

const TRACK_N = 24
const STRIDE = Math.max(1, Math.floor(WALL_KEYS.length / TRACK_N))

interface Tile {
  key: string
}

/** 等距抽样:第 `offset` 枚起每 stride 取一,取满 count 枚(跨池铺开,零挑选) */
function trackItems(offset: number, count: number): Tile[] {
  const out: Tile[] = []
  for (let i = 0; out.length < count && i < WALL_KEYS.length; i++) {
    const key = WALL_KEYS[(offset + i * STRIDE) % WALL_KEYS.length]
    if (!key || out.some(x => x.key === key)) continue
    // THULIUM_V1 D10(令⑥):黑白墙 —— 全部键走 mono 符号(currentColor 随主题)。
    // CERIUM_V1 D15「不支持彩色的图标就必须跟随主题着色」判据随本令覆盖到全池:
    // 旧 color 档素材自带品牌色(禁再上色)的豁免面,由图鉴/黑白化令整体收束。
    out.push({ key })
  }
  return out
}

/** **YTTERBIUM_V1 D1(业主令①,2026-10-14)改判**:符号引用 = **彩色优先** ——
 *  color 键直引主干 `#{key}`(上游品牌原色);mono 键走自身 `#{key}`(其素材即
 *  currentColor ⇒ 亮档黑 / 暗档白)。旧 THULIUM_V1 D10(令⑥「徽标统一白色和
 *  黑色」)的 mono 平行符号引用链路随令①「本身是彩色的就用彩色」整体退役。 */
function monoHref(key: string): string {
  return `#${key}`
}

/** 两轨错位取材(同一池,第二轨偏移半个 stride ⇒ 相邻两排少重复);各一份(无缝由组件 clone) */
const top = computed(() => trackItems(0, TRACK_N))
const bottom = computed(() => trackItems(Math.floor(STRIDE / 2), TRACK_N))

/** TERBIUM D6(令⑰):两轨差速(48s/60s 沿用既有节奏,规则化 = 基准 × 轨序因子) */
const BASE_DURATION = 48
const topDuration = BASE_DURATION
const bottomDuration = Math.round(BASE_DURATION * 1.25)

/** 令⑦:离屏/减动效 ⇒ `pause`(vue3-marquee 外控位;悬停暂停 = pause-on-hover) */
const wall = ref<HTMLElement | null>(null)
const inView = ref(true)
useIntersectionObserver(wall, ([entry]) => { inView.value = entry?.isIntersecting ?? true }, { threshold: 0 })
const reducedMotion = usePreferredReducedMotion()
const paused = computed(() => reducedMotion.value === 'reduce' || !inView.value)
</script>

<template>
  <Card data-testid="vendor-marquee">
    <CardHeader>
      <CardTitle>{{ t('ranking.marqueeTitle') }}</CardTitle>
    </CardHeader>
    <CardContent class="flex flex-col gap-3">
      <!-- 动效内容 = 装饰性(真实数据在三榜);整体对读屏隐藏(AC-02 同律) -->
      <!-- `data-marquee-wall` = 登记锚:本墙内容**故意**宽于视口(无缝滚动的前提),
           由组件自带 overflow-hidden 裁掉 ⇒ 页级零横滚(HZ-01)不受影响。
           m01 的越界扫描按此锚豁免(与图表的 `data-hscroll` 同族但不同形:
           它不产生滚动条,故不挂 data-hscroll)。 -->
      <div
        ref="wall"
        aria-hidden="true"
        data-marquee-wall
        class="flex flex-col gap-2"
      >
        <!-- TERBIUM D6(令⑰):vue3-marquee 换源 —— direction normal = 向左 / reverse = 向右;
             clone 由组件内部完成(无缝回绕闭环,零手写关键帧动画、零复制两份结构)。
             间距内化到 tile(px-2)而非 gap,回绕闭合由组件 clone 语义保证。 -->
        <Vue3Marquee
          :duration="topDuration"
          direction="normal"
          :clone="true"
          :pause="paused"
          :pause-on-hover="true"
          class="w-full"
        >
          <span
            v-for="it in top"
            :key="it.key"
            class="flex size-12 shrink-0 items-center justify-center px-2"
            data-marquee-tile
          >
            <!-- TOPAZ_V1 D14 / V314:品牌资产通道(lobe sprite,`<use>`);白名单机检锚 -->
            <svg class="size-full" data-brand-asset>
              <use :href="monoHref(it.key)" />
            </svg>
          </span>
        </Vue3Marquee>
        <Vue3Marquee
          :duration="bottomDuration"
          direction="reverse"
          :clone="true"
          :pause="paused"
          :pause-on-hover="true"
          class="w-full"
        >
          <span
            v-for="it in bottom"
            :key="it.key"
            class="flex size-12 shrink-0 items-center justify-center px-2"
            data-marquee-tile
          >
            <!-- TOPAZ_V1 D14 / V314:品牌资产通道(lobe sprite,`<use>`);白名单机检锚 -->
            <svg class="size-full" data-brand-asset>
              <use :href="monoHref(it.key)" />
            </svg>
          </span>
        </Vue3Marquee>
      </div>
    </CardContent>
  </Card>
</template>

<style scoped>
/*
 * TERBIUM_V1 D6(令⑰):自研 CSS 跑马灯(手写关键帧动画 / 合成层 / 百分比回绕)
 * 整链退役 —— 动画、无缝回绕与方向由 `vue3-marquee` 组件内部承担(ADR-TB-1)。
 * 本块仅保留装饰面约束:组件根自带 overflow-hidden(页级零横滚 HZ-01),
 * tile 恒宽(size-12 + px-2)保证两份克隆内容宽度恒等(无缝闭合前提)。
 */
</style>
