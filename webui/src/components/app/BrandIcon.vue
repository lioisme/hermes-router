<script setup lang="ts">
/**
 * 品牌图标单源组件(HORIZON D6 立面 → **YTTRIUM_V1 D4.3/V238 范式迁移**;
 * XENON_V1 D6/V253 底衬清算)。
 *
 * 范式 = **内联 SVG**:`<use href="#{key}">` 引用构建期注入 index.html 的 sprite
 * (scripts/webui_sprite.mjs 产出 + vite inlineBrandSprite 注入;外部引用 `<use>`
 * 在现代 Chromium 全灭 —— 两轮实证在册,同文档引用恒活,零运行时请求)。
 * 旧 `<img>` + 站点图标无条件兜底 + 远程 icon_url 三形态全部退役:
 *  * **兜底政策(ACTINIUM_V1 D8 改判,第八十八次业主令②)**:
 *    - `fallback="project"` = 未命中落**本项目图标**(`APP_LOGO_URL`,`<img>`)——
 *      **提供商驱动维与模型维同档**(业主原话「lobe 图标库中没有图标的提供商驱动
 *      和模型一样使用本项目的图标(非网站图标)」);
 *    - `fallback="none"`(OAuth 平台 / 客户端识别,缺省)未命中 = **不渲染** ——
 *      禁他牌顶替、禁首字母方块(ICO-01)。
 *    - 退役值 `"site"`:语义曾被读成「网站图标」,实为本站图标 ⇒ 正名,禁回潮。
 *  * **未命中判定 = 键不在 `POOL_KEYS`**(构建期派生;零网络探测零 DOM 测量)。
 *  * **零二次加工(V253,业主第四十次后令⑤)**:所有档位底衬**恒透明** —— 禁背景
 *    卡片、禁圆形底衬。在册改判:MOLYBDENUM D23 的「mono 档 = 白底衬 chip」作废,
 *    该底衬是 `<img>` 时代的遗产(旧形态 mono 资产经 `<img>` 恒渲染黑墨、不随主题,
 *    故需浅底衬保对比);V238 转内联 `<use>` 后 mono 资产 `fill="currentColor"`
 *    **随主题文字色**,对比职责已由主题系统承担,底衬只剩视觉噪音(暗档 = 白卡)。
 *  * `<use>` 无 @error 可言 ⇒ 不存在「碎图标」形态:命中即渲染,未命中即分支,
 *    判定与渲染同源(旧 `<img>` 的 @error → fallback → broken 三态机整链拆除)。
 */
import { computed, watchEffect } from 'vue'
import { APP_LOGO_URL, poolHit } from '@/lib/brandIcons'

const props = withDefaults(defineProps<{
  /** 声明图标键(manifest icon_key / OAuth icon_key;空 = 回落实体键) */
  iconKey?: string | null
  /** 实体 id(次级解析键:oauth = provider id;厂商域不传) */
  entityKey?: string | null
  /** 无障碍标注(相邻已有实体文本时可留空 = 装饰性) */
  label?: string
  /** 尺寸类(默认 size-5;Tailwind 尺寸 token) */
  size?: string
  /**
   * 缺图是否算缺陷。声明面驱动的域(厂商 manifest / OAuth `icon_key`)= true:
   * 声明了键而池内无文件 = 待修的缺口。模型家族域 = false:键由名字首 token
   * **派生**,长尾模型名不可能全在池里,未命中是常态而非缺陷。
   */
  warnOnMiss?: boolean
  /**
   * 未命中兜底政策(ACTINIUM_V1 D8):`project` = 本项目图标(驱动维 + 模型维);
   * `none` = 不渲染(缺省;OAuth 平台 / 客户端识别)。
   */
  fallback?: 'project' | 'none'
}>(), {
  iconKey: undefined,
  entityKey: undefined,
  label: '',
  size: 'size-5',
  warnOnMiss: true,
  fallback: 'none',
})

const hit = computed(() => poolHit(props.iconKey, props.entityKey))

// HORIZON D6.1 禁缺图静默:有声明键而池内无同名文件 → DEV 告警。
// 修复序 = ① 改声明面的 icon_key 对上池键 → ② 升级 Lobe 基线并重产 sprite;
// **禁**往池里手放第三来源素材(lock.json 对账钉死,放进来即红)。
if (import.meta.env.DEV) {
  watchEffect(() => {
    if (!hit.value && props.warnOnMiss && (props.iconKey || props.entityKey)) {
      console.warn(
        `[brandIcons] 池内无此键: iconKey=${props.iconKey ?? ''} entityKey=${props.entityKey ?? ''}(改声明键或重产 sprite;兜底不是修复)`,
      )
    }
  })
}
</script>

<template>
  <!-- V253:容器零装饰 —— 无底衬、无边框、无圆角(V253 禁二次加工)。
       XENON_V1 D12 a11y 修正:可访问名**只挂渲染出的图形**(svg 带 role=img);
       旧形态把 `aria-label` 挂在无 role 的 `<span>` 上 —— 命中时 svg 的 role 掩盖了
       它,未命中时 span 裸挂 aria-label ⇒ axe `aria-prohibited-attr`(serious)。
       未命中 = 不渲染图形 = 也不该有可访问名,身份由相邻实体文本承担(V238 同律)。 -->
  <span
    class="inline-flex shrink-0 items-center justify-center"
    :class="props.size"
  >
    <!-- TOPAZ_V1 D14(令⑩ / V314):本 `<svg>` 属**品牌资产通道**(lobe sprite,`<use :href>`),
         非语义图标集 ⇒ 不属「仅 morphicons」约束面(OPAL Q2 carve-out)。`data-brand-asset`
         是白名单机检锚(审计 TZ-24b 计其数)。 -->
    <svg
      v-if="hit"
      class="size-full"
      :role="props.label ? 'img' : undefined"
      :aria-label="props.label || undefined"
      :aria-hidden="props.label ? undefined : 'true'"
      data-brand-asset
      data-brand-icon
      :data-brand-mono="hit.variant === 'mono'"
    >
      <use :href="`#${hit.key}`" />
    </svg>
    <!-- ACTINIUM_V1 D8 兜底:驱动维与模型维统一落**本项目图标**;其余不渲染 -->
    <img
      v-else-if="props.fallback === 'project'"
      :src="APP_LOGO_URL"
      alt=""
      data-brand-fallback="project"
      aria-hidden="true"
      class="size-full object-contain"
    />
  </span>
</template>

