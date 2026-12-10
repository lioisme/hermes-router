<script setup lang="ts">
/**
 * 数据刷新覆盖层(CRAFT_V1 D10;G-V8 修复的统一载体):
 * 内容常驻渲染,刷新时叠加半透明遮罩 + Spinner;骨架屏仅用于
 * 首次加载(loadedOnce 之前)。范式来源 = UsageTrendCard(先例)。
 * ATLAS_V1 D3(G-V3a):遮罩延迟显示 —— 本地快查/行级操作的 refetch 在
 * delay 内完成则完全不可见,杜绝"每写一次闪一下";慢刷新仍有反馈。
 */
import { LoaderCircle } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { onBeforeUnmount, ref, watch } from 'vue'
import { Spinner } from '@/components/ui/spinner'

const props = defineProps<{
  /** 父容器须 relative;overlay 铺满父容器 */
  active: boolean
  /** 延迟显示毫秒数(默认 250;0 = 立即显示) */
  delay?: number
}>()

const visible = ref(false)
let timer: ReturnType<typeof setTimeout> | null = null

watch(
  () => props.active,
  (active) => {
    if (timer) {
      clearTimeout(timer)
      timer = null
    }
    if (active) {
      const ms = props.delay ?? 250
      if (ms <= 0) {
        visible.value = true
      }
      else {
        timer = setTimeout(() => {
          visible.value = true
        }, ms)
      }
    }
    else {
      visible.value = false
    }
  },
  { immediate: true },
)

onBeforeUnmount(() => {
  if (timer) clearTimeout(timer)
})
</script>

<template>
  <Transition name="fade">
    <div
      v-if="visible"
      class="bg-background/60 pointer-events-none absolute inset-0 z-10 flex items-center justify-center rounded-lg"
      data-testid="loading-overlay"
    >
      <Spinner class="size-5 text-muted-foreground">
        <MorphIcon :icon="LoaderCircle" reducedMotion="user" />
      </Spinner>
    </div>
  </Transition>
</template>

<style scoped>
.fade-enter-active,
.fade-leave-active {
  transition: opacity 0.15s ease;
}
.fade-enter-from,
.fade-leave-to {
  opacity: 0;
}
</style>
