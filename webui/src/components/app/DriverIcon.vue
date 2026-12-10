<script setup lang="ts">
/**
 * 厂商品牌图标(薄封装 = 单源 `BrandIcon`;XENON_V1 D14 注释对账)。
 * 组件名与对外 props 保持不变(读方零改动);实现 = 内联 SVG sprite(V238;
 * 未命中不渲染、禁站点图标兜底 —— 站点兜底只归模型厂商维),底衬恒透明(V253)。
 * 解析与渲染全部交由 `components/app/BrandIcon.vue`(资产 = 全量 Lobe 池
 * `assets/lobe`,@lobehub/icons-static-svg(MIT),出处台账 lock.json + NOTICE.md)。
 *
 * 在册注释漂移修正:旧注指向的 `BrandImageIcon.vue` 已随 V238 范式迁移物理删除
 * (`<img>` 三态机整链退役),此处改指现役单源。
 */
import { computed } from 'vue'
import BrandIcon from './BrandIcon.vue'
import { resolveBrandAssetKey } from '@/lib/brandSides'

const props = withDefaults(defineProps<{
  /** 驱动 manifest 声明的图标资产键(manifest.icon_key / channel.vendor_icon) */
  iconKey?: string | null
  /** 无障碍标注(Adjacent 已有厂商文本时可留空 = 装饰性) */
  label?: string
  /** 尺寸类(默认 size-5;Tailwind 尺寸 token) */
  size?: string
}>(), {
  iconKey: undefined,
  label: '',
  size: 'size-5',
})

/**
 * NICKEL_V1 D5(业主令⑤「提供商图标:服务方 ＞ 模型方」):声明键经**服务方归侧**再渲染
 * —— 声明键若落模型方/应用类而配对表有服务方素材则**改指服务方键**;
 * 池内只有一侧素材的品牌按「合法降级」保持原键(配对表与判据见 `lib/brandSides.ts`)。
 * ACTINIUM_V1 D8(第八十八次业主令②):未命中落**本项目图标**(与模型维同档)
 * —— 业主原话「lobe 图标库中没有图标的提供商驱动和模型一样使用本项目的图标
 * (非网站图标)」。改判 V238 的「渠道厂商维不兜底」:池内无素材的驱动旧形态
 * 渲染为**空壳**(审计实测 23 家里 4 家),与同屏模型图标不一。
 */
const resolvedKey = computed(() => resolveBrandAssetKey(props.iconKey, 'provider'))
</script>

<template>
  <BrandIcon
    :icon-key="resolvedKey"
    :label="props.label"
    :size="props.size"
    fallback="project"
  />
</template>
