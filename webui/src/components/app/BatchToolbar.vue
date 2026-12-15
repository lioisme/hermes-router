<script setup lang="ts">
/**
 * 批量操作常驻工具行(BATCH_UI_V1):
 * - 列表非空时恒渲染、固定高度(未选择时仅禁用按钮,不移除任何 DOM),
 *   勾选/取消全程零布局位移、表格不卸载 —— 杜绝多选导致的列表消失与抖动;
 * - 页面须将其放在表格上方、loading/Empty 分支之外(仅按"列表非空"显隐)。
 * WO-118 令②(业主 2026-11-07 改判):表格列表钮恢复 TG11 之前的文本钮风格
 * (outline 启用/停用 + destructive 删除 + ghost 清除)—— DESIGN「图标钮」
 * 规则已同批改判(业主拍板 = 仅行内动作钮与批量条恢复文本),改判留痕 =
 * 历史任务书 §0/§2 D9。
 * MOSCOVIUM_V1 D6(WO-114 令⑥):可选 `copyable`(批量复制,文本钮,缺省
 * 不出现 —— 动作闭集按消费方点名扩张,其余六页零渲染差异)。
 */
import { computed, ref } from 'vue'
import { Check, Copy, Download } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { Button } from '@/components/ui/button'
import { t } from '@/locales'

const props = defineProps<{
  /** 当前已选条数 */
  count: number
  /** 批量请求进行中(动作按钮禁用) */
  busy?: boolean
  /** 批量复制动作(MOSCOVIUM 令⑥;仅兑换码管理启用) */
  copyable?: boolean
  /** T7:批量下载动作(仅归档管理启用) */
  downloadable?: boolean
  /** 动作文案覆盖(缺省 batch.*;会话页把 disable 位用于「吊销」) */
  labels?: Partial<Record<'enable' | 'disable' | 'delete' | 'clear', string>>
  /** 列表无启用语义时隐藏启用钮(会话页 etc;缺省渲染) */
  hideEnable?: boolean
}>()

const emit = defineEmits<{
  action: [kind: 'enable' | 'disable' | 'delete']
  clear: []
  copy: []
  download: []
}>()

const hasSelection = computed(() => props.count > 0)

// MOSCOVIUM_V1 D6(令⑥):复制位 = Copy⇄Check 变形单例(TH-01b 同律;
// copied 态由本件自持,一拍复位 —— 消费方零额外状态)。
const copied = ref(false)
let copiedTimer: ReturnType<typeof setTimeout> | undefined
function onCopy(): void {
  emit('copy')
  copied.value = true
  if (copiedTimer) clearTimeout(copiedTimer)
  copiedTimer = setTimeout(() => (copied.value = false), 1500)
}
</script>

<template>
  <!-- OBSIDIAN_V2 D1(要求①):批量条从「横向滑动」改为「换行」——
       旧形态 `flex-nowrap overflow-x-auto` 加登记锚本身就是一台横滚宿主
       (375px 实测 418>309,被 m01 记为未登记横滚),改换行后按钮全部可见且零横滚。 -->
  <div
    data-slot="batch-toolbar"
    class="mb-3 flex flex-wrap items-center gap-2 rounded-md border bg-muted px-3 py-1.5"
  >
    <span class="text-sm whitespace-nowrap text-foreground">
      {{ hasSelection ? t('batch.selected', { n: count }) : t('batch.none') }}
    </span>
    <div class="flex-1" />
    <Button
      v-if="!props.hideEnable"
      variant="outline"
      size="sm"
      :disabled="!hasSelection || busy"
      @click="emit('action', 'enable')"
    >
      {{ props.labels?.enable ?? t('batch.enable') }}
    </Button>
    <Button
      variant="outline"
      size="sm"
      :disabled="!hasSelection || busy"
      @click="emit('action', 'disable')"
    >
      {{ props.labels?.disable ?? t('batch.disable') }}
    </Button>
    <Button
      variant="destructive"
      size="sm"
      :disabled="!hasSelection || busy"
      @click="emit('action', 'delete')"
    >
      {{ props.labels?.delete ?? t('batch.delete') }}
    </Button>
    <Button
      v-if="props.copyable"
      variant="ghost"
      size="sm"
      :disabled="!hasSelection || busy"
      data-testid="batch-copy"
      @click="onCopy"
    >
      <MorphIcon :icon="copied ? Check : Copy" reducedMotion="user" class="size-4" data-icon="inline-start" />
      {{ t('batch.copy') }}
    </Button>
    <Button
      v-if="props.downloadable"
      variant="ghost"
      size="sm"
      :disabled="!hasSelection || busy"
      data-testid="batch-download"
      @click="emit('download')"
    >
      <MorphIcon :icon="Download" reducedMotion="user" class="size-4" data-icon="inline-start" />
      {{ t('batch.download') }}
    </Button>
    <Button
      variant="ghost"
      size="sm"
      :disabled="!hasSelection || busy"
      @click="emit('clear')"
    >
      {{ props.labels?.clear ?? t('batch.clear') }}
    </Button>
  </div>
</template>
