<script setup lang="ts">
/**
 * RUTHENIUM_V1 D11:我的邀请(/invites,门户工作台)—— 个人码(惰性铸造,
 * 幂等 = V96)+ 受邀名单。奖励不在本域(V95):本页只呈现关系事实。
 * 参照 兑换码/钱包页:服务端状态走 useAsyncData,错误/空双分(SPECTRUM D7)。
 */
import { Inbox, TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { Badge } from '@/components/ui/badge'
import { computed, ref } from 'vue'
import { invitesApi } from '@/api'
import { t } from '@/locales'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import { formatNumber } from '@/lib/money'
import { useAsyncData } from '@/composables/useAsyncData'
import { CodeText } from '@/lib/components'
import { CopyableValue } from '@/lib/components'
import { PageHeader } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { COL } from '@/lib/columns'
import { inviteLinkOf } from '@/lib/domain/invite'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { PagerBar, StackTable, TablePanelSkeleton } from '@/lib/components'
import { useUiStore } from '@/stores/ui'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'

const list = useAsyncData(signal => invitesApi.myInvites(signal))
const data = computed(() => list.data.value)
/** VELUM_V1 D10:分享链接随码派生(单源;码未取到 = 空串 = 不渲染该行) */
const inviteLink = computed(() => (data.value ? inviteLinkOf(data.value.invite.code) : ''))
const relations = computed(() => data.value?.relations ?? [])
// WO-123 令⑨:邀请关系表接分页器(人均少量行 = 客户端分页足够)
const ui = useUiStore()
const relPage = ref(1)
const relPageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; relPage.value = 1 } })
const relationsPaged = computed(() => relations.value.slice((relPage.value - 1) * relPageSize.value, relPage.value * relPageSize.value))
/** 首载相位:骨架;失败相位 = 诚实错误态(UNTRITRIUM 批2 令⑦:零重试钮) */
const firstLoad = computed(() => list.phase.value === 'loading')
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('nav.invites')" />

    <!-- MOLYBDENUM_V1 D5:卡宽 = 满宽(门户节奏;Billing/Wallet/Plans 同轨),
         旧 `CARD_W.roster` 封顶在宽屏留大片右空白 —— roster 是设置面轨道。 -->
    <Card>
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          {{ t('invites.personalTitle') }}
          <!-- YTTRIUM_V1 D5.2:已用计数升格为徽标(旧静音文本 = 身份行的配角)。
               UNQUADQUADIUM 令①:徽标槽常驻(数据未到 = 骨架占位,禁数据门控显隐、
               禁裸占位字面量 HC-02a) -->
          <Skeleton
            v-if="!data"
            class="h-5 w-24"
            data-testid="invite-used-badge"
          />
          <Badge
            v-else
            variant="secondary"
            class="tabular-nums"
            data-testid="invite-used-badge"
          >
            {{ t('invites.usedCount', { n: formatNumber(data.invite.used_count) }) }}
          </Badge>
        </CardTitle>
      </CardHeader>
      <!-- CHROMIUM_V1 D6(业主要求①「邀请码的位置和风格」):四件物旧态挤在
           **一条 flex-wrap 流**里(码 chip + 已用数 + 链接 + 说明各带 `w-full` 换行),
           行距靠 `gap-2` 折算、层级靠 `w-full` 硬断 —— 读不出「身份」与「动作」两段。
           现改两段纵排:上段 = 身份行(码 + 已用数,基线对齐),下段 = 行动行(链接 + 说明)。
           码本身从字符级硬折改**单行截断 + 真截断才挂提示**(V25 同径,与长值载体一致)。 -->
      <CardContent class="flex flex-col gap-4">
        <Skeleton
          v-if="firstLoad"
          class="h-9 w-56 max-w-full"
        />
        <!-- ZIRCONIUM_V1 D12(A-16 销项):错误态统一 `ui/empty` 习语
             (旧裸 `<span text-destructive>` 与关系卡两套写法) -->
        <Empty
          v-else-if="list.error.value"
          class="py-8"
          data-testid="invite-error"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <template v-else-if="data">
          <!-- 身份段(XENON_V1 D11,第四十次业主后令⑦):**邀请码 = 卡内视觉主体** ——
               大号等宽 + 宽字距 + 可选全选,独立成行(旧形态是 KvRow 里一枚小芯片,
               与「已邀请数」徽标挤在同一条流里 ⇒ 读不出这是本页的主角)。
               复制 affordance 仍**恰一枚** = 下方链接行(V107/V114 不破);裸码零复制钮。 -->
          <div class="flex flex-col gap-2" data-testid="invite-code-block">
            <span class="text-xs text-muted-foreground">{{ t('invites.codeLabel') }}</span>
            <CodeText
              :value="data.invite.code"
              size="lg"
              test-id="my-invite-code"
            />
          </div>
          <!-- 行动段 = 链接(唯一复制入口)。二维码整块退役(业主令⑦:邀请面删码)——
               链接本身即分享载体;二维码组件仍服务支付结果页与上游授权设备码两处。 -->
          <div class="flex min-w-0 flex-col gap-2">
            <!-- SILICON_V1 D9(业主第四十二次后令⑨):链接块纵排 —— 键名独占一行、
                 值轨占满下一行(宽屏亦然;旧形态只在窄档纵排 = 业主所见病灶) -->
            <CopyableValue
              :value="inviteLink"
              :label="t('invites.linkLabel')"
              layout="stacked"
              test-id="invite-link"
              copy-test-id="invite-copy-link"
              copy-label-key="invites.copyLink"
            />
            <p class="text-muted-foreground text-sm">
            </p>
          </div>
        </template>
      </CardContent>
    </Card>

    <Card>
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          {{ t('invites.relationsTitle') }}
          <Badge
            v-if="!firstLoad && !list.error.value"
            variant="secondary"
            class="tabular-nums"
            data-testid="invite-relations-count"
          >
            {{ formatNumber(relations.length) }}
          </Badge>
        </CardTitle>
      </CardHeader>
      <CardContent>
        <TablePanelSkeleton
          v-if="firstLoad"
          bare
          :gap="0"
          :rows="relPageSize"
          :toolbar="false"
        />
        <!-- MOLYBDENUM_V1 D5(V113):错误/空**双分** —— 旧形态两态并判一条
             (`list.error.value || relations.length === 0`),重试钮与空文案挤在同块。 -->
        <Empty
          v-else-if="list.error.value"
          class="py-8"
          data-testid="invite-relations-error"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
        <Empty
          v-else-if="relations.length === 0"
          class="py-8"
          data-testid="invite-relations-empty"
        >
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <MorphIcon :icon="Inbox" reducedMotion="user" />
            </EmptyMedia>
            <EmptyTitle>{{ t('invites.emptyRelations') }}</EmptyTitle>
            <EmptyDescription>
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
        <StackTable
          v-else
        >
          <TableHeader>
            <TableRow>
              <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('invites.invitee') }}</TableHead>
              <TableHead :class="COL.datetime.cls">{{ t('invites.joinedAt') }}</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRow
              v-for="r in relationsPaged"
              :key="r.invitee_user_id"
            >
              <TableCell :class="COL.name.cls">
                <TruncatedText :text="r.username || EMPTY_VALUE" />
              </TableCell>
              <TableCell
                :class="COL.datetime.cls"
                class="text-muted-foreground"
              >
                {{ formatDateTime(r.created_at) }}
              </TableCell>
            </TableRow>
          </TableBody>
        </StackTable>
        <PagerBar
          class="mt-4"
          :page="relPage"
          :page-size="relPageSize"
          :total="relations.length"
          @update:page="(p: number) => (relPage = p)"
          @update:page-size="(s: number) => (relPageSize = s)"
        />
      </CardContent>
    </Card>
  </div>
</template>
