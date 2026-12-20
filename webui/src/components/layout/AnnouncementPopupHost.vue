<script setup lang="ts">
/**
 * 令②(第一百一十九次):公告**主动弹窗**唯一宿主(App.vue 全局挂载)。
 *
 * 判据:
 *  * 只处理「已发布 + 未过期 + `presentation='popup'` + 当前用户未读」的公告,
 *    按重要度/发布时间逐条呈现;
 *  * **展示不置已读**(弹窗只记一次浏览事实);用户点「我已阅读」才置已读;
 *  * 本会话关掉的版本不再重复弹(设备内抑制,不落库)——
 *    `closedVersions` 只存 `id@version`,重发(版本 +1)会重新提示。
 */
import { computed, ref, watch } from 'vue'
import { useQuery } from '@tanstack/vue-query'
import { announcementsApi } from '@/api'
import type { AnnouncementDto } from '@/api'
import { Badge } from '@/components/ui/badge'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { t } from '@/locales'
import { notifyError } from '@/lib/notify'
import { useSessionStore } from '@/stores/session'

const session = useSessionStore()
const closed = ref<Set<string>>(new Set())
const current = ref<AnnouncementDto | null>(null)

const q = useQuery({
  queryKey: ['announcements', 'popup'],
  queryFn: () => announcementsApi.listMine(),
  enabled: computed(() => session.isAuthed),
  refetchInterval: 300_000,
  // T5 静默刷新:轮询失败静默保旧(弹窗面本无错误出口,显式锁定)。
  refetchIntervalInBackground: false,
})

function keyOf(a: AnnouncementDto): string {
  return `${a.id}@${a.version}`
}

watch(
  () => q.data.value,
  (data) => {
    if (!data || current.value) return
    const next = (data.data ?? []).find(
      a => a.presentation === 'popup' && !a.read && !closed.value.has(keyOf(a)),
    )
    if (next) {
      current.value = next
      // 首次展示事实(不置已读)
      void announcementsApi.markViewed(next.id).catch(() => undefined)
    }
  },
  { immediate: true },
)

function dismiss() {
  if (current.value) closed.value.add(keyOf(current.value))
  current.value = null
}

async function confirmRead() {
  const row = current.value
  if (!row) return
  try {
    await announcementsApi.markRead(row.id)
    closed.value.add(keyOf(row))
    current.value = null
    await q.refetch()
  } catch (e) {
    notifyError(e)
  }
}
</script>

<template>
  <Dialog :open="current !== null" @update:open="(v: boolean) => { if (!v) dismiss() }">
    <DialogContent :class="DIALOG_WIDTH.lg" data-testid="announcement-popup">
      <DialogHeader>
        <DialogTitle class="flex items-center gap-2">
          <span class="min-w-0 flex-1">{{ current?.title }}</span>
          <Badge v-if="current" variant="outline" class="shrink-0 text-2xs">
            {{ t(`announcement.level.${current.level}`) }}
          </Badge>
        </DialogTitle>
        <DialogDescription v-if="current?.published_at" class="text-xs">
          {{ current.published_at }}
        </DialogDescription>
      </DialogHeader>
      <div class="max-h-[50vh] overflow-y-auto whitespace-pre-wrap break-words text-sm">
        {{ current?.body }}
      </div>
      <DialogFooter class="gap-2">
        <Button variant="outline" data-testid="announcement-popup-later" @click="dismiss">
          {{ t('announcement.later') }}
        </Button>
        <Button data-testid="announcement-popup-read" @click="confirmRead">
          {{ t('announcement.markRead') }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>