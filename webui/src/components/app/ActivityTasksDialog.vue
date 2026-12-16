<script setup lang="ts">
/**
 * 活动任务清单对话框(2026-12-15 令⑥):卡片只留「查看任务 (N)」入口,
 * 标题、说明、进度与达成状态都在本对话框内呈现,卡片高度不随任务数变化。
 */
import { t } from '@/locales'
import type { RewardConditionDto } from '@/api'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import MarketingConditionSummary from './MarketingConditionSummary.vue'

withDefaults(defineProps<{
  open: boolean
  title: string
  tasks: RewardConditionDto[]
}>(), {
  title: '',
})

const emit = defineEmits<{ 'update:open': [boolean] }>()
</script>

<template>
  <Dialog :open="open" @update:open="(v: boolean) => emit('update:open', v)">
    <DialogContent :class="DIALOG_WIDTH.lg" data-testid="activity-tasks-dialog">
      <DialogHeader>
        <DialogTitle>{{ t('rewards.tasksDialogTitle') }}<template v-if="title"> · {{ title }}</template></DialogTitle>
      </DialogHeader>
      <div v-if="tasks.length" class="flex flex-col gap-2">
        <h3 class="text-xs font-medium text-foreground">{{ t('rewards.tasksTitle') }}</h3>
        <MarketingConditionSummary :conditions="tasks" prefix="gate" />
      </div>
    </DialogContent>
  </Dialog>
</template>
