<script setup lang="ts">
/**
 * 二维码呈现单源(KRYPTON_V1 D2)。
 *
 * 本地编码:零外部二维码服务(授权地址 / 支付串不外流第三方)。复用已装盘的
 * `qrcode`(动态 import ⇒ 只随使用路由载);SVG 串经 `encodeURIComponent` 进
 * `<img>` 的 data URI —— 零 `v-html`,且 jsdom 量得到(canvas 轨在单测里恒空
 * = 判据结构性不可见)。**全站唯一出码点**:业务面禁再 `import('qrcode')`
 * (审计臂 KR-01b)。
 */
import { ref, watch } from 'vue'

const props = withDefaults(
  defineProps<{
    /** 待编码内容(空串 = 不渲染) */
    value: string
    /** 可访问名(alt) */
    alt?: string
    /** 像素边长(width/height 属性;视觉尺寸由调用方 class 控制) */
    size?: number
    /** 静区模块数(缺省 1) */
    margin?: number
  }>(),
  { alt: '', size: 160, margin: 1 },
)

const emit = defineEmits<{ error: [unknown] }>()

const src = ref('')
// 竞态守卫:value 快速连变时,迟到的编码结果不得覆盖最新一枚。
let seq = 0

watch(
  () => [props.value, props.margin] as const,
  async ([value, margin]) => {
    const mine = ++seq
    src.value = ''
    if (!value) return
    try {
      const { default: QRCode } = await import('qrcode')
      const svg = await QRCode.toString(value, {
        type: 'svg',
        margin,
        errorCorrectionLevel: 'M',
      })
      if (mine === seq) {
        src.value = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`
      }
    }
    catch (e) {
      // 出码失败 = 用户没有可达入口,必须出声(HZ-06 零静默 catch);文案由调用方给
      if (mine === seq) {
        src.value = ''
        emit('error', e)
      }
    }
  },
  { immediate: true },
)
</script>

<template>
  <img
    v-if="src"
    :src="src"
    :alt="alt"
    :width="size"
    :height="size"
  >
</template>
