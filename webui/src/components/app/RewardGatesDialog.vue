<script setup lang="ts">
/**
 * 奖励门槛详情对话框(业主 2026-12-11 要求⑨)。
 *
 * 任务/投放卡不再把门槛条目直接铺在视图里；卡面只留「查看门槛 (N)」入口，
 * 标题、说明、进度与达成状态都在本对话框内呈现。
 */
import { t } from '@/locales'
import type { RewardGateProgressDto } from '@/api'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import MarketingConditionSummary from './MarketingConditionSummary.vue'

withDefaults(defineProps<{
  open: boolean
  title: string
  gates: RewardGateProgressDto[]
}>(), {
  title: '',
})

const emit = defineEmits<{ 'update:open': [boolean] }>()
</script>

<template>
  <Dialog :open="open" @update:open="(v: boolean) => emit('update:open', v)">
    <DialogContent :class="DIALOG_WIDTH.lg" data-testid="reward-gates-dialog">
      <DialogHeader>
        <DialogTitle>{{ title || t('rewards.gates') }}</DialogTitle>
      </DialogHeader>
      <div v-if="gates.length" class="flex flex-col gap-2">
        <MarketingConditionSummary :conditions="gates" prefix="gate" />
      </div>
      <p v-else class="py-4 text-sm text-muted-foreground">
        {{ t('rewards.gatesEmpty') }}
      </p>
    </DialogContent>
  </Dialog>
</template>
