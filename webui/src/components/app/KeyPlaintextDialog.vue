<script setup lang="ts">
/**
 * 密钥明文弹层(PALLADIUM_V1 D1 · 业主第十七次后令要求①)。
 *
 * 业主要求的形状:密钥列表**不要「查看」这个动作**,只留「复制」;点复制弹出对话框,
 * 在框里展示密钥。于是本站三种历史形态收归一件:
 *  · 行内显隐钮(OSMIUM D2 形态)—— 与复制钮同义,两个入口做同一件事 ⇒ 删;
 *  · 明文驻留组件态 —— 关闭即由调用方摘除(V84:明文只坐在按需弹层,不进列表载荷也不进常驻态);
 *  · 创建成功弹层与行级弹层两份实现 —— 同一意图一个载体,创建腿只是「值已在响应里」的那一态。
 *
 * 展示与写入**分离**(Q1 拍板):本框只负责把完整密钥**呈现**出来,
 * 剪贴板写入由框内 `CopyButton` 完成 = 一次显式意图,不做「点复制却静默改写剪贴板」的不可见动作。
 * 值缺失(取不到 / 主密钥缺失 503)时给中性占位并禁用复制钮 —— 禁把空串当密钥复制成功。
 */
import { computed } from 'vue'
import { t } from '@/locales'
import CopyButton from '@/components/app/CopyButton.vue'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from '@/components/ui/input-group'
import { Skeleton } from '@/components/ui/skeleton'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { EMPTY_VALUE } from '@/lib/format'

const props = defineProps<{
  open: boolean
  title: string
  /** 可选说明(UNHEXBIUM W4:机制旁白退役;缺省不渲染描述行) */
  description?: string
  /** 完整明文;`null` = 在途或未取到 */
  value: string | null
  loading?: boolean
}>()

const emit = defineEmits<{ 'update:open': [boolean] }>()

const shown = computed(() => props.value ?? '')
</script>

<template>
  <Dialog
    :open="props.open"
    @update:open="emit('update:open', $event)"
  >
    <DialogContent :class="DIALOG_WIDTH.md">
      <DialogHeader>
        <DialogTitle>{{ props.title }}</DialogTitle>
        <DialogDescription v-if="props.description">
          {{ props.description }}
        </DialogDescription>
      </DialogHeader>
      <Skeleton
        v-if="props.loading"
        class="h-9 w-full"
        data-testid="key-plaintext-loading"
      />
      <InputGroup v-else data-testid="key-plaintext-row">
        <InputGroupInput
          :model-value="props.value === null ? EMPTY_VALUE : shown"
          readonly
          class="font-mono"
          :aria-label="props.title"
          data-testid="key-plaintext-value"
        />
        <InputGroupAddon align="inline-end">
          <CopyButton
            :text="shown"
            data-testid="key-plaintext-copy"
          />
        </InputGroupAddon>
      </InputGroup>
      <DialogFooter class="mt-4">
        <!-- 底钮题名用 `common.confirm`,**不能**用「关闭」:`DialogContent` 基元自带右上角
             `data-slot="dialog-close"` 且无障碍名就是「关闭」⇒ 同名两枚,
             e2e 的 `getByRole('button', { name: '关闭' })` 会撞 strict mode(本仓实测)。
             测试侧一律走 `key-plaintext-close` 这枚稳定钩子。 -->
        <Button
          data-testid="key-plaintext-close"
          @click="emit('update:open', false)"
        >
          {{ t('common.confirm') }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
