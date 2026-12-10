<script setup lang="ts">
/**
 * 用户信息页(NOVA_V1 D3 → APEX_V1 D2 全面化,业主要求②):一个页面,管理员
 * 可看任意用户全景、用户本人可看自己(路由守卫 selfOrAdmin;他人且非 admin → 403)。
 * - 数据双源:管理员视图 = GET /admin/users/{id} 快照(APEX D2 聚合扩列:
 *   ID/密码位/注册 IP/第三方绑定/密钥数/订阅 cycle+price)+ auth-events 时间线 +
 *   近 30 天用量(/admin/usage/summary?user_id,既有能力零新端点);
 *   本人视图 = /auth/me 会话快照(token_version 真实值,拍板 P9)+ 本人面
 *   oauthApi.identities / keysApi.list 两轻量补充;
 * - 本人视图可写(改名 / 换绑 / 改密,均经当前密码确认;弹层单源
 *   `ProfileEditHost`),管理员看他人 = 纯只读投影(零写面,与 `selfOrAdmin` 同口径);
 *   加载失败一律 toast + 中性空态(ZENITH D1/D2 交互终态);
 * - 卡片五分区单列纵排 = 身份(含自助编辑入口) / 钱包 / 第三方登录 /
 *   近 30 天用量(admin) / 登录与安全事件(admin;user_agent 列补呈现,HARMONY D9
 *   事实源早下发)。CLARITY_V1 D6(要求④⑤):双列改单列、账号互联并入本页面、
 *   设置页「账户/安全」两 Tab 的写面迁入本页(本人视图可写,管理员看他人只读)。
 */
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { authApi, gatewayApi, keysApi, usageAdminApi, usersApi } from '@/api'
import type { AdminUserDetail, AuthEventDto, OAuthIdentityDto } from '@/api'
import { CopyButton, OAuthIdentitiesCard } from '@/lib/components'
import { oauthApi } from '@/oauth/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useSessionStore } from '@/stores/session'
import { activeBadge } from '@/lib/status'
import { t, type MessageKey } from '@/locales'
import { EMPTY_VALUE, formatDateTime, formatPercent, localYmd } from '@/lib/format'
import { summaryCallSide, usageFilters } from '@/lib/domain/usage'
import { formatQty } from '@/lib/number'
import { StatCards, type StatItem } from '@/lib/components'
import { KvRow } from '@/lib/components'
import { formatNumber, formatUsd } from '@/lib/money'
import { COL } from '@/lib/columns'
import { EmailVerificationBadge } from '@/lib/components'
import { LoadingOverlay } from '@/lib/components'
import { PageHeader } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { PagerBar } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Empty,
  EmptyHeader,
  EmptyTitle,
} from '@/components/ui/empty'
import { CardSkeleton, TablePanelSkeleton } from '@/lib/components'
import {
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { StackTable } from '@/lib/components'
import { Pencil } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { notifyError } from '@/lib/notify'
import { ProfileEditHost } from '@/lib/components'
import { useProfileEdit } from '@/composables/useProfileEdit'

const route = useRoute()
const session = useSessionStore()
/** CLARITY_V1 D6(要求⑤):改名 / 换绑 / 改密三弹层由 `ProfileEditHost` 承载,本页只触发 */
const { open } = useProfileEdit()

// WO-111 G9-T1(令⑬):双轨 URL —— `/user/:id`(uuid)与 `/id/:username`(id 即
// 用户名)同页;比对键随参数语义分流,本人命中一律走会话快照(零详情请求),
// 管理员看他人按名轨经 GET /admin/users/by-username/{username} 解析。
const routeId = computed(() => (route.params.id != null ? String(route.params.id) : ''))
const routeUsername = computed(() => (route.params.username != null ? String(route.params.username) : ''))
const isSelf = computed(() => {
  const me = session.me
  if (!me) return false
  return routeUsername.value ? me.user.username === routeUsername.value : me.user.id === routeId.value
})
/** 管理员视图 = admin 查看他人;本人视图走会话快照(零详情请求) */
const adminView = computed(() => session.isAdmin && !isSelf.value)
/** 返回目的地按场景分流:管理员看他人回用户管理,本人回使用量。 */
const router = useRouter()
// 管理视图用浏览器返回(零管理路径字面量;NK-07a 用户域禁管理入口);
// 本人视图回用量总览。
const backTo = computed(() => (adminView.value ? undefined : '/usage'))
function back(): void {
  if (adminView.value) router.back()
}

/** 本人视图数据源:会话内 /auth/me 快照(字段与 AdminUserDetail 对齐映射) */
const selfDetail = computed<AdminUserDetail | null>(() => {
  const me = session.me
  if (!me || !isSelf.value) return null
  return {
    user: me.user,
    // APEX_V1 D2(拍板 P9):token_version 真实值(旧 -1 哨兵退役)
    token_version: me.token_version ?? 0,
    password_set: me.password_set ?? true,
    // RHODIUM_V1 D9(业主要求⑨):注册 IP 本人可见 —— 服务端 /auth/me 与
    // GET /admin/users/{id} 同字段同事实源(register 事件行),禁前端造第二份。
    register_ip: me.register_ip ?? null,
    // 第三方/密钥本人面两轻量补充(下方 handles)
    oauth_identities: [],
    key_count: -1,
    // wallet = AdminUserDetail 类型必填(响应镜像;令⑧仅退役其呈现分区,余额事实源仍在会话)
    wallet: { balance: me.balance },
  }
})

const detailHandle = useAsyncData(async (signal) => {
  if (!adminView.value) return selfDetail.value
  return routeUsername.value
    ? usersApi.userByUsername(routeUsername.value, signal)
    : usersApi.user(routeId.value, signal)
})

// 本人登录态刷新后(改名/换绑等)会话快照变化 → 原位换数据(零整页重取)
watch(selfDetail, (v) => {
  if (!adminView.value && v) detailHandle.data.value = v
})

// ── APEX_V1 D2(要求②)本人面补充:第三方绑定(经 OAuth 域 API 面,VANTAGE D9)
//    与密钥数 ──
const selfOauthHandle = useAsyncData<OAuthIdentityDto[]>(async (signal) => {
  if (adminView.value) return []
  return oauthApi.identities(signal)
})
const selfKeysHandle = useAsyncData<number | null>(async (signal) => {
  if (adminView.value) return null
  const page = await keysApi.list(signal)
  return page.keys.length
})

/** 绑定行(双视图同源呈现:admin = 详情聚合 / 本人 = 域端点;字段集经 VO-07 单源同形) */
const identities = computed<OAuthIdentityDto[]>(() =>
  adminView.value
    ? detailHandle.data.value?.oauth_identities ?? []
    : selfOauthHandle.data.value ?? [],
)
const keyCount = computed<number | null>(() => {
  if (adminView.value) return detailHandle.data.value?.key_count ?? null
  return selfKeysHandle.data.value ?? null
})

// ── 近 30 天用量(RHODIUM_V1 D9,业主要求⑨:**两视图都有**,不再按身份少一卡)──
// 管理员 = /admin/usage/summary?user_id(既有能力);本人 = /v1/usage/summary 同区间。
// 两轨都是服务端合法读面,零越权、零新端点。
const dayOffset = (n: number): string => {
  const d = new Date()
  d.setDate(d.getDate() + n)
  return localYmd(d)
}
// WO-111 G9-T1:按名轨的管理端目标 id —— id 路径 = 路由参数;username 路径 =
// 详情就位后回填(未就位先落空,零伪请求,回填后由下方 watch 重跑两读)。
const adminTargetId = computed(() =>
  adminView.value ? (routeId.value || detailHandle.data.value?.user.id || '') : '')
const usageHandle = useAsyncData(async (signal) => {
  const dateFrom = dayOffset(-29)
  const dateTo = dayOffset(0)
  if (adminView.value) {
    const uid = adminTargetId.value
    if (!uid) return null
    // WO-151(业主令②):缺省方向 = all;KPI 消费 total 腿(调用侧全量)。
    return usageAdminApi.usageSummary(
      { ...usageFilters({ userId: uid, dateFrom, dateTo }), direction: 'all' },
      signal,
    )
  }
  // DA-04:本人面此前零 tz(近 30 天窗按 UTC 切日),与管理员面同一视图却两条轨
  // —— 参集单源的漏网之鱼;现两侧都吃 usageFilters(含切换点日程)
  return gatewayApi.usageSummaryRange(usageFilters({ dateFrom, dateTo }), signal)
})

// ── 安全事件时间线(RHODIUM D9 要求⑨:本人面经 /auth/me/auth-events,同投影同形状)──
const eventsPage = ref(1)
const eventsPageSize = ref(10)
const eventsHandle = useAsyncData(async (signal) => {
  if (adminView.value) {
    const uid = adminTargetId.value
    if (!uid) return null
    return usersApi.authEvents(uid, eventsPage.value, eventsPageSize.value, signal)
  }
  return authApi.meAuthEvents(eventsPage.value, eventsPageSize.value, signal)
})
watch([eventsPage, eventsPageSize], () => { void eventsHandle.run() })
// WO-111 G9-T1:按名轨详情就位 → 目标 id 回填,重跑用量与安全事件两读
watch(adminTargetId, (v, old) => {
  if (v && v !== old) {
    void usageHandle.run()
    void eventsHandle.run()
  }
})

// OBSIDIAN_V1 D9:读失败一律走反馈单源(去重/时长/稳定码归一),
// 禁各页自拼 toast.error(apiErrorMessage(e))(旧形态绕过 notify.ts)。
watch(detailHandle.error, (e) => { if (e) notifyError(e) })
watch(eventsHandle.error, (e) => { if (e) notifyError(e) })
watch(selfOauthHandle.error, (e) => { if (e) notifyError(e) })
watch(usageHandle.error, (e) => { if (e) notifyError(e) })

const detail = computed(() => detailHandle.data.value)
// WO-151(业主令②):缺省(all)响应 = 三向 + total 信封;KPI 消费 total 腿
// (调用侧全量 = 消费 + own,生产行不计防双计)。
const usage = computed(() => {
  const v = usageHandle.data.value
  return v ? summaryCallSide(v) : undefined
})

// GALLIUM_V1 D11.5(V-015④):近 30 天用量四卡统一走 StatCards 单源形态,
// 手搓 grid 卡退役(与 ProviderModelsPage 同判例:零第二实现)
const usageKpis = computed<StatItem[]>(() => [
  { label: t('usageKpi.kpiRequests'), value: formatQty(usage.value?.calls) },
  { label: t('usageKpi.kpiTokens'), value: formatQty(usage.value?.total_tokens) },
  { label: t('usageKpi.kpiSuccessRate'), value: formatPercent(usage.value?.success_rate ?? 0) },
  { label: t('userProfile.cost'), value: formatUsd(usage.value?.cost ?? 0) },
])
const events = computed(() => eventsHandle.data.value?.events ?? [])
const eventsTotal = computed(() => eventsHandle.data.value?.total ?? 0)

const EVENT_KEYS: Record<AuthEventDto['event'], MessageKey> = {
  register: 'authEvent.register',
  login: 'authEvent.login',
  login_failed: 'authEvent.loginFailed',
  oauth_login: 'authEvent.oauthLogin',
  password_changed: 'authEvent.passwordChanged',
  email_changed: 'authEvent.emailChanged',
  username_changed: 'authEvent.usernameChanged',
}
const eventLabel = (e: AuthEventDto['event']): string => t(EVENT_KEYS[e] ?? 'authEvent.login')

/** 角色徽标(自我/初始管理员口径与 UsersPage 一致,零硬编码判定) */
const roleBadge = computed(() => {
  const u = detail.value?.user
  if (!u) return null
  if (u.is_initial_admin) return t('users.initialAdmin')
  return u.is_admin ? t('settings.roleAdmin') : t('settings.roleUser')
})

/** APEX D2:唯一 ID 复制(信息页是 ID 的唯一呈现地)。UNQUADUNIUM_V1 令②:
 *  复制钮走 `CopyButton` 工厂(计时器随作用域停 + Copy⇄Check 变形 + 吐司单源)。 */

</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('userProfile.title')"
      :loading="detailHandle.loading.value && !detailHandle.loadedOnce.value"
      :back-to="backTo"
      :on-back="adminView ? back : undefined"
    />

    <!-- 首载骨架;只读页零写操作 -->
    <div
      v-if="detailHandle.phase.value === 'loading'"
      class="grid gap-6 md:grid-cols-2"
    >
      <CardSkeleton v-for="i in 4" :key="i" :rows="3" />
    </div>

    <template v-else-if="detail">
      <!-- IRIDIUM D11(业主要求⑪):定长板块并排、不定长板块独占一行。
           规则 = 「行数可无限增长的段」(第三方登录 = 绑定平台数;近 30 天用量含图表,
           与下方安全事件时间线同档)一律 `md:col-span-2`,其余定长段两两并排。
           取 `md:` 视口档而非 `@container`(同 LUMEN D6 `form-row` 的理由:弹层/Portal
           无 `@container/main` 祖先;且页级栅格不入列档面 ⇒ 无需 columns.ts 登记)。
           旧 CLARITY D6 全页单列的成因仍在:双列等高栅格把不定长邻卡拉伸出大片留白 ⇒
           本轮不是回退那条判断,而是用「跨列」把该判断变成布局约束本身。 -->
      <div class="grid gap-6 md:grid-cols-2">
        <!-- ① 身份卡(APEX D2:唯一 ID / 密码位 / 注册 IP) -->
        <Card>
          <CardHeader>
            <CardTitle>
              {{ t('userProfile.sectionIdentity') }}
            </CardTitle>
          </CardHeader>
          <CardContent class="flex flex-col gap-3 text-sm">
            <KvRow :label="t('users.columnUsername')">
              <span class="font-mono font-medium break-all">{{ detail.user.username }}</span>
              <!-- CLARITY_V1 D6(要求⑤):改名入口自设置页 account Tab 迁入本行 -->
              <Button
                v-if="!adminView"
                variant="ghost"
                size="icon-xs"
                data-testid="profile-edit-username"
                :aria-label="t('settings.editUsername')"
                @click="open('username')"
              >
                <MorphIcon :icon="Pencil" reducedMotion="user" />
              </Button>
            </KvRow>
            <KvRow :label="t('userProfile.userId')">
              <span class="font-mono text-xs">{{ detail.user.id }}</span>
              <CopyButton
                :text="detail.user.id"
                size="icon-xs"
                label-key="userProfile.userId"
              />
            </KvRow>
            <KvRow :label="t('users.columnEmail')">
              <!-- LUMEN D8:邮箱 = 不可预测长值(V25 flex 档)⇒ 走省略件,禁无声裁切 -->
              <TruncatedText
                class="font-mono"
                :text="detail.user.email ?? EMPTY_VALUE"
              />
              <EmailVerificationBadge
                :email="detail.user.email"
                :verified="detail.user.email_verified"
              />
              <!-- CLARITY_V1 D6(要求⑤):换绑/绑定邮箱入口自设置页迁入本行
                   (ATLAS D4:未绑定态同一弹层即「绑定邮箱」入口) -->
              <Button
                v-if="!adminView"
                variant="ghost"
                size="icon-xs"
                data-testid="profile-edit-email"
                :aria-label="detail.user.email ? t('settings.editEmail') : t('settings.bindEmail')"
                @click="open('email')"
              >
                <MorphIcon :icon="Pencil" reducedMotion="user" />
              </Button>
            </KvRow>
            <KvRow :label="t('settings.role')">
              <Badge :variant="detail.user.is_admin ? 'default' : 'secondary'">
                {{ roleBadge }}
              </Badge>
            </KvRow>
            <KvRow :label="t('common.status')">
              <!-- PINNACLE_V1 D6·F8:启用态徽标单源(status.ts activeBadge) -->
              <Badge :variant="activeBadge(detail.user.is_active).variant" :class="activeBadge(detail.user.is_active).class">
                {{ activeBadge(detail.user.is_active).label }}
              </Badge>
            </KvRow>
            <KvRow :label="t('userProfile.passwordState')">
              <Badge :variant="detail.password_set ? 'secondary' : 'outline'">
                {{ detail.password_set ? t('userProfile.passwordSet') : t('userProfile.passwordUnset') }}
              </Badge>
              <!-- CLARITY_V1 D6(要求⑤):自助改密自设置页 security Tab 迁入本行;
                   AURUM D8:无密码账号此处即「首次设密(免验当前密码)」入口 -->
              <Button
                v-if="!adminView"
                variant="outline"
                size="xs"
                data-testid="profile-edit-password"
                @click="open('password')"
              >
                {{ detail.password_set ? t('settings.changePassword') : t('oauth.setPassword') }}
              </Button>
            </KvRow>
            <KvRow :label="t('userProfile.createdAt')">
              <span class="tabular-nums">{{ formatDateTime(detail.user.created_at) }}</span>
            </KvRow>
            <!-- APEX D2 + RHODIUM D9(要求⑨):注册 IP = auth_events register 单查;
                 指标行**恒在**,无值显中性占位(旧形态按身份/空值删行 = 少指标)。 -->
            <KvRow :label="t('userProfile.registerIp')">
              <TruncatedText
                class="font-mono text-xs"
                :text="detail.register_ip ?? EMPTY_VALUE"
              />
            </KvRow>
            <!-- LUMEN D8+D10(业主要求⑦⑨):时间与 IP 是**两个独立指标**,旧形态把
                 `(IP)` 内联进时间值轨 ⇒ 19 字时间 + 最长 IPv6 合力把标签挤成竖排。
                 现各自成名成行;IP 属不可预测长值 ⇒ 省略件看全值。 -->
            <KvRow :label="t('users.columnLastLogin')">
              <span class="tabular-nums">{{ formatDateTime(detail.user.last_login_at) }}</span>
            </KvRow>
            <KvRow :label="t('userProfile.lastLoginIp')">
              <TruncatedText
                class="font-mono text-xs"
                :text="detail.user.last_login_ip ?? EMPTY_VALUE"
              />
            </KvRow>
            <KvRow :label="t('users.columnTokenVersion')">
              <span class="tabular-nums">v{{ detail.token_version }}</span>
            </KvRow>
            <!-- CLARITY_V1 D6(要求④):密钥计数自原「第三方与密钥」卡迁入身份卡
                 (该卡已并为单一「第三方登录」段,计数与之无亲和性,与账号事实同列才对) -->
            <KvRow :label="t('userProfile.keyCount')">
              <span class="font-medium tabular-nums">{{ keyCount == null || keyCount < 0 ? EMPTY_VALUE : formatNumber(keyCount) }}</span>
              <Button
                v-if="!adminView"
                variant="outline"
                size="xs"
                as-child
              >
                <RouterLink to="/keys">{{ t('settings.openKeysPage') }}</RouterLink>
              </Button>
            </KvRow>
            <!-- 业主令③:余额 = 身份卡内参数行,不新开板块(数据已在 /auth/me 与详情聚合)。 -->
            <KvRow :label="t('wallet.balance')">
              <span class="font-medium tabular-nums">{{ formatUsd(detail.wallet.balance) }}</span>
            </KvRow>
          </CardContent>
        </Card>

        <!-- UNTRITRIUM 批2(令⑧):钱包卡整卡移除 —— 余额/流水唯一住址 = 钱包页 -->

        <!-- ③ 第三方登录(CLARITY_V1 D6,业主要求④):账号互联整块并入本页、单列、
             更名「第三方登录」。旧形态 = 外层卡再套 OAuthIdentitiesCard 的内层卡
             (双卡头双边框 + 两个标题键漂移源),且本人视图在此只读、绑定动作全在
             `/connections` 独立页 = 与本页功能冲突。此后唯一实现 = OAuthIdentitiesCard:
             标题单源 `oauth.thirdPartyTitle`(四语已作「第三方登录」),
             本人 = 交互态(自取 directory,可绑/可解/可刷新档案),
             管理员看他人 = 只读态(吃详情聚合,VO-07 与本人出参同形)。 -->
        <OAuthIdentitiesCard
          class="md:col-span-2"
          :readonly="adminView"
          :identities="identities"
          :password-set="detail.password_set"
        />

        <!-- ④ 近 30 天用量卡(APEX D2 新;RHODIUM D9 要求⑨:**两视图都有**,
             管理员走 /admin/usage/summary?user_id,本人走 /v1/usage/summary 同区间) -->
        <Card class="md:col-span-2">
          <CardHeader>
            <CardTitle>
              {{ t('userProfile.sectionUsage30') }}
            </CardTitle>
          </CardHeader>
          <CardContent class="relative flex flex-col gap-3 text-sm">
            <StatCards
              :items="usageKpis"
              :loading="usageHandle.phase.value === 'loading'"
              :skeleton-count="usageKpis.length || 5"
            />
            <LoadingOverlay :active="usageHandle.loadedOnce.value && usageHandle.loading.value" />
          </CardContent>
        </Card>
      </div>

      <!-- ⑤ 安全局:事件时间线(APEX D2:user_agent 列补呈现;RHODIUM D9 要求⑨
           本人亦可见 —— 走 /auth/me/auth-events,与管理员面同投影) -->
      <Card>
        <CardHeader>
          <CardTitle>
            {{ t('userProfile.sectionSecurity') }}
          </CardTitle>
        </CardHeader>
        <CardContent class="relative flex flex-col gap-3 text-sm">
          <div
            v-if="eventsHandle.phase.value === 'loading'"
            class="flex flex-col gap-2"
          >
            <TablePanelSkeleton bare :rows="3" :toolbar="false" :pager="false" />
          </div>
          <!-- COPERNICIUM S02 顺带整改:裸 Empty 入卡容器(EX-02a 令⑦卡片化) -->
          <Card v-else-if="events.length === 0">
            <CardContent class="py-8">
              <Empty>
                <EmptyHeader>
                  <EmptyTitle>{{ t('userProfile.eventsEmpty') }}</EmptyTitle>
                </EmptyHeader>
              </Empty>
            </CardContent>
          </Card>
          <template v-else>
            <!-- STRATUM D13(要求⑪):外层 `data-hscroll overflow-x-auto` 删除 = 双横滚宿主
                 病灶(与 UsageAdminPage 同型)。旧形态下 StackTable 的容器查询量到的是
                 **展开后的**表宽,窄卡也判「桌面档」出真表 ⇒ 时间列被压到实宽之外(+13px 溢出),
                 且 [vi] 表格零容忍被外层滚动区掩护过去。横滚唯一宿主 = 官方 table-container。 -->
            <StackTable>
                <TableHeader>
                  <TableRow>
                    <TableHead :class="COL.badge.cls" data-col-display="identity">{{ t('userProfile.eventType') }}</TableHead>
                    <!-- m01 [iii]:卡片档 datetime 裸文本半宽格装不下 19 字时间戳墨宽
                         ⇒ 卡片档独占整行(multi);表格档宽度零扰动(V25 可预测列不挂省略件)。 -->
                    <TableHead :class="COL.datetime.cls" data-col-display="multi">{{ t('userProfile.eventTime') }}</TableHead>
                    <TableHead :class="COL.text.cls">{{ t('userProfile.eventIp') }}</TableHead>
                    <TableHead :class="COL.text.cls">{{ t('userProfile.eventDetail') }}</TableHead>
                  </TableRow>
                </TableHeader><TableBody>
                  <TableRow
                    v-for="ev in events"
                    :key="ev.id"
                  >
                    <TableCell :class="COL.badge.cls">
                      <Badge
                        :variant="ev.event === 'login_failed' ? 'destructive' : 'secondary'"
                      >
                        {{ eventLabel(ev.event) }}
                      </Badge>
                    </TableCell>
                    <TableCell :class="COL.datetime.cls">
                      {{ formatDateTime(ev.created_at) }}
                    </TableCell>
                    <!-- NIOBIUM D6(V124):IPv6 是不可预测长值 ⇒ 走省略件而非无声裁切
                         (同页 :345/:357 已是此形;本条由 metrics.spec 的 V25 对偶判据抓出) -->
                    <TableCell :class="COL.text.cls + ' font-mono text-md'">
                      <TruncatedText :text="ev.ip || EMPTY_VALUE" />
                    </TableCell>
                    <!-- OBSIDIAN_V2 D1(要求①):UA 由独立列降为详情副行
                         (5 列 1112px → 4 列 688px,落进 896px 堆叠预算)。
                         LUMEN D10(要求⑨):事件详情与 UA 是两个独立指标 ⇒ 各成名;
                         宽档名隐藏(与 `data-col-label` 对称),窄档自动显名。 -->
                    <TableCell :class="COL.text.cls + ' text-muted-foreground text-xs'">
                      <KvRow :label="t('userProfile.eventDetail')">
                        <TruncatedText :text="ev.detail || EMPTY_VALUE" />
                      </KvRow>
                      <KvRow
                        v-if="ev.user_agent"
                        label="UA"
                      >
                        <TruncatedText :text="ev.user_agent" />
                      </KvRow>
                    </TableCell>
                  </TableRow>
                </TableBody>
              </StackTable>
            <div class="mt-4">
              <PagerBar
                v-model:page="eventsPage"
                v-model:page-size="eventsPageSize"
                :total="eventsTotal"
                :persist-page-size="false"
              />
            </div>
            <LoadingOverlay :active="eventsHandle.loadedOnce.value && eventsHandle.loading.value" />
          </template>
        </CardContent>
      </Card>
    </template>

    <!-- WO-111 G9-T1(令⑬):按名解析 404(查无此人/已删)中性空态 —— 旧形态
         静默空白,不符四相终态律(V113 同律);只读页零写面,重试即重取。 -->
    <!-- COPERNICIUM S02 顺带整改:裸 Empty 入卡容器(EX-02a;S01 G9-T1 404 空态收编) -->
    <Card v-else>
      <CardContent class="py-10">
        <Empty>
          <EmptyHeader>
            <EmptyTitle>{{ t('userProfile.userNotFound') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
      </CardContent>
    </Card>

    <!-- CLARITY_V1 D6(要求⑤):改名 / 换绑邮箱 / 改密三弹层宿主,仅本人视图
         (管理员看他人 = 纯只读投影,零写面,与路由守卫 selfOrAdmin 同口径) -->
    <ProfileEditHost v-if="!adminView" />
  </div>
</template>
