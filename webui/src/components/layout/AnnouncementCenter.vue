<script setup lang="ts">
/**
 * 令②(第一百一十九次):公告消息中心(顶栏铃铛 + 未读角标 + 列表浮层)。
 *
 * 单一事实面:`/api/v1/announcements`(列表 + `unread_count`);浏览/已读走两个
 * 独立动作(浏览 = 首次展示,已读 = 明确确认)—— 打开列表**不**自动置已读。
 * 主动弹窗由 `AnnouncementPopupHost.vue` 独立承载(同一数据源)。
 */
import { computed, ref } from 'vue'
import { Bell } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { useQuery } from '@tanstack/vue-query'
import { announcementsApi } from '@/api'
import type { AnnouncementDto } from '@/api'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { ScrollArea } from '@/components/ui/scroll-area'
import { t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { useSessionStore } from '@/stores/session'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'

const session = useSessionStore()
const open = ref(false)

const q = useQuery({
  queryKey: ['announcements', 'mine'],
  queryFn: () => announcementsApi.listMine(),
  enabled: computed(() => session.isAuthed),
  refetchInterval: 120_000,
  refetchOnWindowFocus: true,
  // T5 静默刷新:轮询失败保留旧数据(本组件本无错误吐司,仅显式锁定语义);
  // 隐藏页停轮询不耗电。
  refetchIntervalInBackground: false,
})

const rows = computed<AnnouncementDto[]>(() => q.data.value?.data ?? [])
const unread = computed(() => q.data.value?.unread_count ?? 0)

async function openRow(row: AnnouncementDto) {
  // 首次展示事实(不置已读)
  void announcementsApi.markViewed(row.id).catch(() => undefined)
  if (!row.read) {
    try {
      await announcementsApi.markRead(row.id)
      await q.refetch()
    } catch (e) {
      notifyError(e)
    }
  }
}

async function readAll() {
  try {
    const r = await announcementsApi.readAll()
    notifySuccess('announcement.readAllDone', { n: r.marked })
    await q.refetch()
  } catch (e) {
    notifyError(e)
  }
}

function levelClass(level: AnnouncementDto['level']): string {
  if (level === 'critical') return 'border-destructive/40 text-destructive'
  if (level === 'important') return 'border-warning/40 text-warning-foreground'
  return 'border-border text-muted-foreground'
}
</script>

<template>
  <Popover v-if="session.isAuthed" v-model:open="open">
    <PopoverTrigger as-child>
      <Button
        variant="ghost"
        size="icon-sm"
        class="relative"
        :aria-label="t('announcement.center')"
        data-testid="announcement-bell"
      >
        <MorphIcon :icon="Bell" reducedMotion="user" class="size-4" aria-hidden="true" />
        <Badge
          v-if="unread > 0"
          variant="destructive"
          class="absolute -top-1 -right-1 h-4 min-w-4 rounded-full px-1 text-2xs leading-none tabular-nums"
          data-testid="announcement-unread-badge"
        >
          {{ unread > 99 ? '99+' : unread }}
        </Badge>
      </Button>
    </PopoverTrigger>
    <PopoverContent align="end" class="w-96 max-w-[calc(100vw-2rem)] p-0" data-testid="announcement-center">
      <div class="flex items-center justify-between gap-2 border-b px-4 py-3">
        <span class="text-sm font-medium">{{ t('announcement.center') }}</span>
        <Button
          v-if="unread > 0"
          variant="ghost"
          size="sm"
          data-testid="announcement-read-all"
          @click="readAll"
        >
          {{ t('announcement.readAll') }}
        </Button>
      </div>
      <ScrollArea class="max-h-96">
        <Empty v-if="rows.length === 0" class="py-10">
          <EmptyHeader>
            <EmptyTitle>{{ t('announcement.empty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <ul v-else class="divide-y">
          <li v-for="row in rows" :key="row.id">
            <Button
              variant="ghost"
              class="h-auto w-full flex-col items-start gap-1 rounded-none px-4 py-3 text-left whitespace-normal hover:bg-accent/50"
              :data-testid="`announcement-row-${row.id}`"
              :data-read="row.read ? '1' : '0'"
              @click="openRow(row)"
            >
              <span class="flex items-center gap-2">
                <span
                  v-if="!row.read"
                  class="size-1.5 shrink-0 rounded-full bg-destructive"
                  :aria-label="t('announcement.unread')"
                />
                <span class="min-w-0 flex-1 truncate text-sm" :class="row.read ? 'text-muted-foreground' : 'font-medium'">
                  {{ row.title }}
                </span>
                <Badge variant="outline" :class="levelClass(row.level)" class="shrink-0 text-2xs">
                  {{ t(`announcement.level.${row.level}`) }}
                </Badge>
              </span>
              <span class="line-clamp-2 text-xs text-muted-foreground">{{ row.body }}</span>
              <span v-if="row.published_at" class="text-2xs text-muted-foreground">{{ row.published_at }}</span>
            </Button>
          </li>
        </ul>
      </ScrollArea>
    </PopoverContent>
  </Popover>
</template>