<script setup lang="ts">
/**
 * OAuth 平台品牌图标(薄封装 = 单源 `BrandIcon`;XENON_V1 D14 注释对账)。
 * 组件名与对外 props 保持不变(读方零改动);解析序 icon_key → provider id 归一,
 * 单源在 `lib/brandIcons.ts`(sprite 内联范式,V238;远程 icon_url 通道已随 Q4 退役),
 * 渲染交由 `components/app/BrandIcon.vue`。
 *
 * 在册注释漂移修正:旧注指向的 `BrandImageIcon.vue` 与「图片文件 + `<img>` 单范式」
 * 均已随 V238 退役,此处改指现役单源(底衬恒透明,V253)。
 */
import { ref, watch } from 'vue'
import BrandIcon from '@/components/app/BrandIcon.vue'

const props = withDefaults(defineProps<{
  /** 驱动声明图标键(/public/config 或管理面下发;空 = 回落 provider) */
  iconKey?: string | null
  /**
   * BERKELIUM_V1 D4(令③):自建平台图标 URL(管理面第二来源)。
   * 渲染 = 远程图片,onerror 回落本地资产;公开登录面不出此键(R-03/V238)。
   */
  iconUrl?: string | null
  /** provider id(次级解析键) */
  provider: string
  /** 无障碍标注(相邻已有平台文本时可留空 = 装饰性) */
  label?: string
  /** 尺寸类(默认 size-4;Tailwind 尺寸 token) */
  size?: string
}>(), {
  iconKey: null,
  iconUrl: null,
  label: '',
  size: 'size-4',
})

/** 远程图坏链 ⇒ 回落本地资产(不白块、不阻塞其余行);URL 变更重置。 */
const failed = ref(false)
watch(() => props.iconUrl, () => { failed.value = false })
</script>

<template>
  <img
    v-if="props.iconUrl && !failed"
    :src="props.iconUrl"
    :alt="props.label"
    :class="props.size"
    class="shrink-0 rounded-sm object-contain"
    referrerpolicy="no-referrer"
    loading="lazy"
    @error="failed = true"
  >
  <BrandIcon
    v-else
    :icon-key="props.iconKey"
    :entity-key="props.provider"
    :label="props.label"
    :size="props.size"
  />
</template>
