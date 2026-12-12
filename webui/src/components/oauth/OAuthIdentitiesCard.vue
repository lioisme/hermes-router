<script setup lang="ts">
/**
 * VANTAGE_V1 D9(V-OAT-04 三件套之三):第三方平台身份卡 —— 绑定/解绑/刷新
 * 与只读呈现的唯一实现(FORGE 期承诺而未建;VO-06 根因清算)。
 *
 * 两态:
 *  - 交互态(默认)= 账号互联页:自取 `GET /auth/oauth/directory`
 *    (VO-11 单源联合视图),行级动作经 `useOAuthIdentities`;
 *  - 只读态(`readonly` + `identities`)= 管理员看他人账号(UserProfilePage):
 *    数据源 = `GET /admin/users/{id}.oauth_identities`(VO-07 后与本人出参同形),
 *    零动作零跳转。
 *
 * 呈现纪律:遍历声明面零平台具名(N5);写后必吐司(V12);首载骨架 +
 * 刷新原位叠加(CRAFT D10 分相);空态/失败态唯一范式 ui/Empty(SPECTRUM D7)。
 */
import { Link2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, onMounted, ref } from 'vue'
import { z } from 'zod'
import type { OAuthIdentityDto } from '@/api'
import type { AcceptableValue } from '@/components/ui/select'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import TablePanelSkeleton from '@/components/app/TablePanelSkeleton.vue'
import TruncatedText from '@/components/app/TruncatedText.vue'
import { FilterBar, StackTable } from '@/lib/components'
import { COL } from '@/lib/columns'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { Field, FieldError, FieldLabel } from '@/components/ui/field'
import PasswordInput from '@/components/app/PasswordInput.vue'
import { useZodForm } from '@/composables/useZodForm'
import { EMPTY_VALUE, formatEpochSeconds } from '@/lib/format'
import { t } from '@/locales'
import OAuthProviderIcon from '@/components/oauth/OAuthProviderIcon.vue'
import TelegramLoginWidget from '@/components/oauth/TelegramLoginWidget.vue'
import { useOAuthIdentities } from '@/oauth/composables/useOAuthIdentities'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'

const props = withDefaults(defineProps<{
  readonly?: boolean
  /** 只读态数据源(管理员视图;本人交互态忽略) */
  identities?: OAuthIdentityDto[]
  /** false = 无密码账号(OAuth-only):解绑前置设密提示 */
  passwordSet?: boolean
}>(), { readonly: false, passwordSet: true })

const oauth = useOAuthIdentities()
onMounted(() => {
  if (!props.readonly)
    void oauth.run()
})

/** 两态统一行形态(零第二份模板) */
interface DisplayRow {
  id: string
  iconKey: string | null
  enabled: boolean
  linked: boolean
  identity: OAuthIdentityDto | null
}

const displayRows = computed<DisplayRow[]>(() => {
  if (props.readonly) {
    return (props.identities ?? []).map(i => ({
      id: i.provider,
      iconKey: null,
      enabled: true,
      linked: true,
      identity: i,
    }))
  }
  return (oauth.rows.value ?? []).map(r => ({
    id: r.id,
    iconKey: r.icon_key,
    enabled: r.enabled,
    linked: r.linked,
    identity: r.identity,
  }))
})
const firstLoad = computed(() =>
  !props.readonly && oauth.phase.value === 'loading',
)

// SEABORGIUM_V1 D2(令②):平台卡网格 → 单一表格列表,两段分组并入台账 + 状态筛选
// (全部/已关联/可关联);只读态(管理员看他人)恒为已关联集,无筛选/操作列。
const statusFilter = ref<'all' | 'linked' | 'available'>('all')
const filteredRows = computed(() => {
  const rows = displayRows.value
  if (props.readonly || statusFilter.value === 'all') return rows
  if (statusFilter.value === 'linked') return rows.filter(r => r.linked)
  return rows.filter(r => !r.linked)
})

// ── 绑定确认:有密码账号验当前密码(OAuth-only 账号直达授权页)──────────────
const linkOpen = ref(false)
const linkTarget = ref<string | null>(null)
const linkForm = useZodForm(z.object({ current_password: z.string().min(1) }))

function bind(provider: string): void {
  if (!props.passwordSet) {
    void oauth.startLink(provider)
    return
  }
  linkTarget.value = provider
  linkForm.values.current_password = ''
  linkForm.clearAllErrors()
  linkOpen.value = true
}

async function confirmLink(): Promise<void> {
  const provider = linkTarget.value
  if (!provider)
    return
  if (!linkForm.validate().ok)
    return
  linkOpen.value = false
  await oauth.startLink(provider, linkForm.values.current_password ?? '')
}
</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2 text-base">
        <MorphIcon :icon="Link2" reducedMotion="user" class="size-4" />
        {{ t('oauth.thirdPartyTitle') }}
      </CardTitle>
    </CardHeader>
    <CardContent class="flex flex-col gap-3">
      <TablePanelSkeleton
        v-if="firstLoad"
        bare
        :gap="3"
        :rows="4"
        :toolbar="false"
        :pager="false"
      />
      <Empty
        v-else-if="oauth.error.value && !displayRows.length"
        class="py-6"
        data-testid="oauth-load-error"
      >
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="Link2" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('common.loadingError') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <template v-else>
        <!-- SEABORGIUM_V1 D2(令②):平台卡网格 → 单一表格列表(StackTable,统一字段/操作/
             筛选规范,对齐 OAuthProvidersCard 表格契约)。列 = 平台/状态/账号/操作;
             交互态 绑定/解绑,只读态(管理员看他人)零操作列;状态筛选 全部/已关联/可关联;
             行级刷新随 D10 移除。 -->
        <div class="flex flex-col gap-3">
          <FilterBar v-if="!readonly">
            <Select
              :model-value="statusFilter"
              data-testid="oauth-status-select"
              @update:model-value="(v: AcceptableValue) => (statusFilter = v as 'all' | 'linked' | 'available')"
            >
              <SelectTrigger
                class="w-full sm:w-40"
                :aria-label="t('oauth.statusFilter')"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="all">{{ t('common.all') }}</SelectItem>
                <SelectItem value="linked">{{ t('oauth.groupLinked') }}</SelectItem>
                <SelectItem value="available">{{ t('oauth.groupAvailable') }}</SelectItem>
              </SelectContent>
            </Select>
          </FilterBar>
          <!-- UNPENTENNIUM D1:widget 形态(Telegram)绑定装配位 —— 载荷桥接
               既有 /auth 回调页,登录/绑定闭环全复用 -->
          <TelegramLoginWidget
            v-if="oauth.widgetArm.value"
            :key="oauth.widgetArm.value.state"
            :provider-id="oauth.widgetArm.value.provider"
            :bot-username="oauth.widgetArm.value.botUsername"
            :state="oauth.widgetArm.value.state"
          />
          <StackTable :caption="t('oauth.thirdPartyTitle')">
            <TableHeader>
              <TableRow>
                <TableHead :class="COL.name.cls" data-col-display="identity">{{ t('oauth.platform') }}</TableHead>
                <TableHead :class="COL.badge.cls" data-col-display="metric">{{ t('oauth.status') }}</TableHead>
                <TableHead :class="COL.name.cls" data-col-display="metric">{{ t('oauth.account') }}</TableHead>
                <TableHead
                  v-if="!readonly"
                  :class="COL.action.cls"
                />
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRow
                v-for="row in filteredRows"
                :key="row.id"
                :data-testid="`oauth-row-${row.id}`"
              >
                <TableCell :class="COL.name.cls">
                  <div class="flex min-w-0 items-center gap-2">
                    <OAuthProviderIcon
                      :icon-key="row.iconKey"
                      :provider="row.id"
                      size="size-5"
                    />
                    <TruncatedText
                      class="font-medium"
                      :text="oauth.label(row.id)"
                    />
                  </div>
                </TableCell>
                <TableCell :class="COL.badge.cls">
                  <Badge
                    v-if="row.linked"
                    variant="secondary"
                  >
                    {{ t('oauth.groupLinked') }}
                  </Badge>
                  <Badge
                    v-else-if="!row.enabled"
                    variant="outline"
                    class="text-warning-foreground"
                  >
                    {{ t('oauth.unavailableBadge') }}
                  </Badge>
                  <Badge
                    v-else
                    variant="outline"
                  >
                    {{ t('oauth.groupAvailable') }}
                  </Badge>
                </TableCell>
                <TableCell :class="COL.name.cls">
                  <template v-if="row.identity">
                    <TruncatedText
                      class="font-mono"
                      :text="row.identity.provider_username"
                    />
                    <div
                      v-if="row.identity.provider_email || row.identity.provider_created_at"
                      class="text-2xs text-muted-foreground"
                    >
                      <template v-if="row.identity.provider_email">{{ row.identity.provider_email }} · </template>
                      <span v-if="row.identity.provider_created_at">{{ formatEpochSeconds(row.identity.provider_created_at) }}</span>
                    </div>
                  </template>
                  <span v-else class="text-muted-foreground">{{ EMPTY_VALUE }}</span>
                </TableCell>
                <TableCell
                  v-if="!readonly"
                  :class="COL.action.cls"
                >
                  <!-- WO-118 令②(业主改判):绑定/解绑恢复文本钮(动态标签(含提供商名)
                       归位钮面;图标钮规则同批退役,改判留痕 = 任务书 D9) -->
                  <Button
                    v-if="!row.linked"
                    variant="ghost"
                    size="sm"
                    data-testid="oauth-bind"
                    :disabled="oauth.busy.value !== null || !row.enabled"
                    @click="bind(row.id)"
                  >
                    {{ t('oauth.bind', { provider: oauth.label(row.id) }) }}
                  </Button>
                  <Button
                    v-else-if="oauth.unbindEnabled.value"
                    variant="ghost"
                    size="sm"
                    class="text-destructive hover:text-destructive"
                    data-testid="oauth-unbind"
                    :disabled="oauth.busy.value !== null || !passwordSet"
                    @click="oauth.unbind(row.id)"
                  >
                    {{ t('oauth.unbind') }}
                  </Button>
                </TableCell>
              </TableRow>
            </TableBody>
          </StackTable>
        </div>
      </template>
      <!-- OBSIDIAN_V1 D7(业主要求⑪):删「这里管理的是本服务与第三方账号的链接关系…」
           整句边界旁白(原 VO-12 保留项,被业主要求⑪后令否决)。
           绑定/解绑动作本身即语义,无需向用户解释系统内部托管边界。 -->
      <p
        v-if="!readonly && !passwordSet && oauth.unbindEnabled.value"
        class="text-xs text-muted-foreground"
      >
        {{ t('oauth.unbindNeedsPassword') }}
      </p>
    </CardContent>

    <!-- 绑定确认(有密码账号验当前密码;OAuth-only 账号不经本弹层) -->
    <Dialog
      :open="linkOpen"
      @update:open="linkOpen = $event"
    >
      <DialogContent>
        <form @submit.prevent="confirmLink">
          <DialogHeader>
            <DialogTitle>{{ t('oauth.bind', { provider: oauth.label(linkTarget ?? '') }) }}</DialogTitle>
          </DialogHeader>
          <Field :data-invalid="!!linkForm.errors.current_password">
            <FieldLabel for="oauth-link-pw">{{ t('settings.currentPassword') }}</FieldLabel>
            <PasswordInput
              id="oauth-link-pw"
              v-model="linkForm.values.current_password"
              name="current_password"
              autocomplete="current-password"
              @input="linkForm.change('current_password')"
              @blur="linkForm.touch('current_password')"
            />
            <FieldError v-if="linkForm.showError('current_password')" :errors="[linkForm.errorMessage('current_password')]" />
          </Field>
          <DialogFooter>
            <Button
              variant="outline"
              type="button"
              @click="linkOpen = false"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button type="submit">
              {{ t('oauth.bindContinue', { provider: oauth.label(linkTarget ?? '') }) }}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  </Card>
</template>
