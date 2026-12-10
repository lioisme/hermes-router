<script setup lang="ts">
/**
 * VANADIUM_V1 D4(第二十一次后令③,V114):邀请治理面 = **只读关系台账**。
 *
 * 旧形态是「系统码管理台」(批量铸造 / 列表遮蔽 / reveal / 启停 / 删除)。业主要求 =
 * 邀请只属用户,系统不生成码 ⇒ 码面整链退役,管理员保留的唯一事实 = 谁邀请了谁。
 * 参照 UsersPage 的清单形态(useAsyncData + StackTable + PagerBar),零写操作。
 */
import { UserPlus } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref } from 'vue'
import { invitesApi, type InviteRelationDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { t } from '@/locales'
import { formatDateTime } from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import { LoadingOverlay } from '@/lib/components'
import { PagerBar } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { StackTable } from '@/lib/components'

const ui = useUiStore()
const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })

const listHandle = useAsyncData(
  signal => invitesApi.inviteRelations(page.value, pageSize.value, signal),
  { queryKey: ['invite-relations', page, pageSize], arrayKey: 'relations' },
)
const rows = computed<InviteRelationDto[]>(() => listHandle.data.value?.relations ?? [])
const total = computed(() => listHandle.data.value?.total ?? 0)
</script>

<template>
  <div class="flex flex-col gap-6">
    <Card>
      <CardHeader>
        <CardTitle>{{ t('invites.relationsTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <div class="relative">
          <div
            v-if="listHandle.phase.value === 'loading'"
            class="flex flex-col gap-2"
          >
            <Skeleton
              v-for="i in 4"
              :key="i"
              class="h-10"
            />
          </div>
          <Empty
            v-if="listHandle.phase.value === 'error'"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="UserPlus" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <Empty
            v-if="listHandle.phase.value === 'empty'"
            class="py-10"
          >
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="UserPlus" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('invites.emptyList') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>
          <StackTable
            v-if="listHandle.phase.value === 'ready'"
          >
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('invites.inviter') }}</TableHead>
                <TableHead :class="COL.name.cls">{{ t('invites.invitee') }}</TableHead>
                <TableHead :class="COL.datetime.cls">{{ t('invites.joinedAt') }}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow
                v-for="r in rows"
                :key="r.id"
              >
                <TableCell :class="COL.name.cls">
                  <TruncatedText :text="r.inviter_username" />
                </TableCell>
                <TableCell :class="COL.name.cls">
                  <TruncatedText :text="r.invitee_username" />
                </TableCell>
                <TableCell :class="COL.datetime.cls">
                  {{ formatDateTime(r.created_at) }}
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
          <div
            v-if="listHandle.phase.value === 'ready'"
            class="mt-4"
          >
            <PagerBar
              v-model:page="page"
              v-model:page-size="pageSize"
              :total="total"
            />
          </div>
          <LoadingOverlay :active="listHandle.loadedOnce.value && listHandle.loading.value" />
        </div>
      </CardContent>
    </Card>
  </div>
</template>
