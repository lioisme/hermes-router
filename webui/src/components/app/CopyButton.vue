<script setup lang="ts">
/**
 * 复制钮(PALLADIUM_V1 D1 · 判据 PA-B15)。
 *
 * 本站此前有五份「点一下 → 写剪贴板 → 图标换成勾 → 2s 复位」的手抄实现
 * (密钥行 / 线路行 / 创建弹层 / 兑换码 / 发件箱回看),而复位时长早在 PINNACLE D6 就
 * 单源成 `COPY_RESET_MS` —— **时长单源而载体各写**是半件事:五份里三份漏了
 * `useTimeoutFn` 的作用域停表(离开页面后裸 timer 仍写已卸载的 ref,RHODIUM V60 同族病)。
 * 本件把「计时器随作用域停 + 成功图标 + aria 名」一次做对,消费方给值与语义即可。
 *
 * 反馈一律走 `copyText`(V12:写操作成功/失败必吐司,文案单源 `lib/notify.ts`),
 * 本件的图标切换只是**钮自身的**次级反馈,不得替代吐司。
 */
import type { VariantProps } from 'class-variance-authority'
import { useTimeoutFn } from '@vueuse/core'
import { Check, Copy } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref } from 'vue'
import { t } from '@/locales'
import { COPY_RESET_MS, copyText } from '@/lib/copy'
import { Button } from '@/components/ui/button'
import type { buttonVariants } from '@/components/ui/button'

type Bv = VariantProps<typeof buttonVariants>

const props = withDefaults(defineProps<{
  /** 要写入剪贴板的完整文本(空串 ⇒ 钮禁用:复制空 = 假反馈) */
  text: string
  size?: Bv['size']
  variant?: Bv['variant']
  /** 无障碍名缺省 = common.copy;调用方需要更具体语义(如「复制密钥」)时传键 */
  labelKey?: string
  class?: string
  testId?: string
}>(), {
  size: 'icon-xs',
  variant: 'ghost',
  labelKey: 'common.copy',
  class: '',
  testId: undefined,
})

const copied = ref(false)
const showCheck = computed(() => copied.value)
const disabled = computed(() => props.text.length === 0)

// HS-08:复位计时器随作用域停(裸 setTimeout 会在组件卸载后写已销毁的 ref)
const reset = useTimeoutFn(() => (copied.value = false), COPY_RESET_MS, { immediate: false })

async function run(): Promise<void> {
  if (disabled.value) return
  if (!await copyText(props.text)) return
  copied.value = true
  reset.start()
}

defineExpose({ copied })
</script>

<template>
  <Button
    :size="props.size"
    :variant="props.variant"
    :class="props.class"
    :disabled="disabled"
    :data-testid="props.testId"
    :aria-label="t(props.labelKey as never)"
    @click="run"
  >
    <!-- PROMETHIUM_V1 D9(业主第五十五次令⑬「复制文本时的图标就应当有动效」):
         单枚 MorphIcon 实例 + 动态 icon prop —— Copy ⇄ Check 在同一实例上由
         morphicons 的 spring 变形衔接(旧两枚 v-if/v-else 互斥挂载 = 换件而非
         变形,零过渡面);reducedMotion="user" 恒守全站范式。 -->
    <MorphIcon
      :icon="showCheck ? Check : Copy"
      reducedMotion="user"
      class="size-4"
      :class="showCheck ? 'text-success-foreground' : undefined"
    />
  </Button>
</template>
