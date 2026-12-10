<script setup lang="ts">
import { confirmState, useConfirm } from '@/composables/useConfirm'
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { t } from '@/locales'

const { settle } = useConfirm()
</script>

<template>
  <!--
    HARDEN_V1 T5.2:确认/取消使用普通 Button 手动结算,不用 AlertDialogAction/Cancel
    原语。原语按钮点击时内部先同步关对话框(update:open(false) 先把 Promise 按"取消"
    结算),@click 后到已成空操作 —— 确认被吞,删除请求永不发出(用户报告的
    "删除无反应"根因)。手动结算后顺序确定:settle(true) 先行,随后的
    update:open(false) 因 pendingResolve 已清空而无副作用。
  -->
  <AlertDialog
    :open="confirmState.open && confirmState.options !== null"
    @update:open="(v: boolean) => { if (!v) settle(false) }"
  >
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>{{ confirmState.options?.title }}</AlertDialogTitle>
        <AlertDialogDescription v-if="confirmState.options?.body">
          {{ confirmState.options.body }}
        </AlertDialogDescription>
      </AlertDialogHeader>
      <AlertDialogFooter>
        <Button
          variant="outline"
          @click="settle(false)"
        >
          {{ confirmState.options?.cancelText ?? t('common.cancel') }}
        </Button>
        <Button
          :variant="confirmState.options?.destructive ? 'destructive' : 'default'"
          @click="settle(true)"
        >
          {{ confirmState.options?.confirmText ?? t('common.confirm') }}
        </Button>
      </AlertDialogFooter>
    </AlertDialogContent>
  </AlertDialog>
</template>
