<script setup lang="ts">
// OAuth 提供方**列表**(GRANITE D13 引入;APEX D7 双源;VANTAGE D8 绑定面;
// **CHROMA_V1 D5 业主要求⑤「浏览和编辑分离:列表仅展示列表」**)。
//
// 旧形态把「输入框 + 开关 + 删除 + 绑定」焊在同一张卡里(每平台一枚 bordered 卡,
// 里面坐 client_id / client_secret / 逐声明字段的 Input)⇒ 列表即表单:
// ① 读不清(一屏只放得下两三个平台),② 易误改(整表常驻可编辑态),
// ③ 加载期对每个 `has_secret` 平台**eager reveal**(N 次解密请求,且无竞态守卫)。
// 现在本件只读:一平台一行;凭据与参数改动一律去专属编辑页
// (`/console/oauth/:provider/edit`),reveal 也随之从「列表加载期」移到「打开编辑器时」。
//
// 边界不回退的部分:后端 `GET /admin/oauth-providers` 仍是**声明驱动**(内置 ∪ 自建,
// 零平台具名 ⇒ 审计 N5);`is_enabled` 仍是合成态(DB ∧ secret ∧ registry),
// 故行内启停走 `mergeToggleSnapshot` 以请求意图为准(ZENITH D16 / NEXUS D1)。
import { EllipsisVertical, Pencil, Plus, Trash2, Users } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { notifyError, notifySuccess } from '@/lib/notify'
import { mergeToggleSnapshot, oauthProvidersApi } from '@/api'
import type { OAuthProviderAdminDto } from '@/api'
import { t } from '@/locales'
import { COL } from '@/lib/columns'
import { useAsyncData } from '@/composables/useAsyncData'
import { useConfirm } from '@/composables/useConfirm'
import OAuthProviderIcon from '@/components/oauth/OAuthProviderIcon.vue'
import StackTable from '@/components/app/StackTable.vue'
import TablePanelSkeleton from '@/components/app/TablePanelSkeleton.vue'
import TruncatedText from '@/components/app/TruncatedText.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Switch } from '@/components/ui/switch'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'

const providers = ref<OAuthProviderAdminDto[]>([])
const busy = ref<string | null>(null)
const router = useRouter()
const { ask } = useConfirm()

function editPath(provider: string): string {
  return `/console/oauth/${encodeURIComponent(provider)}/edit`
}

/**
 * 本卡句柄只承 loading/error/竞态三态(列表本体留本地 `providers`:行级改经
 * splice/push 直改,不走快照回写 ⇒ 无 arrayKey 可言,ST-06 的类型层也会拒绝一个
 * 指向 boolean 载荷的键名)。`immediate:false` + onMounted = 单一发意在挂载时取数,
 * 缺了它就会在 setup 与 onMounted 各发一次(前一次立刻被自己 abort)。
 */
const loadHandle = useAsyncData(async (signal) => {
  providers.value = await oauthProvidersApi.oauthProviders(signal)
  return true
}, { immediate: false })

onMounted(() => void loadHandle.run())

async function toggle(p: OAuthProviderAdminDto, enabled: boolean) {
  busy.value = p.provider
  try {
    const updated = await oauthProvidersApi.updateOauthProvider(p.provider, { is_enabled: enabled })
    replaceProvider(mergeToggleSnapshot(updated, 'is_enabled', enabled))
    // SUMMIT D3(业主要求③):声明面变化即刷公共配置 → 登录页按钮零刷新
    notifySuccess('oauth.admin.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = null
  }
}

function replaceProvider(updated: OAuthProviderAdminDto) {
  const i = providers.value.findIndex(x => x.provider === updated.provider)
  if (i >= 0) providers.value.splice(i, 1, updated)
  else providers.value.push(updated)
}

// ── BERKELIUM_V1 D4(第九十四次业主令③):创建面迁**独立页面**(禁对话框)──
// 命名同步去病句(「新建自建 OAuth 平台」→「新建 OAuth 平台」);图标 URL 在
// 创建/编辑两页均可配置(管理面第二来源;公开登录面按 V238 维持本地兜底)。
function goCreate(): void {
  void router.push('/console/oauth/providers/new')
}

// IRIDIUM D10(业主要求⑩):绑定账号列表独立页已随 UNTRISEPTIUM_V1 令③退役
// (按绑定筛选收敛到用户管理列表 `/console/users?oauth_provider=…`)。
// 本卡只留「一平台一行」+ 行菜单;行点击 = 进编辑页,删除收进「更多」。

async function remove(p: OAuthProviderAdminDto) {
  const ok = await ask({
    title: t('oauth.admin.deleteTitle', { name: p.display_name }),
    body: t('oauth.admin.deleteBody'),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (!ok) return
  busy.value = p.provider
  try {
    await oauthProvidersApi.deleteOauthProvider(p.provider)
    providers.value = providers.value.filter(x => x.provider !== p.provider)
    notifySuccess('oauth.admin.deleted')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = null
  }
}
</script>

<template>
  <!-- OSMIUM D13(通用设置上移)后的**稳定锚**:e2e 不再靠「卡内文字含第三方平台 + .first()」
       认这张卡 —— 页面顺序一变,`.first()` 就会选中另一张同词卡(j21 首跑即因此红)。 -->
  <Card data-testid="oauth-providers-card">
    <!-- CHROMA/IRIDIUM D8(业主要求⑧):右侧动作必须走官方 `CardAction` 槽。
         `CardHeader` 基座是 **grid**,旧写法只补 `flex-row`(属 flex-direction 组,
         twMerge 不判与 `grid` 的冲突)⇒ display 仍是 grid、单隐式列 + 默认
         `justify-self: stretch` ⇒ 按钮被拉到整卡内容宽(业主所见「无限拉长」)。
         `CardAction` 同时激活基座的 `has-data-[slot=card-action]:grid-cols-[1fr_auto]`
         并自带 `justify-self-end` —— 零自定义 class 即正确。 -->
    <CardHeader>
      <CardTitle>{{ t('oauth.admin.title') }}</CardTitle>
      <CardAction>
        <Button
          size="sm"
          @click="goCreate"
        >
          <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
          {{ t('oauth.admin.addProvider') }}
        </Button>
      </CardAction>
    </CardHeader>
    <CardContent class="flex flex-col gap-4">
      <TablePanelSkeleton
        v-if="loadHandle.phase.value === 'loading'"
        bare
        :gap="4"
        :rows="6"
        :toolbar="false"
        :pager="false"
      />
      <Empty v-else-if="providers.length === 0">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <MorphIcon :icon="Users" reducedMotion="user" />
          </EmptyMedia>
          <EmptyTitle>{{ t('oauth.admin.empty') }}</EmptyTitle>
        </EmptyHeader>
      </Empty>
      <!-- CHROMA D5(要求⑤):本件零输入控件 —— 行只读,编辑在专属页 -->
      <StackTable v-else>
        <TableHeader>
          <TableRow>
            <TableHead :class="COL.name.cls" data-col-display="identity">
              {{ t('oauth.admin.provider') }}
            </TableHead>
            <TableHead :class="COL.badge.cls">
              {{ t('oauth.admin.kind') }}
            </TableHead>
            <TableHead :class="COL.badge.cls">
              {{ t('oauth.admin.credential') }}
            </TableHead>
            <TableHead :class="COL.state.cls">
              {{ t('metrics.status') }}
            </TableHead>
            <TableHead :class="COL.action.cls" />
          </TableRow>
        </TableHeader>
        <TableBody>
          <TableRow
            v-for="p in providers"
            :key="p.provider"
            class="cursor-pointer"
            :data-testid="`oauth-row-${p.provider}`"
            @click="router.push(editPath(p.provider))"
          >
            <TableCell :class="COL.name.cls">
              <div class="flex min-w-0 items-center gap-2">
                <OAuthProviderIcon
                  :icon-key="p.icon_key"
                  :icon-url="p.icon_url"
                  :provider="p.provider"
                  :label="p.display_name"
                  size="size-5"
                />
                <TruncatedText
                  class="font-medium"
                  :text="p.display_name"
                />
                <span
                  v-if="p.provider !== p.display_name"
                  class="min-w-0 truncate font-mono text-xs text-muted-foreground"
                >
                  {{ p.provider }}
                </span>
              </div>
            </TableCell>
            <TableCell :class="COL.badge.cls">
              <Badge
                v-if="p.kind === 'custom'"
                variant="outline"
              >
                {{ t('oauth.admin.customBadge') }}
              </Badge>
              <Badge
                v-else
                variant="secondary"
              >
                {{ t('oauth.admin.builtinBadge') }}
              </Badge>
            </TableCell>
            <TableCell :class="COL.badge.cls">
              <!-- 凭据态是只读事实(密文零回显;明文回看在编辑页) -->
              <Badge
                :variant="p.configured ? 'secondary' : 'outline'"
                :class="p.configured ? '' : 'text-warning-foreground'"
              >
                {{ p.configured ? t('oauth.admin.configured') : t('oauth.admin.unconfigured') }}
              </Badge>
            </TableCell>
            <TableCell :class="COL.state.cls">
              <Switch
                :model-value="p.is_enabled"
                :disabled="busy === p.provider"
                :aria-label="t('oauth.admin.toggleAria', { name: p.display_name })"
                @click.stop
                @update:model-value="(v: boolean) => toggle(p, v)"
              />
            </TableCell>
            <!-- IRIDIUM D10(业主要求⑩):编辑/删除收进「更多」(ProvidersPage 同一
                 行菜单范式);行点击 = 编辑页(令③:绑定列表页退役)。
                 **ZINC_V1 D1(v3.1 尾带)连带**:富余全落末列 ⇒ 本列在宽容器下最宽,
                 若把 `@click.stop` 挂**整格**,行中段(常态落点)就整片不可点。
                 stop 只该挂**控件**(触发钮),不该挂整格。 -->
            <TableCell :class="COL.action.cls">
              <DropdownMenu>
                <DropdownMenuTrigger as-child>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    :aria-label="t('common.moreActions')"
                    :data-testid="`oauth-more-${p.provider}`"
                    @click.stop
                  >
                    <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <DropdownMenuItem
                    :data-testid="`oauth-edit-${p.provider}`"
                    @click="router.push(editPath(p.provider))"
                  >
                    <MorphIcon :icon="Pencil" reducedMotion="user" />
                    {{ t('oauth.admin.editAction') }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    v-if="p.kind === 'custom'"
                    variant="destructive"
                    :disabled="busy === p.provider"
                    :data-testid="`oauth-delete-${p.provider}`"
                    @click="remove(p)"
                  >
                    <MorphIcon :icon="Trash2" reducedMotion="user" />
                    {{ t('common.delete') }}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </TableCell>
          </TableRow>
        </TableBody>
      </StackTable>


    </CardContent>
  </Card>
</template>
