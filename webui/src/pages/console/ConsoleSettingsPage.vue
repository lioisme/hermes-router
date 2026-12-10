<script setup lang="ts">
import { KeyRound } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, onMounted, reactive, ref, type Ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { notifyError, notifySuccess } from '@/lib/notify'
import { useSettingsBounds, type NumericField } from '@/composables/useSettingsBounds'
import { SETTINGS_KEYS, settingsApi, type CommunityGroupDto, type SettingsNumericKey } from '@/api'
import { CARD_W, SWITCH_GROUP } from '@/lib/cards'
import { SettingsSwitchRow } from '@/lib/components'
import { useBrandStore } from '@/stores/brand'
import { usePublicConfigStore } from '@/stores/public-config'
import { t, type MessageKey } from '@/locales'
import { toHex6 } from '@/lib/color'
import { PageHeader } from '@/lib/components'
import { NumberInput } from '@/lib/components'
import {
  BillingHoldCard,
  DataMaintenanceCard,
  DebugCaptureCard,
  IngressLinesCard,
  FooterSettingsCard,
  LegalSettingsCard,
  ReservedUsernamesCard,
  SettingsGroup,
} from '@/lib/components'
import { Alert, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Skeleton } from '@/components/ui/skeleton'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { useTabView } from '@/composables/useTabView'

/**
 * PORTAL_V1 §6.4:系统设置(运行时全局参数;保存后立即生效)。
 * ZENITH D15:原单页六 Tab 拆为分区子页(/console/settings/:section),
 * 本组件退化为「分区壳」—— 按路由参数渲染对应卡片段落;状态、加载与保存
 * 函数零搬迁(分区共用同一份 settings 快照回填与保存纪律:快照回填 + toast)。
 * 立项时六分区;UNBIHEXIUM D3 mail 分区退役后为五分区;WO-164 令⑨按领域/功能
 * 重组为七分区:站点/账号/API/推理/计费/数据/法务。
 */
// ZENITH D15:分区路由段(与 router/index.ts、AppSidebar 保持同一口径;
// 声明序 = 页题/侧栏展示序)
type SettingsSection = 'site' | 'auth' | 'api' | 'inference' | 'billing' | 'data' | 'legal'
// S06(G7,附录 I F10):「提供商官网」死分区清退 —— WO-122 令④删覆写注册表后
// 模板分支已拆,本清单残留项 = 幽灵 Tab(点击空白);官网现住实例配置页。
// UNBIHEXIUM_V1 D3(业主令③):mail 分区退役 —— 邮件能力开关与邮箱准入策略
// 迁入邮件中心 policy 页签(`MailPolicyCard`)。
// WO-164 令⑨:branding→site / identity→auth,新增 billing/legal。
const SETTINGS_SECTIONS: readonly string[] = ['site', 'auth', 'api', 'inference', 'billing', 'data', 'legal']

const route = useRoute()
const router = useRouter()
// SUMMIT_V1 D3(业主要求③):公共配置失效总线句柄(品牌/开关写成功后即刷,
// 侧栏品牌、document.title、登录注册页、路由守卫零刷新联动)
const brand = useBrandStore()
// BROMINE_V1 D8（令⑨）：分区 Tab = 同界面视图；`?view=` 仅深链镜像（replace 无历史）。
const { tab: section } = useTabView<SettingsSection>(SETTINGS_SECTIONS as readonly SettingsSection[], 'site')
// ACTINIUM_V1 D10（第八十八次业主令⑦）：未知分区归一的**责任位在本页**。
// WO-164:旧段 branding/identity 一次性重定向到新段(书签不失效);非法值回落 site。
const LEGACY_SECTIONS: Record<string, SettingsSection> = { branding: 'site', identity: 'auth' }
const RAW_SECTION = route.query.view
if (typeof RAW_SECTION === 'string') {
  if (LEGACY_SECTIONS[RAW_SECTION]) {
    void router.replace({ query: { ...route.query, view: LEGACY_SECTIONS[RAW_SECTION] } })
  }
  else if (!SETTINGS_SECTIONS.includes(RAW_SECTION)) {
    void router.replace({ query: { ...route.query, view: 'site' } })
  }
}
/** RECTIFY_V3 D6:功能开关(注册/登录;邮箱两开关迁邮件中心 MailPolicyCard) */
const loading = ref(true)
const saving = ref(false)
const maxKeysSaved = ref<number>(10) // 服务端最近真值 = 「未改动」判据的基线(与编辑缓冲 maxKeysText 分立)
const maxKeys = ref<number | undefined>(10)
const maxKeysTouched = ref(false)
const updatedAt = ref<string>('')
// PORTAL_V3 D10:API 密钥前缀(默认 sk;仅影响此后生成的密钥)
const apiKeyPrefix = ref('sk')
const apiKeyPrefixText = ref('sk')
const prefixTouched = ref(false)
const prefixSaving = ref(false)
// STRATUM_V1 D8(业主要求⑦):对外推理线路(origin 清单;与协议方言腿正交)
// 四开关(回显规范 D2:加载即回填当前值)
const registrationEnabled = ref(true)
const inviteEnabled = ref(false)
const inviteRequired = ref(false)
// OPAL_V1 D4:公开门户首页总闸(063 播种 true = 出厂开放)
const landingEnabled = ref(true)
const loginPasswordEnabled = ref(true)
// 业主令②:邮箱验证码登录(默认停用)
const emailOtpLoginEnabled = ref(false)
// CALIBER_V1 D7:协议转换开关(默认停用)
const protocolConversionEnabled = ref(false)
// WO-141 令⑤:响应压缩开关(gzip/brotli;默认启用)
const responseCompressionEnabled = ref(true)
// CADMIUM_V1 R8:上游身份回显(推理分区;缺省停用 = 上游身份属经营信息)
const exposeUpstreamModel = ref(false)
// MOLYBDENUM_V1 D18:公开用量分析面总闸(缺省启用 = 使用热度对全体登录用户可见)
const usageAnalyticsPublic = ref(true)
// OPAL_V1 D6/D7:公网开放面两总闸(063 播种 false 出厂关;开 ⇒ 匿名可达面)
const ecosystemPublic = ref(false)
const rankingsPublic = ref(false)
// STRONTIUM_V1 D6:模型列表免鉴权总闸(071 播种 false;开 ⇒ /v1/models 匿名可达)
const modelsPublic = ref(false)
// STRONTIUM_V1 D14:网站图标 URL(空串 = 项目出厂图标)
const siteAvatarUrl = ref('')
const siteAvatarUrlSaved = ref('')
// 令①(第一百一十九次):社群群组(QQ / Telegram / 其他;空 = 顶栏不出现群组菜单)
const communityGroups = ref<CommunityGroupDto[]>([])
const communityGroupsSaved = ref('[]')
// OBSIDIAN_V2 要求⑩:第三方账号解绑总闸(预置关闭;管理员可自行停用/启用)
const oauthUnbindEnabled = ref(false)
// SEABORGIUM_V1 D5(令⑤):OAuth 建号总闸(与站内注册门解耦,HARMONY D8;缺省开)
// —— 补齐系统设置「身份与安全」分区缺失的开关(此前仅在 OAuth 治理页有 UI)。
const oauthSignupEnabled = ref(true)
// SUMMIT_V1 D1:rate_limit_rpm/tpm 系统默认速率卡退役(限额唯一事实源 = 订阅计划)
// HARMONY_V1 D9:auth 面 per-IP 节流(0 = 不限,缺省 30)
const authRateRpmSaved = ref<number>(30) // 同 maxKeysSaved:基线 ≠ 编辑缓冲
const authRateRpm = ref<number | undefined>(30)
const authRateSaving = ref(false)
// HARMONY_V1 D9:auth 面 per-IP 节流(AURORA_V1 D2:归入「身份与安全」分区;
// HORIZON_V1 D5:域 = 服务端 bounds)

// APOGEE_V1 D4.3:JWT 会话 TTL(后端逐请求读取;改后新签发即生效,即时登出与 TTL 正交)
const jwtAccessTtl = ref<number | undefined>(900)
const jwtRefreshTtl = ref<number | undefined>(604800)
const jwtTtlSaving = ref(false)
const JWT_TTL_FIELDS: NumericField[] = [
  { value: jwtAccessTtl, key: SETTINGS_KEYS.jwtAccessTtlSecs },
  { value: jwtRefreshTtl, key: SETTINGS_KEYS.jwtRefreshTtlSecs },
]

async function saveJwtTtl() {
  if (fieldsInvalid(JWT_TTL_FIELDS)) return
  jwtTtlSaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      jwt_access_ttl_secs: jwtAccessTtl.value!,
      jwt_refresh_ttl_secs: jwtRefreshTtl.value!,
    })
    jwtAccessTtl.value = s.jwt_access_ttl_secs
    jwtRefreshTtl.value = s.jwt_refresh_ttl_secs
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.sessionTtl.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    jwtTtlSaving.value = false
  }
}

// ─── APOGEE_V1 D6.1:容量 / 查询 / 计划域键(全管理员可控;原硬编码常量物理退役)──
// body_limit_mb_* = 启动生效档(axum DefaultBodyLimit 路由层静态件):PUT 成功
// 响应附 restart_required,页面横幅提示重启 —— 诚实登记,不留幽灵热更新。
const bodyLimitGateway = ref<number | undefined>(64)
const bodyLimitApi = ref<number | undefined>(8)
const batchLimit = ref<number | undefined>(500)
const pageSizeMax = ref<number | undefined>(100)
const groupSummaryLimit = ref<number | undefined>(200)
const byModelLimit = ref<number | undefined>(50)
const usageMaxRangeDays = ref<number | undefined>(366)
// HYDRARGYUM_V1 D4(令① / 审计 L-12/L-16):读侧容量硬顶三键(原为代码常量)
const analyticsHourMaxWindowSecs = ref<number | undefined>(172800)
// UNTRITRIUM 批4(令⑫a):目录指标窗(小时),接替 catalog_window_days
const catalogWindowHours = ref<number | undefined>(3)
const ingressLinesMax = ref<number | undefined>(10)
const capacitySaving = ref(false)
const restartRequired = ref(false)

// IODINE_V1 D1(第八十三次业主令①):Uptime 窗口
const uptimeWindowDays = ref<number | undefined>(30)
const capacityQueueWaitMs = ref<number | undefined>(30000)
const capacityQueueMaxWaiters = ref<number | undefined>(1024)
const inferencePolicySaving = ref(false)
const INFERENCE_POLICY_FIELDS: NumericField[] = [
  { value: uptimeWindowDays, key: SETTINGS_KEYS.uptimeWindowDays },
  { value: capacityQueueWaitMs, key: SETTINGS_KEYS.capacityQueueWaitMs },
  { value: capacityQueueMaxWaiters, key: SETTINGS_KEYS.capacityQueueMaxWaiters },
]

async function saveInferencePolicy() {
  if (fieldsInvalid(INFERENCE_POLICY_FIELDS)) return
  inferencePolicySaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      uptime_window_days: uptimeWindowDays.value!,
      capacity_queue_wait_ms: capacityQueueWaitMs.value!,
      capacity_queue_max_waiters: capacityQueueMaxWaiters.value!,
    })
    capacityQueueWaitMs.value = s.capacity_queue_wait_ms
    capacityQueueMaxWaiters.value = s.capacity_queue_max_waiters
    uptimeWindowDays.value = s.uptime_window_days
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.inferencePolicy.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    inferencePolicySaving.value = false
  }
}

/** 数值卡片字段 → settings 键映射(HORIZON_V1 D5:域校验吃服务端 bounds,
 *  本地 [min,max] 常量表退役 —— 后端改域,前端零漂移)。 */
const CAPACITY_FIELDS: NumericField[] = [
  { value: bodyLimitGateway, key: SETTINGS_KEYS.bodyLimitMbGateway },
  { value: bodyLimitApi, key: SETTINGS_KEYS.bodyLimitMbApi },
  { value: batchLimit, key: SETTINGS_KEYS.batchLimit },
  { value: pageSizeMax, key: SETTINGS_KEYS.pageSizeMax },
  { value: groupSummaryLimit, key: SETTINGS_KEYS.groupSummaryLimit },
  { value: byModelLimit, key: SETTINGS_KEYS.byModelLimit },
  { value: usageMaxRangeDays, key: SETTINGS_KEYS.usageMaxRangeDays },
  // HYDRARGYUM_V1 D4(令① / L-12/L-16):原三枚代码常量升格为可管键
  { value: analyticsHourMaxWindowSecs, key: SETTINGS_KEYS.analyticsHourMaxWindowSecs },
  { value: catalogWindowHours, key: SETTINGS_KEYS.catalogWindowHours },
  { value: ingressLinesMax, key: SETTINGS_KEYS.ingressLinesMax },
]


async function saveCapacity() {
  if (fieldsInvalid(CAPACITY_FIELDS)) return
  capacitySaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      body_limit_mb_gateway: bodyLimitGateway.value!,
      body_limit_mb_api: bodyLimitApi.value!,
      batch_limit: batchLimit.value!,
      page_size_max: pageSizeMax.value!,
      group_summary_limit: groupSummaryLimit.value!,
      by_model_limit: byModelLimit.value!,
      usage_max_range_days: usageMaxRangeDays.value!,
      analytics_hour_max_window_secs: analyticsHourMaxWindowSecs.value!,
      catalog_window_hours: catalogWindowHours.value!,
      ingress_lines_max: ingressLinesMax.value!,
    })
    bodyLimitGateway.value = s.body_limit_mb_gateway
    bodyLimitApi.value = s.body_limit_mb_api
    batchLimit.value = s.batch_limit
    pageSizeMax.value = s.page_size_max
    groupSummaryLimit.value = s.group_summary_limit
    byModelLimit.value = s.by_model_limit
    usageMaxRangeDays.value = s.usage_max_range_days
    analyticsHourMaxWindowSecs.value = s.analytics_hour_max_window_secs
    catalogWindowHours.value = s.catalog_window_hours
    ingressLinesMax.value = s.ingress_lines_max
    // IODINE_V1 D1/D7（令①⑤）：Uptime 窗口 + 每用户上游连接上限回显
    uptimeWindowDays.value = s.uptime_window_days
    updatedAt.value = s.updated_at
    restartRequired.value = s.restart_required === true
    notifySuccess('consoleSettings.capacity.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    capacitySaving.value = false
  }
}

// ─── HYDRARGYUM_V1 D4(第七十次业主令①):按次付费预授权(总开关 + 估算三键)──────
// 「余额不足 ⇒ 402 拒发上游」是一项**会拦停模型请求**的能力,此前四键后端可配
// 而 webui 零命中 = 隐性限制(审计 V-003 / L-02)。总开关缺省开 = 现行为逐字不变;
// 关 ⇒ 跳过请求前冻结(不再因余额出 402),结算与流水照常按实际用量扣款。
// 机检 = `scripts/validation/limit_registry_parity.mjs`(后端登记键 ⇄ 前端控件差集为空)。
// POLONIUM_V1 D8(第七十二次业主令⑥):预扣制四键(总开关 + TTL + 估算两枚)随
// 预扣制整链退役 —— 准入改只读余额检查、结算改单次条件扣款(ADR-PO-06);
// 控件、域校验表、保存函数与回填同批删除(迁移 2014 清算设置行)。

// ─── APOGEE_V1 D6.2:上游超时注入链(前三键每请求/每流建立读库即时生效)──────────
const upstreamRequestTimeout = ref<number | undefined>(600)
const upstreamListTimeout = ref<number | undefined>(30)
const streamIdleTimeout = ref<number | undefined>(120)
// CADMIUM_V1 R5(V144):失败腿冷却时长(0 = 关闭本机制 = 回滚位)
const legCooldown = ref<number | undefined>(60)
const upstreamConnectTimeout = ref<number | undefined>(10)
const timeoutSaving = ref(false)

const TIMEOUT_FIELDS: NumericField[] = [
  { value: upstreamRequestTimeout, key: SETTINGS_KEYS.upstreamRequestTimeoutSecs },
  { value: upstreamListTimeout, key: SETTINGS_KEYS.upstreamListTimeoutSecs },
  { value: streamIdleTimeout, key: SETTINGS_KEYS.streamIdleTimeoutSecs },
  { value: upstreamConnectTimeout, key: SETTINGS_KEYS.upstreamConnectTimeoutSecs },
  // LANTHANUM D2:legCooldown 此前漏出域校验数组(仅服务端 400 把守)—— 补齐同源
  { value: legCooldown, key: SETTINGS_KEYS.legCooldownSecs },
]


async function saveUpstreamTimeouts() {
  if (fieldsInvalid(TIMEOUT_FIELDS)) return
  timeoutSaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      upstream_request_timeout_secs: upstreamRequestTimeout.value!,
      upstream_list_timeout_secs: upstreamListTimeout.value!,
      stream_idle_timeout_secs: streamIdleTimeout.value!,
      upstream_connect_timeout_secs: upstreamConnectTimeout.value!,
      leg_cooldown_secs: legCooldown.value!,
    })
    upstreamRequestTimeout.value = s.upstream_request_timeout_secs
    upstreamListTimeout.value = s.upstream_list_timeout_secs
    streamIdleTimeout.value = s.stream_idle_timeout_secs
    upstreamConnectTimeout.value = s.upstream_connect_timeout_secs
    legCooldown.value = s.leg_cooldown_secs
    updatedAt.value = s.updated_at
    if (s.restart_required === true) restartRequired.value = true
    notifySuccess('consoleSettings.upstreamTimeout.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    timeoutSaving.value = false
  }
}

// ─── APOGEE_V1 D5(D-3):受信代理 CIDR(settings 为运行时唯一事实源;写后热重建)──
const trustedProxyText = ref('')
const trustedProxySaving = ref(false)

async function saveTrustedProxy() {
  trustedProxySaving.value = true
  try {
    const s = await settingsApi.updateSettings({ trusted_proxy_cidrs: trustedProxyText.value })
    trustedProxyText.value = s.trusted_proxy_cidrs
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.trustedProxy.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    trustedProxySaving.value = false
  }
}


// ─── SILICON_V1 D7/V272:零隐性功能 —— 两条隐性腿收编为可控设置 ────────────────
// ① 账户级登录防爆破三键:旧形态只有前两键且**只在 bounds 露脸**(管理员看得见
//    边界、看不见值、改不了),步长基数更是 `session_guard.rs` 里的裸常量
//    `THROTTLE_BASE_DELAY_SECS = 15`;三者都直接决定对外行为。
// ② 单渠道尝试序列上限 `upstream_attempt_cap`:成本/时延旋钮,管理员本就该能调。
const loginThrottleFails = ref<number | undefined>(5)
const loginThrottleMaxDelay = ref<number | undefined>(600)
const loginThrottleBaseDelay = ref<number | undefined>(15)
const loginThrottleSaving = ref(false)

/** 三键一次提交(同一张卡同一条语义,拆三次 = 三处独立失败面) */
async function saveLoginThrottle() {
  if (numericInvalid(loginThrottleFails.value, SETTINGS_KEYS.loginThrottleMaxFails)
    || numericInvalid(loginThrottleMaxDelay.value, SETTINGS_KEYS.loginThrottleMaxDelaySecs)
    || numericInvalid(loginThrottleBaseDelay.value, SETTINGS_KEYS.loginThrottleBaseDelaySecs)) return
  loginThrottleSaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      login_throttle_max_fails: loginThrottleFails.value!,
      login_throttle_max_delay_secs: loginThrottleMaxDelay.value!,
      login_throttle_base_delay_secs: loginThrottleBaseDelay.value!,
    })
    loginThrottleFails.value = s.login_throttle_max_fails
    loginThrottleMaxDelay.value = s.login_throttle_max_delay_secs
    loginThrottleBaseDelay.value = s.login_throttle_base_delay_secs
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.loginThrottle.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loginThrottleSaving.value = false
  }
}

const attemptCap = ref<number | undefined>(6)
const attemptCapSaving = ref(false)

async function saveAttemptCap() {
  if (numericInvalid(attemptCap.value, SETTINGS_KEYS.upstreamAttemptCap)) return
  attemptCapSaving.value = true
  try {
    const s = await settingsApi.updateSettings({ upstream_attempt_cap: attemptCap.value! })
    attemptCap.value = s.upstream_attempt_cap
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.attemptCap.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    attemptCapSaving.value = false
  }
}

// ─── PRASEODYMIUM_V1 D3(ADR-P2):弹性参数面板(业主令④「全部策略管理员可配」)──
// 退避倍率 / 封顶 / 容忍窗 / 半开探测 + 重试预算(同腿 / 总耗时)+ 归因闸 +
// 新体系总开关 + 决策采样率。缺省 = 现状等值(multiplier 2000‰ = ×2.0)。
const resilienceMultiplier = ref<number | undefined>(2000)
const resilienceCapSecs = ref<number | undefined>(3600)
const resilienceGrowth = ref<'linear' | 'exponential'>('linear')
const resilienceMaxCooldowns = ref<number | undefined>(5)
const resilienceThreshold = ref<number | undefined>(1)
const resilienceProbes = ref<number | undefined>(1)
// FERRUM_V1(INV-2 补面):错误率熔断三键(PLATINUM_V2 D7/AC-10;域 = bounds 单源)
const errorRateWindow = ref<number | undefined>(60)
const errorRateMinSamples = ref<number | undefined>(20)
const errorRateThreshold = ref<number | undefined>(650)
const retrySameLeg = ref<number | undefined>(0)
const retryTimeBudgetMs = ref<number | undefined>(0)
// UNBITRIUM_V1 D4(业主令⑦⑩⑪):重撮合次数上限 + 空回复重撮合开关
const rematchMaxAttempts = ref<number | undefined>(8)
const rematchOnEmpty = ref<boolean>(true)
const attributionEnabled = ref<boolean>(true)
// UNQUADPENTIUM_V1 令⑤:估算用量计费开关(缺省开)。
const billEstimated = ref<boolean>(true)
const decisionSampleRate = ref<number | undefined>(1000)
const resilienceSaving = ref(false)

const RESILIENCE_FIELDS = [
  { value: resilienceMultiplier, key: SETTINGS_KEYS.resilienceBackoffMultiplierPermille },
  { value: resilienceCapSecs, key: SETTINGS_KEYS.resilienceBackoffCapSecs },
  { value: resilienceMaxCooldowns, key: SETTINGS_KEYS.resilienceMaxCooldowns },
  { value: resilienceThreshold, key: SETTINGS_KEYS.resilienceFailureThreshold },
  { value: resilienceProbes, key: SETTINGS_KEYS.resilienceHalfOpenProbes },
  { value: errorRateWindow, key: SETTINGS_KEYS.resilienceErrorRateWindowSecs },
  { value: errorRateMinSamples, key: SETTINGS_KEYS.resilienceErrorRateMinSamples },
  { value: errorRateThreshold, key: SETTINGS_KEYS.resilienceErrorRateThresholdPermille },
  { value: retrySameLeg, key: SETTINGS_KEYS.retrySameLegMax },
  { value: retryTimeBudgetMs, key: SETTINGS_KEYS.retryTotalTimeBudgetMs },
  { value: rematchMaxAttempts, key: SETTINGS_KEYS.rematchMaxAttempts },
  { value: decisionSampleRate, key: SETTINGS_KEYS.decisionSampleRatePermille },
] as const

const resilienceInvalid = computed(() => RESILIENCE_FIELDS.some(f => numericInvalid(f.value.value, f.key)))

async function saveResilience() {
  if (resilienceInvalid.value) return
  resilienceSaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      resilience_backoff_multiplier_permille: resilienceMultiplier.value!,
      resilience_backoff_cap_secs: resilienceCapSecs.value!,
      resilience_backoff_growth: resilienceGrowth.value,
      resilience_max_cooldowns: resilienceMaxCooldowns.value!,
      resilience_failure_threshold: resilienceThreshold.value!,
      resilience_half_open_probes: resilienceProbes.value!,
      resilience_error_rate_window_secs: errorRateWindow.value!,
      resilience_error_rate_min_samples: errorRateMinSamples.value!,
      resilience_error_rate_threshold_permille: errorRateThreshold.value!,
      retry_same_leg_max: retrySameLeg.value!,
      retry_total_time_budget_ms: retryTimeBudgetMs.value!,
      rematch_max_attempts: rematchMaxAttempts.value!,
      rematch_on_empty: rematchOnEmpty.value,
      attribution_rules_enabled: attributionEnabled.value ? 1 : 0,
      billing_bill_estimated_usage: billEstimated.value ? 1 : 0,
      decision_sample_rate_permille: decisionSampleRate.value!,
    })
    resilienceMultiplier.value = s.resilience_backoff_multiplier_permille
    resilienceCapSecs.value = s.resilience_backoff_cap_secs
    resilienceGrowth.value = s.resilience_backoff_growth ?? 'linear'
    resilienceMaxCooldowns.value = s.resilience_max_cooldowns ?? 5
    resilienceThreshold.value = s.resilience_failure_threshold
    resilienceProbes.value = s.resilience_half_open_probes
    errorRateWindow.value = s.resilience_error_rate_window_secs
    errorRateMinSamples.value = s.resilience_error_rate_min_samples
    errorRateThreshold.value = s.resilience_error_rate_threshold_permille
    retrySameLeg.value = s.retry_same_leg_max
    retryTimeBudgetMs.value = s.retry_total_time_budget_ms
    rematchMaxAttempts.value = s.rematch_max_attempts
    rematchOnEmpty.value = s.rematch_on_empty ?? true
    attributionEnabled.value = (s.attribution_rules_enabled ?? 1) === 1
    billEstimated.value = (s.billing_bill_estimated_usage ?? 1) === 1
    decisionSampleRate.value = s.decision_sample_rate_permille
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.resilience.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    resilienceSaving.value = false
  }
}


// ZENITH D15:验证码策略(五键;后端 bounded 校验,越界 400 invalid_verification_setting)
const codeLength = ref<number | undefined>(6)
const codeTtl = ref<number | undefined>(600)
const codeResend = ref<number | undefined>(60)
const codeDaily = ref<number | undefined>(10)
const codeMaxAttempts = ref<number | undefined>(5)
const verificationSaving = ref(false)

const VERIFICATION_FIELDS: NumericField[] = [
  { value: codeLength, key: SETTINGS_KEYS.verificationCodeLength },
  { value: codeTtl, key: SETTINGS_KEYS.verificationCodeTtlSecs },
  { value: codeResend, key: SETTINGS_KEYS.verificationResendIntervalSecs },
  { value: codeDaily, key: SETTINGS_KEYS.verificationDailyLimit },
  { value: codeMaxAttempts, key: SETTINGS_KEYS.verificationMaxAttempts },
]

/** 域 = 服务端 bounds(与 `VerificationPolicy::check_bounds` 同源) */

async function saveVerification() {
  if (fieldsInvalid(VERIFICATION_FIELDS)) return
  verificationSaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      verification_code_length: codeLength.value!,
      verification_code_ttl_secs: codeTtl.value!,
      verification_resend_interval_secs: codeResend.value!,
      verification_daily_limit: codeDaily.value!,
      verification_max_attempts: codeMaxAttempts.value!,
    })
    // 快照回填(五键为可选类型:旧后端缺键时回退提交值)
    codeLength.value = s.verification_code_length ?? codeLength.value!
    codeTtl.value = s.verification_code_ttl_secs ?? codeTtl.value!
    codeResend.value = s.verification_resend_interval_secs ?? codeResend.value!
    codeDaily.value = s.verification_daily_limit ?? codeDaily.value!
    codeMaxAttempts.value = s.verification_max_attempts ?? codeMaxAttempts.value!
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.verificationCode.saved')
    // ST-04:公共配置总线现由 SDK 写方法内建失效(`settingsApi.updateSettings` 成功即发射),
    // 页面侧不再手工「补一句」——旧形态 12 处接线是「新增写点忘补即静默陈旧」的成因。
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    verificationSaving.value = false
  }
}

async function saveAuthRate() {
  if (numericInvalid(authRateRpm.value, SETTINGS_KEYS.authRateLimitRpm)) return
  authRateSaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      auth_rate_limit_rpm: authRateRpm.value!,
    })
    authRateRpmSaved.value = s.auth_rate_limit_rpm
    authRateRpm.value = s.auth_rate_limit_rpm
    updatedAt.value = s.updated_at
    notifySuccess('aurum.granite.rate.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    authRateSaving.value = false
  }
}

// OPAL_V1 D7:排行榜匿名 per-IP 节流(0 = 不限;064 播种 30;界 = bounds)
// GRANITE_V1 D12:身份策略
const usernameMin = ref<number | undefined>(4)
const usernameMax = ref<number | undefined>(7)
const usernameCharset = ref<'alnum' | 'alnum_underscore' | 'free'>('alnum')
const passwordMin = ref<number | undefined>(8)
const passwordMax = ref<number | undefined>(128)
/** 域判据 = bounds 快照(单源);跨字段 min ≤ max 是本表表达不了的成对判据(见 policyInvalid)。 */
const POLICY_RANGE_FIELDS: NumericField[] = [
  { value: usernameMin, key: SETTINGS_KEYS.usernameMinLength },
  { value: usernameMax, key: SETTINGS_KEYS.usernameMaxLength },
  { value: passwordMin, key: SETTINGS_KEYS.passwordMinLength },
  { value: passwordMax, key: SETTINGS_KEYS.passwordMaxLength },
]
const requireUpper = ref(true)
const requireLower = ref(true)
const requireDigit = ref(true)
const requireSymbol = ref(false)
const policySaving = ref(false)

// ── ORION_V1 D14:推理响应文案(管理员可定制;空串 = 恢复内置默认)──────────
const ERROR_MESSAGE_FIELDS = [
  { key: 'model_not_found', labelKey: 'orion.errors.fields.model_not_found' },
  { key: 'model_inactive', labelKey: 'orion.errors.fields.model_inactive' },
  // CADMIUM_V1 R1:Offer 已下架(503 `model_withdrawn`)与「目录里就没有」
  // (404 `model_not_found`)是两件事,文案位也必须分开——旧形态三态压成一码,
  // 客户端拿到一句为假的「不存在」并据此无限重试。
  { key: 'model_withdrawn', labelKey: 'orion.errors.fields.model_withdrawn' },
  { key: 'model_no_route', labelKey: 'orion.errors.fields.model_no_route' },
  { key: 'protocol_unsupported', labelKey: 'orion.errors.fields.protocol_unsupported' },
  { key: 'api_key_disabled', labelKey: 'orion.errors.fields.api_key_disabled' },
  // APOGEE_V1 D5(AP9):429 文案全谱补键 —— 补上此前「键在后端、前端零控件」的
  // 孤儿半区,与本卡既有一致:空串保存 = 恢复内置默认。
  // VERTEX_V1 D1:图片生成/输入模态两条文案键随网关能力域退役(后端不再产出
  // 该稳定码),控件与本卡键组同步摘除。
  { key: 'auth_rate_limit', labelKey: 'orion.errors.fields.auth_rate_limit' },
] as const
type ErrorMessageKey = (typeof ERROR_MESSAGE_FIELDS)[number]['key']
const errorMessageFields = reactive<Record<ErrorMessageKey, string>>({
  model_not_found: '',
  model_no_route: '',
  model_inactive: '',
  model_withdrawn: '',
  protocol_unsupported: '',
  api_key_disabled: '',
  auth_rate_limit: '',
})
const errorMessagesSaving = ref(false)
/** VELUM_V1 D9(VE-13):清洁判据 = 与最近一次服务端快照逐键相同(其余卡同纪律) */
const errorMessageBaseline = ref<Record<string, string>>({})
const errorMessagesDirty = computed(() =>
  ERROR_MESSAGE_FIELDS.some(f => errorMessageFields[f.key] !== (errorMessageBaseline.value[f.key] ?? '')),
)

async function saveErrorMessages() {
  errorMessagesSaving.value = true
  try {
    const s = await settingsApi.updateSettings({
      // 全键提交;空串 = 服务端删键回落内置默认(恢复默认语义)
      error_messages: { ...errorMessageFields },
    })
    if (s.error_messages) {
      for (const key of Object.keys(errorMessageFields) as ErrorMessageKey[]) {
        const value = s.error_messages[key]
        if (typeof value === 'string') errorMessageFields[key] = value
      }
    }
    errorMessageBaseline.value = { ...errorMessageFields }
    updatedAt.value = s.updated_at
    notifySuccess('orion.errors.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    errorMessagesSaving.value = false
  }
}

function policyInvalid(): boolean {
  // 域预校验吃服务端 bounds(NM-35:本地数字副本退役);跨字段 min ≤ max
  // 与 Rust `check_bounds` 同式(bounds 无法表达的成对判据)
  if (fieldsInvalid(POLICY_RANGE_FIELDS)) return true
  return usernameMin.value! > usernameMax.value! || passwordMin.value! > passwordMax.value!
}

type SettingsSnapshot = Awaited<ReturnType<typeof settingsApi.updateSettings>>

/** PINNACLE_V1 D6·F4:独立行式即时开关统一工厂(三胞胎收口)——
 * 单键 PATCH → 全量 settings 回灌(调用方给 apply 映射)→ 可选公共配置总线刷
 * → toast;失败受控回弹(不落乐观态)。busy 槽位由调用方提供(键级/全局互斥两档)。 */
async function toggleSetting(
  busy: Ref<string | null>,
  key: string,
  next: boolean,
  apply: (s: SettingsSnapshot) => void,
  extra?: () => Promise<void> | void,
): Promise<void> {
  if (busy.value)
    return
  busy.value = key
  try {
    const s = await settingsApi.updateSettings({ [key]: next })
    apply(s)
    updatedAt.value = s.updated_at
    if (extra)
      await extra()
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = null
  }
}

async function savePolicy() {
  if (policyInvalid()) return
  policySaving.value = true
  try {
    // SUMMIT D3:四个布尔开关已拆为即时 PATCH(togglePolicyFlag);本保存
    // 只管数值域与字符集(缺省 = 后端保留未提供键)
    const s = await settingsApi.updateSettings({
      username_min_length: usernameMin.value!,
      username_max_length: usernameMax.value!,
      username_charset: usernameCharset.value,
      password_min_length: passwordMin.value!,
      password_max_length: passwordMax.value!,
    })
    usernameMin.value = s.username_min_length
    usernameMax.value = s.username_max_length
    usernameCharset.value = s.username_charset
    passwordMin.value = s.password_min_length
    passwordMax.value = s.password_max_length
    requireUpper.value = s.password_require_upper
    requireLower.value = s.password_require_lower
    requireDigit.value = s.password_require_digit
    requireSymbol.value = s.password_require_symbol
    updatedAt.value = s.updated_at
    notifySuccess('aurum.granite.policy.saved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    policySaving.value = false
  }
}

/** SUMMIT_V1 D3:密码策略四布尔即时单键 PATCH(独立行式开关统一即时生效) */
type PolicyFlagKey =
  | 'password_require_upper'
  | 'password_require_lower'
  | 'password_require_digit'
  | 'password_require_symbol'
const policyFlagBusy = ref<PolicyFlagKey | null>(null)

async function togglePolicyFlag(key: PolicyFlagKey, next: boolean) {
  await toggleSetting(policyFlagBusy, key, next, (s) => {
    requireUpper.value = s.password_require_upper
    requireLower.value = s.password_require_lower
    requireDigit.value = s.password_require_digit
    requireSymbol.value = s.password_require_symbol
  })
}
// CRAFT_V1 D11:品牌名(trim 后 1..=32 可见字符;与后端 settings 校验同源)
const brandName = ref('')
const brandNameText = ref('')
const brandTouched = ref(false)
const brandSaving = ref(false)

function brandInvalid(): boolean {
  const n = brandNameText.value.trim()
  const chars = [...n]
  return chars.length < 1 || chars.length > 32 || chars.some(c => c < ' ')
}

async function saveBrand() {
  if (brandInvalid()) return
  brandSaving.value = true
  try {
    const s = await settingsApi.updateSettings({ brand_name: brandNameText.value.trim() })
    brandName.value = s.brand_name
    brandNameText.value = s.brand_name
    updatedAt.value = s.updated_at
    // SUMMIT_V1 D3(业主要求③):写成功即刷公共配置快照 → 侧栏品牌、
    // document.title、登录页零刷新联动(旧实现须整页 F5)
    notifySuccess('consoleSettings.brandSaved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    brandSaving.value = false
  }
}
// STRONTIUM_V1 D14(V372,业主令⑲):网站图标自定义(URL;空串 = 项目出厂图标)。
// 校验单源 = 服务端 is_valid_site_avatar_url(400 invalid_site_avatar_url);前端零第二份
// 正则,只在提交前做「与保存值相同即禁用」的脏比较(与兄弟卡同形)。
const siteAvatarSaving = ref(false)
function siteAvatarInvalid(): boolean {
  const v = siteAvatarUrl.value.trim()
  if (v === '') return false
  if (v.length > 2048) return true
  return !(v.startsWith('https://') || (v.startsWith('http://') && v.length > 7))
}
async function saveSiteAvatar() {
  if (siteAvatarSaving.value || siteAvatarInvalid()) return
  siteAvatarSaving.value = true
  try {
    const s = await settingsApi.updateSettings({ site_avatar_url: siteAvatarUrl.value.trim() })
    siteAvatarUrl.value = s.site_avatar_url ?? ''
    siteAvatarUrlSaved.value = s.site_avatar_url ?? ''
    hydrateCommunityGroups(s.community_groups)
    updatedAt.value = s.updated_at
    // 图标即时联动:重取公共配置快照(favicon 消费面单源 = public-config)
    void usePublicConfigStore().fetchPublicConfig()
    notifySuccess('consoleSettings.siteAvatarSaved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    siteAvatarSaving.value = false
  }
}
// 令①(第一百一十九次):社群群组保存(校验单源 = 服务端 400 invalid_community_groups)
const groupsSaving = ref(false)
function hydrateCommunityGroups(rows: CommunityGroupDto[] | undefined) {
  const list = Array.isArray(rows) ? rows : []
  communityGroups.value = list.map(r => ({ ...r }))
  communityGroupsSaved.value = JSON.stringify(list)
}
function addCommunityGroup() {
  if (communityGroups.value.length >= 20) return
  // FM-09:行集合更新走新数组赋值(禁就地 push/splice;与 IngressLinesCard 同律)
  communityGroups.value = [...communityGroups.value, { kind: 'qq', name: '', url: '' }]
}
function removeCommunityGroup(i: number) {
  communityGroups.value = communityGroups.value.filter((_, idx) => idx !== i)
}
function moveCommunityGroup(i: number, delta: number) {
  const j = i + delta
  if (j < 0 || j >= communityGroups.value.length) return
  const next = [...communityGroups.value]
  const [row] = next.splice(i, 1)
  next.splice(j, 0, row!)
  communityGroups.value = next
}
function communityGroupsInvalid(): boolean {
  return communityGroups.value.some((g) => {
    const name = g.name.trim()
    if (name === '' || name.length > 64) return true
    const url = g.url.trim()
    if (url.length > 2048) return true
    return !(url.startsWith('https://') || (url.startsWith('http://') && url.length > 7))
  })
}
async function saveCommunityGroups() {
  if (groupsSaving.value || communityGroupsInvalid()) return
  groupsSaving.value = true
  try {
    const body = communityGroups.value.map(g => ({
      kind: g.kind,
      name: g.name.trim(),
      url: g.url.trim(),
    }))
    const s = await settingsApi.updateSettings({ community_groups: body })
    hydrateCommunityGroups(s.community_groups)
    updatedAt.value = s.updated_at
    // 顶栏即时联动(消费面单源 = public-config)
    void usePublicConfigStore().fetchPublicConfig()
    notifySuccess('consoleSettings.communityGroupsSaved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    groupsSaving.value = false
  }
}

// 各开关独立 busy 防连点
const busyKey = ref<string | null>(null)

/**
 * IRIDIUM_V1 D5(业主要求⑤「管理员可以自定义品牌色」)。
 *
 * **URANIUM_V1 D4(第九十一次业主令④)再改判**:取色器回归早期原生形态
 * `ui/Input + type=color`(系统取色面板,零拾色器依赖;THORIUM D6/R-2 自绘件
 * 与 RADIUM D9 预设板随令退役,`native_controls` 具名例外 file+pattern 双钉)。
 * 值 = 单枚 hex;暗档提亮与压底文字配对由 `lib/color.ts` 派生 ⇒ 管理员不可
 * 能填出不可读组合。
 *  空串 = **未设置**(回 CSS 出厂色),因此出厂播种行是空值而非某个 hex ——
 *  若把默认色写进行库,「恢复默认」就没有可回退的缺省态了。
 *  未设置态下取色器基线取 `getComputedStyle(--brand-in)` 实测值经 `toHex6`
 *  归一(color input 只认 6 位),禁在本文件复刻出厂色字面量。
 */
const brandColor = ref('')
const brandColorText = ref('')
const brandColorTouched = ref(false)
const brandColorSaving = ref(false)

/** 后端同形校验(`is_valid_brand_color`):空串或 `#RRGGBB` */
function brandColorInvalid(): boolean {
  const v = brandColorText.value.trim()
  return v !== '' && !/^#[0-9a-fA-F]{6}$/.test(v)
}

/** URANIUM D4(业主第九十一次令④):取色器回归 IRIDIUM 原生形态(提交 0150cdab
 *  基线;THORIUM D6/R-2 自绘件与 RADIUM D9 预设板随本令退役)。原生
 *  `input[type=color]` = 系统取色面板(色域/吸管/RGB-HSB),所见即所得;
 *  hex 框仍在本页作精确复现位(testid `settings-brand-color-hex` 既有锚)。
 *  未设置态回落 = `--brand-in` 出厂实测色经 `toHex6` 归一(color input 只认 6 位)。 */
const brandColorPicker = computed({
  get: () => brandColorText.value.trim() || cssBrandDefault(),
  set: (v: string) => {
    brandColorText.value = v
    brandColorTouched.value = true
  },
})

function cssBrandDefault(): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue('--brand-in').trim()
  return toHex6(v) ?? '#000000'
}

async function submitBrandColor(value: string) {
  if (brandColorSaving.value) return
  brandColorSaving.value = true
  try {
    const s = await settingsApi.updateSettings({ brand_color: value })
    brandColor.value = s.brand_color
    brandColorText.value = s.brand_color
    updatedAt.value = s.updated_at
    // 写成功即刷快照 → `applyBrandVars` 全站即时换色(含暗档与配对色),零刷新
    notifySuccess('consoleSettings.brandColorSaved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    brandColorSaving.value = false
  }
}

/** 前缀形态(与后端 settings::is_valid_api_key_prefix 同源) */
function prefixInvalid(): boolean {
  const p = apiKeyPrefixText.value.trim()
  return !/^[a-z][a-z0-9]{0,7}$/.test(p)
}

async function savePrefix() {
  if (prefixInvalid()) return
  prefixSaving.value = true
  try {
    const s = await settingsApi.updateSettings({ api_key_prefix: apiKeyPrefixText.value.trim() })
    apiKeyPrefix.value = s.api_key_prefix
    apiKeyPrefixText.value = s.api_key_prefix
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.prefixSaved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    prefixSaving.value = false
  }
}

// AURORA_V1 D2:系统开关按域拆分呈现(品牌与注册 / 推理与限流 / 邮件),
// 值轨与 toggle 机制不变
type SwitchKey =
  | typeof SETTINGS_KEYS.inviteEnabled
  | typeof SETTINGS_KEYS.inviteRequired
  | typeof SETTINGS_KEYS.registrationEnabled
  | typeof SETTINGS_KEYS.landingEnabled
  | typeof SETTINGS_KEYS.loginPasswordEnabled
  | typeof SETTINGS_KEYS.emailOtpLoginEnabled
  | typeof SETTINGS_KEYS.protocolConversionEnabled
  | typeof SETTINGS_KEYS.responseCompressionEnabled
  | typeof SETTINGS_KEYS.exposeUpstreamModel
  | typeof SETTINGS_KEYS.usageAnalyticsPublic
  | typeof SETTINGS_KEYS.ecosystemPublic
  | typeof SETTINGS_KEYS.rankingsPublic
  | typeof SETTINGS_KEYS.modelsPublic
  | typeof SETTINGS_KEYS.oauthUnbindEnabled
  | typeof SETTINGS_KEYS.oauthSignupEnabled

interface SwitchDef {
  key: SwitchKey
  labelKey: MessageKey
}

const SWITCHES_ACCOUNT: SwitchDef[] = [
  { key: SETTINGS_KEYS.registrationEnabled, labelKey: 'consoleSettings.registrationLabel' },
  { key: SETTINGS_KEYS.loginPasswordEnabled, labelKey: 'consoleSettings.loginLabel' },
  { key: SETTINGS_KEYS.emailOtpLoginEnabled, labelKey: 'consoleSettings.emailOtpLoginLabel' },
]
// FRANCIUM_V1 D5(令⑤):公共基础数据服务三开关(启停语义;复用 063 三键,零迁移)。
const SWITCHES_PUBLIC_SURFACES: SwitchDef[] = [
  { key: SETTINGS_KEYS.landingEnabled, labelKey: 'consoleSettings.landingLabel' },
  { key: SETTINGS_KEYS.ecosystemPublic, labelKey: 'consoleSettings.ecosystemPublicLabel' },
  { key: SETTINGS_KEYS.rankingsPublic, labelKey: 'consoleSettings.rankingsPublicLabel' },
]
const SWITCHES_INFERENCE: SwitchDef[] = [
  // CALIBER_V1 D7:协议转换开关(默认停用;停用时各协议入口仅可列出/调用原生支持该协议的模型)
  { key: SETTINGS_KEYS.protocolConversionEnabled, labelKey: 'consoleSettings.protocolConversionLabel' },
  // CADMIUM_V1 R8:上游身份回显(X-Upstream-Model;缺省停用)
  { key: SETTINGS_KEYS.exposeUpstreamModel, labelKey: 'consoleSettings.exposeUpstreamLabel' },
  // MOLYBDENUM_V1 D18:公开用量分析面总闸(关 ⇒ /v1/analytics/* 403 analytics_disabled)
  { key: SETTINGS_KEYS.usageAnalyticsPublic, labelKey: 'consoleSettings.analyticsPublicLabel' },
  // STRONTIUM_V1 D6:模型列表免鉴权总闸(071 播种 false;开 ⇒ /v1/models 与目录匿名可达)
  { key: SETTINGS_KEYS.modelsPublic, labelKey: 'consoleSettings.modelsPublicLabel' },
]
// WO-141 令⑤:传输与性能(响应压缩;gzip/brotli 无损,默认启用)
const SWITCHES_DELIVERY: SwitchDef[] = [
  { key: SETTINGS_KEYS.responseCompressionEnabled, labelKey: 'consoleSettings.compressionLabel' },
]
// OBSIDIAN_V2 要求⑩:第三方账号解绑总闸落在「登录方式」卡(与解绑守卫同域);
// 文案键一律入统一 `oauth.*` 组(VN-D9 禁第三份 OAuth 键组分裂)
const SWITCHES_IDENTITY: SwitchDef[] = [
  // SEABORGIUM_V1 D5(令⑤):OAuth 建号总闸入「身份与安全」(补齐缺失开关,与解绑闸同域)
  { key: SETTINGS_KEYS.oauthSignupEnabled, labelKey: 'oauth.signupGateLabel' },
  { key: SETTINGS_KEYS.oauthUnbindEnabled, labelKey: 'oauth.unbindGateLabel' },
  // RUTHENIUM_V1 D11:邀请机制总闸(与解绑闸同卡 = 身份与安全域)
  { key: SETTINGS_KEYS.inviteEnabled, labelKey: 'invites.gateLabel' },
  // INVITE_REQUIRED_V1:邀请码必填(默认关;开 ⇒ 无码注册即拒)
  { key: SETTINGS_KEYS.inviteRequired, labelKey: 'invites.requiredLabel' },
]

function switchModel(key: SwitchKey): { get: boolean } {
  const map: Record<string, boolean> = {
    [SETTINGS_KEYS.registrationEnabled]: registrationEnabled.value,
    [SETTINGS_KEYS.inviteEnabled]: inviteEnabled.value,
    [SETTINGS_KEYS.inviteRequired]: inviteRequired.value,
    [SETTINGS_KEYS.landingEnabled]: landingEnabled.value,
    [SETTINGS_KEYS.loginPasswordEnabled]: loginPasswordEnabled.value,
    [SETTINGS_KEYS.emailOtpLoginEnabled]: emailOtpLoginEnabled.value,
    [SETTINGS_KEYS.protocolConversionEnabled]: protocolConversionEnabled.value,
    [SETTINGS_KEYS.responseCompressionEnabled]: responseCompressionEnabled.value,
    [SETTINGS_KEYS.exposeUpstreamModel]: exposeUpstreamModel.value,
    [SETTINGS_KEYS.usageAnalyticsPublic]: usageAnalyticsPublic.value,
    [SETTINGS_KEYS.ecosystemPublic]: ecosystemPublic.value,
    [SETTINGS_KEYS.rankingsPublic]: rankingsPublic.value,
    [SETTINGS_KEYS.modelsPublic]: modelsPublic.value,
    [SETTINGS_KEYS.oauthUnbindEnabled]: oauthUnbindEnabled.value,
    [SETTINGS_KEYS.oauthSignupEnabled]: oauthSignupEnabled.value,
  }
  return { get: map[key]! }
}

// ─── HORIZON_V1 D5(NM-35):数值域与默认值单源 = 服务端 bounds 快照 ──────────
// Rust 侧 `GATEWAY_NUMERIC_BOUNDS ∪ account::NUMERIC_BOUNDS` 是唯一事实源
// (reader 钳制 + PUT 校验 + bounds 下发三处共用)。本页零本地常量表:
// 提示文案插 `{min}/{max}/{default}`,提交前预校验也吃同一快照。
const { applyBounds, numericInvalid, fieldsInvalid, boundHint, inputMin, inputMax } = useSettingsBounds()

// LANTHANUM_V1 D2(WO-110 TG10):数值输入**首道约束**接线 —— 每枚 NumberInput 经
// `v-bind="numBounds(key)"` 吃服务端 bounds 快照(与 numericInvalid 同源,禁第二份
// 常量表);快照未下发(旧后端)= 不猜数字,不挂 HTML 界,域仍交服务端权威门禁。
// TG10 判定口径:整数域字段(计数/TTL/端口/permille)保持整数校验(numericInvalid
// 的 Number.isInteger);金额/价格/倍率/比率域才放行小数 —— 后端
// `payment_topup_min/max_usd` 实为 i64 整数域,故不放宽(留痕任务书附录 A)。
function numBounds(key: SettingsNumericKey): { min?: number, max?: number } {
  return { min: inputMin(key), max: inputMax(key) }
}

function invalid(): boolean {
  return numericInvalid(maxKeys.value, SETTINGS_KEYS.maxApiKeysPerUser)
}

async function toggleSwitch(key: SwitchKey, next: boolean) {
  await toggleSetting(
    busyKey,
    key,
    next,
    (s) => {
      registrationEnabled.value = s.registration_enabled
      inviteEnabled.value = s.invite_enabled ?? false
      inviteRequired.value = s.invite_required ?? false
      landingEnabled.value = s.landing_enabled ?? true
      loginPasswordEnabled.value = s.login_password_enabled
      emailOtpLoginEnabled.value = s.email_otp_login_enabled
      protocolConversionEnabled.value = s.protocol_conversion_enabled
      responseCompressionEnabled.value = s.response_compression_enabled
      exposeUpstreamModel.value = s.expose_upstream_model
      usageAnalyticsPublic.value = s.usage_analytics_public
      ecosystemPublic.value = s.ecosystem_public ?? false
      rankingsPublic.value = s.rankings_public ?? false
      modelsPublic.value = s.models_public ?? false
      siteAvatarUrl.value = s.site_avatar_url ?? ''
      siteAvatarUrlSaved.value = s.site_avatar_url ?? ''
      hydrateCommunityGroups(s.community_groups)
      oauthUnbindEnabled.value = s.oauth_unbind_enabled
      oauthSignupEnabled.value = s.oauth_signup_enabled ?? true
    },
  )
}

async function saveMaxKeys() {
  if (invalid()) return
  saving.value = true
  try {
    const s = await settingsApi.updateSettings({ max_api_keys_per_user: maxKeys.value! })
    maxKeysSaved.value = s.max_api_keys_per_user
    updatedAt.value = s.updated_at
    notifySuccess('consoleSettings.maxKeysSaved')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}

onMounted(async () => {
  try {
    const s = await settingsApi.settings()
    // HORIZON_V1 D5:数值域快照(编译期常量 ⇒ 装载一次;文案插值与本地预校验共用)
    applyBounds(s.bounds)
    maxKeysSaved.value = s.max_api_keys_per_user
    maxKeys.value = s.max_api_keys_per_user
    registrationEnabled.value = s.registration_enabled
    inviteEnabled.value = s.invite_enabled ?? false
    inviteRequired.value = s.invite_required ?? false
    landingEnabled.value = s.landing_enabled ?? true
    loginPasswordEnabled.value = s.login_password_enabled
    emailOtpLoginEnabled.value = s.email_otp_login_enabled
    protocolConversionEnabled.value = s.protocol_conversion_enabled
    responseCompressionEnabled.value = s.response_compression_enabled
    exposeUpstreamModel.value = s.expose_upstream_model
    usageAnalyticsPublic.value = s.usage_analytics_public
    ecosystemPublic.value = s.ecosystem_public ?? false
    rankingsPublic.value = s.rankings_public ?? false
    modelsPublic.value = s.models_public ?? false
    siteAvatarUrl.value = s.site_avatar_url ?? ''
    siteAvatarUrlSaved.value = s.site_avatar_url ?? ''
    hydrateCommunityGroups(s.community_groups)
    oauthUnbindEnabled.value = s.oauth_unbind_enabled
    oauthSignupEnabled.value = s.oauth_signup_enabled ?? true
    apiKeyPrefix.value = s.api_key_prefix
    apiKeyPrefixText.value = s.api_key_prefix
    brandName.value = s.brand_name
    brandNameText.value = s.brand_name
    // IRIDIUM D5:旧后端无 brand_color 字段 → 取空(= 未设置),控件呈「默认色」态
    brandColor.value = s.brand_color ?? ''
    brandColorText.value = s.brand_color ?? ''
    updatedAt.value = s.updated_at
    // SUMMIT_V1 D1:系统默认速率域回显随键退役(限额唯一事实源 = 订阅计划)
    // HARMONY_V1 D9:auth 面节流回显
    authRateRpmSaved.value = s.auth_rate_limit_rpm
    authRateRpm.value = s.auth_rate_limit_rpm
    // APOGEE_V1 D4.3:JWT 会话 TTL 回显
    jwtAccessTtl.value = s.jwt_access_ttl_secs
    jwtRefreshTtl.value = s.jwt_refresh_ttl_secs
    // APOGEE_V1 D6.2:上游超时注入链回显
    upstreamRequestTimeout.value = s.upstream_request_timeout_secs
    upstreamListTimeout.value = s.upstream_list_timeout_secs
    streamIdleTimeout.value = s.stream_idle_timeout_secs
    upstreamConnectTimeout.value = s.upstream_connect_timeout_secs
    legCooldown.value = s.leg_cooldown_secs
    // APOGEE_V1 D6.1:容量 / 查询 / 计划域键回显
    bodyLimitGateway.value = s.body_limit_mb_gateway
    bodyLimitApi.value = s.body_limit_mb_api
    batchLimit.value = s.batch_limit
    pageSizeMax.value = s.page_size_max
    groupSummaryLimit.value = s.group_summary_limit
    byModelLimit.value = s.by_model_limit
    usageMaxRangeDays.value = s.usage_max_range_days
    // HYDRARGYUM_V1 D4(令① / L-12/L-16):读侧容量硬顶三键回显
    analyticsHourMaxWindowSecs.value = s.analytics_hour_max_window_secs
    catalogWindowHours.value = s.catalog_window_hours
    ingressLinesMax.value = s.ingress_lines_max
    // IODINE_V1 D1/D7（令①⑤）：Uptime 窗口 + 每用户上游连接上限回显
    uptimeWindowDays.value = s.uptime_window_days
    capacityQueueWaitMs.value = s.capacity_queue_wait_ms ?? 30000
    capacityQueueMaxWaiters.value = s.capacity_queue_max_waiters ?? 1024
    // HYDRARGYUM_V1 D4(令①):按次付费预授权四键回显(缺字段 = 旧后端 ⇒ 出厂缺省)
    // APOGEE_V1 D6.3-G5:受信代理 CIDR 回显(OAuth 域两键随 D8 迁至专属页)
    trustedProxyText.value = s.trusted_proxy_cidrs
    // SILICON_V1 D7/V272:零隐性功能两腿回显
    loginThrottleFails.value = s.login_throttle_max_fails
    loginThrottleMaxDelay.value = s.login_throttle_max_delay_secs
    loginThrottleBaseDelay.value = s.login_throttle_base_delay_secs
    attemptCap.value = s.upstream_attempt_cap
    // PRASEODYMIUM_V1 D3:弹性参数回显(缺字段 = 未升级后端 ⇒ 出厂缺省)
    resilienceMultiplier.value = s.resilience_backoff_multiplier_permille ?? 2000
    resilienceCapSecs.value = s.resilience_backoff_cap_secs ?? 3600
    resilienceThreshold.value = s.resilience_failure_threshold ?? 1
    resilienceProbes.value = s.resilience_half_open_probes ?? 1
    errorRateWindow.value = s.resilience_error_rate_window_secs ?? 60
    errorRateMinSamples.value = s.resilience_error_rate_min_samples ?? 20
    errorRateThreshold.value = s.resilience_error_rate_threshold_permille ?? 650
    retrySameLeg.value = s.retry_same_leg_max ?? 0
    rematchMaxAttempts.value = s.rematch_max_attempts ?? 8
    rematchOnEmpty.value = s.rematch_on_empty ?? true
    retryTimeBudgetMs.value = s.retry_total_time_budget_ms ?? 0
    attributionEnabled.value = (s.attribution_rules_enabled ?? 1) === 1
    billEstimated.value = (s.billing_bill_estimated_usage ?? 1) === 1
    decisionSampleRate.value = s.decision_sample_rate_permille ?? 1000
    usernameMin.value = s.username_min_length
    usernameMax.value = s.username_max_length
    usernameCharset.value = s.username_charset
    passwordMin.value = s.password_min_length
    passwordMax.value = s.password_max_length
    requireUpper.value = s.password_require_upper
    requireLower.value = s.password_require_lower
    requireDigit.value = s.password_require_digit
    requireSymbol.value = s.password_require_symbol
    // ZENITH D15:验证码策略回显(五键可选,缺键回退缺省)
    codeLength.value = s.verification_code_length ?? 6
    codeTtl.value = s.verification_code_ttl_secs ?? 600
    codeResend.value = s.verification_resend_interval_secs ?? 60
    codeDaily.value = s.verification_daily_limit ?? 10
    codeMaxAttempts.value = s.verification_max_attempts ?? 5
    // ORION_V1 D14:推理响应文案回显(当前生效值;未定制 = 内置标准英文)
    if (s.error_messages) {
      for (const key of Object.keys(errorMessageFields) as ErrorMessageKey[]) {
        const value = s.error_messages[key]
        if (typeof value === 'string') errorMessageFields[key] = value
      }
    }
    errorMessageBaseline.value = { ...errorMessageFields }
  }
  catch (e) {
    // SPECTRUM D7(V-D7-5/6):页级 destructive Alert 与页面级错误通道退役 ——
    // 只读加载失败 = toast(表单回退各卡缺省值,写路径仍受服务端门禁)
    notifyError(e)
  }
  finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- OBSIDIAN_V2 D6(要求⑧):页题恒为「系统设置」,不复读分区名 ——
         分区名已由下方 Tab 承载(D7 保留 Tab 作页内导航)。
         CERIUM_V1 D4(业主令④「禁止像系统设置界面的『第三方平台』『邮件』一样
         直接放在界面中」):页头横排内链退役 —— 两枚子功能并入分区 Tab 条
         (尾部两项路由跳转),「每个功能恰一个入口位」由 Tab 承载;
         旧内链条组件全仓零消费后随批物理删除(孤儿扫描 OR-01)。 -->
    <PageHeader
      :title="t('nav.systemSettings')"
    />

    <!-- NEXUS_V2 D8(REQ-08):分区 Tab 页内导航 —— SETTINGS_SECTIONS 单源,
         路由驱动(reka as-child 挂 RouterLink);恢复 api/inference/identity/
         mail/data 五分区免手输 URL 可达;不与 NEXUS_V1 侧栏单入口冲突。
         OBSIDIAN_V2 D7(业主要求⑨):分区固定六个、序 = 声明序,不存在「上下调动」
         语义 ⇒ 旧的 `overflow-x-auto` 横向滚动条(窄档在 Tab 条末端浮出的圆点状
         拖动手柄观感)整链退役,改为换行 —— 六个分区名在任何视口全部可见可点。 -->
    <!-- OSMIUM_V1 D9(业主要求⑨「六个 Tab 移动端通常溢出三个」):
         `flex-wrap` 早就在(要求⑨的第一版修法),但注册表件 `ui/tabs/index.ts` 的
         `group-data-horizontal/tabs:h-9` 与本页 `h-auto` **同特异性且排在产物 CSS 更后**
         (实测字节位 73139 > 32381)⇒ 高度恒 36px,第二行落到固定盒之外、被下一张不透明
         `bg-card` 盖住 = 业主看到的「只剩三个」。故必须用 important 档 `h-auto!` 夺回高度:
         Tailwind v4 分层序里 `!` 是唯一能同时压过「同特异性靠后」与 utilities 层的手段。
         配套判据 = `m01 [viii]` 的纵向包含 + 遮挡探针(旧臂只比左右,换行天然零横滚 = 恒真)。 -->
    <!-- SEABORGIUM_V1 D3(令③):TabsList 修饰归一(h-auto! flex-wrap gap-1,四页单源)。
         页根间距遵循 CHROMIUM「页根间距单源 gap-6」硬门(兄弟 PageHeader/Tabs/内容 = gap-6 24px),
         内容区为宿主型(非 TabsContent)⇒ Tab↔内容 = 页根 gap-6 档;8px 宿主间距由 3 个
         TabsContent 页(用户管理/邮件/识别管理)天然承载,本项不放松 CHROMIUM 判据 -->
    <Tabs v-model="section" class="max-w-full">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger
          v-for="s in SETTINGS_SECTIONS"
          :key="s"
          :value="s"
        >
          {{ t(`consoleSettings.sections.${s}` as MessageKey) }}
        </TabsTrigger>
      </TabsList>
    </Tabs>

    <!-- ZENITH D15:分区即页面(原六 Tab 拆为六子页;移动端页题即导航所在) -->
    <!-- SEABORGIUM_V1 D3(令③):内容区独立分组轨 —— 宿主型内容(非 TabsContent),
         Tab↔内容 = 页根 gap-6 档(CHROMIUM 硬门);分区内卡片间距维持 24px(gap-6) -->
    <div class="flex flex-col gap-6">
    <!-- 品牌与注册 -->
    <template v-if="section === 'site'">
      <!-- CRAFT_V1 D11:品牌名(展示层全站生效;缺省 = 出厂品牌) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle class="flex items-center gap-2 text-base">
            <MorphIcon :icon="KeyRound" reducedMotion="user" class="size-4" />
            {{ t('consoleSettings.brandTitle') }}
          </CardTitle>
        </CardHeader>
        <CardContent class="flex flex-col gap-6">
          <Skeleton
            v-if="loading"
            class="h-10"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveBrand"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="brand-name">{{ t('consoleSettings.brandLabel') }}</FieldLabel>
                <Input
                  id="brand-name"
                  v-model="brandNameText"
                  class="max-w-xs"
                  :placeholder="brand.brandName"
                  @blur="brandTouched = true"
                />
                <!-- YTTRIUM_V1 D4.1(V239):错误呈现过触达门(载入/未交互 = 不红) -->
                <FieldError v-if="brandTouched && brandInvalid()" :errors="[t('common.errInvalidBrandName')]" />              </Field>
              <div>
                <Button
                  type="submit"
                  :disabled="brandSaving || brandInvalid() || brandNameText.trim() === brandName"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>

          <!-- IRIDIUM D5(业主要求⑤)。**URANIUM_V1 D4(第九十一次令④)再改判**:
               取色器回归早期原生形态 `ui/Input + type=color`(系统取色面板,零拾色器
               依赖;THORIUM D6/R-2 自绘件退役,详见 native_controls 具名例外与
               EXCEPTIONS 改判段);hex 框供精确复现,「恢复默认」= PUT 空串清覆写。 -->
          <form
            novalidate
            @submit.prevent="submitBrandColor(brandColorText.trim().toLowerCase())"
          >
            <FieldGroup>
              <Field orientation="horizontal">
                <Input
                  v-model="brandColorPicker"
                  type="color"
                  class="h-9 w-14 shrink-0 p-1"
                  :aria-label="t('consoleSettings.brandColorLabel')"
                  data-testid="settings-brand-color-swatch"
                />
                <div class="flex min-w-0 flex-1 flex-col gap-1">
                  <FieldLabel for="brand-color-hex">{{ t('consoleSettings.brandColorLabel') }}</FieldLabel>
                  <Input
                    id="brand-color-hex"
                    v-model="brandColorText"
                    class="max-w-40"
                    placeholder="#RRGGBB"
                    data-testid="settings-brand-color-hex"
                    @blur="brandColorTouched = true"
                  />
                  <FieldError v-if="brandColorTouched && brandColorInvalid()" :errors="[t('errCodes.invalid_brand_color')]" />
                </div>
              </Field>
              <div class="flex flex-wrap gap-2">
                <!-- CAESIUM_V1 D12(业主要求⑫):脏比较极性写反即「改色 → 钮置灰」的根因。
                     与兄弟卡(:913 品牌名 / :1044 密钥上限 / :1090 前缀)一律 `===`(清洁即禁用);
                     两侧同形态归一(小写比对),空串 = 未覆写 ⇒ 未改不得判脏。 -->
                <Button
                  type="submit"
                  :disabled="brandColorSaving || brandColorInvalid() || brandColorText.trim().toLowerCase() === brandColor"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
                <Button
                  variant="outline"
                  type="button"
                  data-testid="settings-brand-color-reset"
                  :disabled="brandColorSaving || brandColor === ''"
                  @click="submitBrandColor('')"
                >
                  {{ t('consoleSettings.brandColorReset') }}
                </Button>
              </div>
            </FieldGroup>
          </form>

          <!-- STRONTIUM_V1 D14(业主令⑲):网站图标自定义(自定义 URL;版权/关于
               恒用项目图标,不受此值影响 V372)。空串 = 恢复出厂图标。 -->
          <form
            novalidate
            data-testid="settings-site-avatar-form"
            @submit.prevent="saveSiteAvatar"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="favicon-url">{{ t('consoleSettings.siteAvatarLabel') }}</FieldLabel>
                <Input
                  id="favicon-url"
                  v-model="siteAvatarUrl"
                  class="max-w-md"
                  placeholder="https://example.com/favicon.ico"
                  data-testid="settings-site-avatar-input"
                />
                <FieldError v-if="siteAvatarInvalid()" :errors="[t('errCodes.invalid_site_avatar_url')]" />
              </Field>
              <div class="flex flex-wrap gap-2">
                <Button
                  type="submit"
                  :disabled="siteAvatarSaving || siteAvatarInvalid() || siteAvatarUrl.trim() === siteAvatarUrlSaved"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
                <Button
                  variant="outline"
                  type="button"
                  data-testid="settings-site-avatar-reset"
                  :disabled="siteAvatarSaving || siteAvatarUrlSaved === ''"
                  @click="siteAvatarUrl = ''; saveSiteAvatar()"
                >
                  {{ t('consoleSettings.siteAvatarReset') }}
                </Button>
              </div>
            </FieldGroup>
          </form>

          <!-- MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明 —— UNBIHEXIUM_V1 D3(业主令③)
               迁入商业治理页(RedeemLinkCard,与兑换码台账同域)。 -->

          <!-- 令①(第一百一十九次):社群群组列表(QQ / Telegram / 其他;顶栏「群组」
               菜单单源 = 公开配置)。空列表 = 菜单不渲染。 -->
          <form
            novalidate
            class="mt-6"
            data-testid="settings-community-groups-form"
            @submit.prevent="saveCommunityGroups"
          >
            <FieldGroup>
              <Field>
                <p class="text-sm font-medium">{{ t('consoleSettings.communityGroupsLabel') }}</p>
                <div class="flex flex-col gap-2">
                  <div
                    v-for="(g, i) in communityGroups"
                    :key="i"
                    class="flex flex-wrap items-center gap-2"
                    data-testid="settings-community-group-row"
                  >
                    <Select
                      :model-value="g.kind"
                      @update:model-value="(v) => (g.kind = String(v) as CommunityGroupDto['kind'])"
                    >
                      <SelectTrigger class="w-32" data-testid="settings-community-group-kind">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="qq">QQ</SelectItem>
                        <SelectItem value="telegram">Telegram</SelectItem>
                        <SelectItem value="other">{{ t('consoleSettings.communityGroupKindOther') }}</SelectItem>
                      </SelectContent>
                    </Select>
                    <Input
                      v-model="g.name"
                      class="w-40"
                      maxlength="64"
                      :placeholder="t('consoleSettings.communityGroupNamePlaceholder')"
                      data-testid="settings-community-group-name"
                    />
                    <Input
                      v-model="g.url"
                      class="min-w-56 flex-1"
                      placeholder="https://t.me/example"
                      data-testid="settings-community-group-url"
                    />
                    <Button variant="outline" size="sm" type="button" :disabled="i === 0" @click="moveCommunityGroup(i, -1)">
                      {{ t('common.up') }}
                    </Button>
                    <Button variant="outline" size="sm" type="button" :disabled="i === communityGroups.length - 1" @click="moveCommunityGroup(i, 1)">
                      {{ t('common.down') }}
                    </Button>
                    <Button variant="outline" size="sm" type="button" @click="removeCommunityGroup(i)">
                      {{ t('common.delete') }}
                    </Button>
                  </div>
                  <div>
                    <Button
                      variant="outline"
                      size="sm"
                      type="button"
                      data-testid="settings-community-group-add"
                      :disabled="communityGroups.length >= 20"
                      @click="addCommunityGroup"
                    >
                      {{ t('consoleSettings.communityGroupAdd') }}
                    </Button>
                  </div>
                </div>
                <FieldError v-if="communityGroupsInvalid()" :errors="[t('errCodes.invalid_community_groups')]" />
              </Field>
              <div class="flex flex-wrap gap-2">
                <Button
                  type="submit"
                  :disabled="groupsSaving || communityGroupsInvalid() || JSON.stringify(communityGroups.map(g => ({ kind: g.kind, name: g.name.trim(), url: g.url.trim() }))) === communityGroupsSaved"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>
    </template>

    <!-- API 与密钥 -->
    <template v-else-if="section === 'api'">
      <SettingsGroup :title="t('consoleSettings.groups.keysAccess')">
      <Card :class="CARD_W.settings">
        <!-- OBSIDIAN_V2 D6(要求⑧):卡题原文是「系统设置」= 页题的复读且零信息量,
             卡内字段标签已自述(每用户密钥上限)⇒ 卡头删除。 -->
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-10"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveMaxKeys"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="max-keys">{{ t('consoleSettings.maxKeysLabel') }}</FieldLabel>
                <NumberInput
                  v-model="maxKeys"
                  v-bind="numBounds(SETTINGS_KEYS.maxApiKeysPerUser)"
                  id="max-keys"
                  :step="1"
                  class="max-w-32 tabular-nums"
                  @blur="maxKeysTouched = true"
                />
                <FieldError v-if="maxKeysTouched && invalid()" :errors="[boundHint('validation.intRange', SETTINGS_KEYS.maxApiKeysPerUser)]" />
              </Field>
              <div>
                <Button
                  type="submit"
                  :disabled="saving || invalid() || maxKeys === maxKeysSaved"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- PORTAL_V3 D10:API 密钥前缀(仅影响此后生成的密钥) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle class="flex items-center gap-2 text-base">
            <MorphIcon :icon="KeyRound" reducedMotion="user" class="size-4" />
            {{ t('consoleSettings.prefixTitle') }}
          </CardTitle>
          <!-- OBSIDIAN_V2 D6(要求⑧):描述不再回显当前前缀(输入框已是当前值) -->
          <CardDescription>{{ t('consoleSettings.prefixRule') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-10"
          />
          <form
            v-else
            novalidate
            @submit.prevent="savePrefix"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="api-key-prefix">{{ t('consoleSettings.prefixLabel') }}</FieldLabel>
                <Input
                  id="api-key-prefix"
                  v-model="apiKeyPrefixText"
                  class="max-w-40 font-mono"
                  placeholder="sk"
                  @blur="prefixTouched = true"
                />
                <FieldError v-if="prefixTouched && prefixInvalid()" :errors="[t('common.errApiKeyPrefix')]" />
                <FieldDescription>{{ t('consoleSettings.prefixRule') }}</FieldDescription>
              </Field>
              <div>
                <Button
                  type="submit"
                  :disabled="prefixSaving || prefixInvalid() || apiKeyPrefixText.trim() === apiKeyPrefix"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      </SettingsGroup>

      <SettingsGroup :title="t('consoleSettings.groups.ingressTransport')">
      <!-- UNBIOCTIUM_V1 批5 U5-1(业主令⑦)建卡;UNTRISEPTIUM_V1 令⑩:同步器迁出
           数据与维护分区(模型管理页 ?view=sync),原 PriceSyncProxyCard 已退役。 -->

      <!-- SILICON_V1 D8(业主第四十二次后令⑧「功能太薄,不该占侧栏;命名要准确」):
           独立页 `/console/ingress-lines` 物理退役(其唯一职责由本分区承担),
           `IngressLinesCard` **原样内嵌**(禁第二份实现);旧路由保留 redirect 护书签。
           正名:本功能的准确概念 = 本实例对外暴露的 **API 服务地址** —— 旧词
           「对外接入地址」与「接入点(上游 base URL)」同屏时读者仍须自行分辨
           (`docs/TERMS.md` 四词正交表正是为消歧而写)。
           卡宽吃 `roster` 档(含多列清单,`lib/cards.ts` 的档位定义就点了「线路池」)。 -->
      <IngressLinesCard
        :class="CARD_W.roster"
        :title="t('consoleSettings.serviceAddressesTitle')"
      />

      <!-- WO-141 令⑤:传输压缩(gzip/brotli 无损,按 Accept-Encoding 协商;
           运行时开关默认启用,停用 = API 与静态腿全部直出) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.compressionLabel') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-10"
          />
          <div
            v-else
            :class="SWITCH_GROUP"
          >
            <SettingsSwitchRow
              v-for="sw in SWITCHES_DELIVERY"
              :key="sw.key"
              :label="t(sw.labelKey)"
              :checked="switchModel(sw.key).get"
              :disabled="busyKey === sw.key || loading"
              @update:checked="(v: boolean) => toggleSwitch(sw.key, v)"
            />
          </div>
        </CardContent>
      </Card>

      </SettingsGroup>

      <SettingsGroup :title="t('consoleSettings.groups.capacity')">
      <!-- APOGEE_V1 D6.1:容量与查询上限(body_limit_* 为启动生效档;
           FERRUM_V1 FR-33:quota_window_max 随订阅域退役删控件) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.capacity.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.capacity.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveCapacity"
          >
            <FieldGroup>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="body-limit-gateway">{{ t('consoleSettings.capacity.bodyGateway') }}</FieldLabel>
                  <NumberInput
                    v-model="bodyLimitGateway"
                    v-bind="numBounds(SETTINGS_KEYS.bodyLimitMbGateway)"
                    id="body-limit-gateway"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="body-limit-api">{{ t('consoleSettings.capacity.bodyApi') }}</FieldLabel>
                  <NumberInput
                    v-model="bodyLimitApi"
                    v-bind="numBounds(SETTINGS_KEYS.bodyLimitMbApi)"
                    id="body-limit-api"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="batch-limit">{{ t('consoleSettings.capacity.batch') }}</FieldLabel>
                  <NumberInput
                    v-model="batchLimit"
                    v-bind="numBounds(SETTINGS_KEYS.batchLimit)"
                    id="batch-limit"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="page-size-max">{{ t('consoleSettings.capacity.pageSize') }}</FieldLabel>
                  <NumberInput
                    v-model="pageSizeMax"
                    v-bind="numBounds(SETTINGS_KEYS.pageSizeMax)"
                    id="page-size-max"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="group-summary-limit">{{ t('consoleSettings.capacity.groupSummary') }}</FieldLabel>
                  <NumberInput
                    v-model="groupSummaryLimit"
                    v-bind="numBounds(SETTINGS_KEYS.groupSummaryLimit)"
                    id="group-summary-limit"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="by-model-limit">{{ t('consoleSettings.capacity.byModel') }}</FieldLabel>
                  <NumberInput
                    v-model="byModelLimit"
                    v-bind="numBounds(SETTINGS_KEYS.byModelLimit)"
                    id="by-model-limit"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="usage-max-range-days">{{ t('consoleSettings.capacity.maxRangeDays') }}</FieldLabel>
                  <NumberInput
                    v-model="usageMaxRangeDays"
                    v-bind="numBounds(SETTINGS_KEYS.usageMaxRangeDays)"
                    id="usage-max-range-days"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <!-- HYDRARGYUM_V1 D4(令① / 审计 L-12/L-16):原三枚代码常量升格为可管键 -->
                <Field>
                  <FieldLabel for="analytics-hour-window">{{ t('consoleSettings.capacity.hourWindow') }}</FieldLabel>
                  <NumberInput
                    v-model="analyticsHourMaxWindowSecs"
                    v-bind="numBounds(SETTINGS_KEYS.analyticsHourMaxWindowSecs)"
                    id="analytics-hour-window"
                    class="max-w-32 tabular-nums"
                  />
                  <FieldDescription>{{ boundHint('validation.intRange', SETTINGS_KEYS.analyticsHourMaxWindowSecs) }}</FieldDescription>
                </Field>
                <Field>
                  <FieldLabel for="catalog-window-hours">{{ t('consoleSettings.capacity.catalogWindow') }}</FieldLabel>
                  <NumberInput
                    v-model="catalogWindowHours"
                    v-bind="numBounds(SETTINGS_KEYS.catalogWindowHours)"
                    id="catalog-window-hours"
                    class="max-w-32 tabular-nums"
                  />
                  <FieldDescription>{{ boundHint('validation.intRange', SETTINGS_KEYS.catalogWindowHours) }}</FieldDescription>
                </Field>
                <Field>
                  <FieldLabel for="ingress-lines-max">{{ t('consoleSettings.capacity.ingressLines') }}</FieldLabel>
                  <NumberInput
                    v-model="ingressLinesMax"
                    v-bind="numBounds(SETTINGS_KEYS.ingressLinesMax)"
                    id="ingress-lines-max"
                    class="max-w-32 tabular-nums"
                  />
                  <FieldDescription>{{ boundHint('validation.intRange', SETTINGS_KEYS.ingressLinesMax) }}</FieldDescription>
                </Field>
              </div>
              <Alert v-if="restartRequired" variant="warning">
                <AlertTitle>{{ t('consoleSettings.capacity.restartTitle') }}</AlertTitle>              </Alert>
              <div>
                <Button
                  type="submit"
                  :disabled="capacitySaving || fieldsInvalid(CAPACITY_FIELDS)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      </SettingsGroup>

      <!-- POLONIUM_V1 D8(第七十二次业主令⑥):「按次付费与预授权」卡已随预扣制
           整链退役 —— 准入 = 只读余额检查(余额不足仍 402),结算 = 请求结束按实际用量
           单次条件扣款;在途冻结/估算上界/TTL 三个概念不再存在,故本卡整体删除。 -->

      <!-- UNBIHEXIUM_V1 D3(业主令③):支付域参数(总闸/TTL/充值界/超时/折算率)
           迁入商业治理页(CommerceAdminPage,PaymentSettingsCard 自装载自保存)。 -->

    </template>

    <!-- 推理与限流 -->
    <template v-else-if="section === 'inference'">
      <!-- SUMMIT_V1 D1:系统默认速率域卡退役(限额唯一事实源 = 订阅计划,
           收紧/放开在「计划」页三轴 + 额度窗口) -->

      <SettingsGroup :title="t('consoleSettings.groups.errorsPublic')">
      <!-- ORION_V1 D14:推理响应文案(管理员可定制;空串 = 恢复内置标准) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('orion.errors.title') }}</CardTitle>
          <CardDescription>{{ t('orion.errors.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <form
            novalidate
            @submit.prevent="saveErrorMessages"
          >
            <FieldGroup>
              <!-- VELUM_V1 D9(VE-13):13 枚字段进官方栅格,与容量/超时卡同密度 -->
              <div class="grid gap-4 sm:grid-cols-2">
                <Field
                  v-for="f in ERROR_MESSAGE_FIELDS"
                  :key="f.key"
                >
                  <FieldLabel :for="`err-${f.key}`">{{ t(f.labelKey) }}</FieldLabel>
                  <Input
                    :id="`err-${f.key}`"
                    v-model="errorMessageFields[f.key]"
                    class="font-mono text-md"
                    autocomplete="off"
                  />
                </Field>
              </div>
              <div>
                <Button
                  type="submit"
                  :disabled="errorMessagesSaving || !errorMessagesDirty"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- FRANCIUM_V1 D5(令⑤):公共基础数据服务(门户/图鉴/市场观测),不属控制台。 -->
      <Card :class="CARD_W.settings" data-testid="settings-public-surfaces">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.publicSurfacesTitle') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <div
            v-else
            :class="SWITCH_GROUP"
          >
            <SettingsSwitchRow
              v-for="sw in SWITCHES_PUBLIC_SURFACES"
              :key="sw.key"
              :label="t(sw.labelKey)"
              :checked="switchModel(sw.key).get"
              :disabled="busyKey === sw.key || loading"
              @update:checked="(v: boolean) => toggleSwitch(sw.key, v)"
            />
          </div>
        </CardContent>
      </Card>

      <!-- AURORA_V1 D2:推理行为开关(推理与限流分区)
           OBSIDIAN_V2 D6(要求⑧):卡题复读分区名删除 -->
      <Card :class="CARD_W.settings">
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <div
            v-else
            :class="SWITCH_GROUP"
          >
            <SettingsSwitchRow
              v-for="sw in SWITCHES_INFERENCE"
              :key="sw.key"
              :label="t(sw.labelKey)"
              :checked="switchModel(sw.key).get"
              :disabled="busyKey === sw.key || loading"
              @update:checked="(v: boolean) => toggleSwitch(sw.key, v)"
            />
          </div>
        </CardContent>
      </Card>

      </SettingsGroup>

      <SettingsGroup :title="t('consoleSettings.groups.routingTimeout')">
      <!-- IODINE_V1 D1/D7（第八十三次业主令①⑤）：Uptime 窗口 +
           每用户上游连接上限（保存后热生效；域 = 服务端 bounds 单源） -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.inferencePolicy.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.inferencePolicy.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveInferencePolicy"
          >
            <FieldGroup>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="uptime-window-days">{{ t('consoleSettings.inferencePolicy.uptimeWindow') }}</FieldLabel>
                  <NumberInput
                    v-model="uptimeWindowDays"
                    v-bind="numBounds(SETTINGS_KEYS.uptimeWindowDays)"
                    id="uptime-window-days"
                    class="max-w-32 tabular-nums"
                  />
                  <FieldDescription>{{ boundHint('validation.intRange', SETTINGS_KEYS.uptimeWindowDays) }}</FieldDescription>
                </Field>
                <Field>
                  <FieldLabel for="capacity-queue-wait-ms">{{ t('consoleSettings.inferencePolicy.queueWait') }}</FieldLabel>
                  <NumberInput
                    id="capacity-queue-wait-ms"
                    v-model="capacityQueueWaitMs"
                    v-bind="numBounds(SETTINGS_KEYS.capacityQueueWaitMs)"
                    :step="1"
                    class="max-w-40 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="capacity-queue-max-waiters">{{ t('consoleSettings.inferencePolicy.queueMaxWaiters') }}</FieldLabel>
                  <NumberInput
                    id="capacity-queue-max-waiters"
                    v-model="capacityQueueMaxWaiters"
                    v-bind="numBounds(SETTINGS_KEYS.capacityQueueMaxWaiters)"
                    :step="1"
                    class="max-w-40 tabular-nums"
                  />
                  <FieldDescription>{{ boundHint('validation.intRange', SETTINGS_KEYS.capacityQueueMaxWaiters) }}</FieldDescription>
                </Field>
              </div>
              <div>
                <Button
                  type="submit"
                  :disabled="inferencePolicySaving || fieldsInvalid(INFERENCE_POLICY_FIELDS)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- APOGEE_V1 D6.2:上游超时注入链(驱动零硬编码;前三键即时生效,
           connect 键为启动生效档) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.upstreamTimeout.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.upstreamTimeout.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveUpstreamTimeouts"
          >
            <FieldGroup>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="upstream-request-timeout">{{ t('consoleSettings.upstreamTimeout.request') }}</FieldLabel>
                  <NumberInput
                    v-model="upstreamRequestTimeout"
                    v-bind="numBounds(SETTINGS_KEYS.upstreamRequestTimeoutSecs)"
                    id="upstream-request-timeout"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="upstream-list-timeout">{{ t('consoleSettings.upstreamTimeout.list') }}</FieldLabel>
                  <NumberInput
                    v-model="upstreamListTimeout"
                    v-bind="numBounds(SETTINGS_KEYS.upstreamListTimeoutSecs)"
                    id="upstream-list-timeout"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="stream-idle-timeout">{{ t('consoleSettings.upstreamTimeout.streamIdle') }}</FieldLabel>
                  <NumberInput
                    v-model="streamIdleTimeout"
                    v-bind="numBounds(SETTINGS_KEYS.streamIdleTimeoutSecs)"
                    id="stream-idle-timeout"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="upstream-connect-timeout">{{ t('consoleSettings.upstreamTimeout.connect') }}</FieldLabel>
                  <NumberInput
                    v-model="upstreamConnectTimeout"
                    v-bind="numBounds(SETTINGS_KEYS.upstreamConnectTimeoutSecs)"
                    id="upstream-connect-timeout"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <!-- CADMIUM_V1 R5(V144):失败域记忆的寿命;与超时同卡同保存,
                     因为两者都是「这条腿此刻能不能用」的时间参数 -->
                <Field>
                  <FieldLabel for="leg-cooldown">{{ t('consoleSettings.legCooldown.label') }}</FieldLabel>
                  <NumberInput
                    v-model="legCooldown"
                    v-bind="numBounds(SETTINGS_KEYS.legCooldownSecs)"
                    id="leg-cooldown"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
              </div>
              <Alert v-if="restartRequired" variant="warning">
                <AlertTitle>{{ t('consoleSettings.capacity.restartTitle') }}</AlertTitle>              </Alert>
              <div>
                <Button
                  type="submit"
                  :disabled="timeoutSaving || fieldsInvalid(TIMEOUT_FIELDS)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- SILICON_V1 D7/V272(零隐性功能):单渠道尝试序列上限 —— 成本/时延旋钮,
           旧形态键在 GET/PUT 与 bounds 在册,控制台**零控件**(管理员改不了)。 -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.attemptCap.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.attemptCap.description') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveAttemptCap"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="upstream-attempt-cap">{{ t('consoleSettings.attemptCap.value') }}</FieldLabel>
                <NumberInput
                  v-model="attemptCap"
                  v-bind="numBounds(SETTINGS_KEYS.upstreamAttemptCap)"
                  id="upstream-attempt-cap"
                  class="max-w-32 tabular-nums"
                />
              </Field>
              <div>
                <Button
                  type="submit"
                  :disabled="attemptCapSaving || numericInvalid(attemptCap, SETTINGS_KEYS.upstreamAttemptCap)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      </SettingsGroup>

      <SettingsGroup :title="t('consoleSettings.groups.resilience')">
      <!-- PRASEODYMIUM_V1 D3(ADR-P2):弹性参数面板 —— 退避公式 / 容忍窗 /
           半开探测 / 同腿重试 / 总耗时预算 / 归因闸 / 新体系总开关 / 决策采样率。
           缺省 = 现状等值;改完即生效(判定面逐请求吃键)。 -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.resilience.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.resilience.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveResilience"
          >
            <FieldGroup>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="resilience-multiplier">{{ t('consoleSettings.resilience.multiplier') }}</FieldLabel>
                  <NumberInput
                    v-model="resilienceMultiplier"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceBackoffMultiplierPermille)"
                    id="resilience-multiplier"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="resilience-cap">{{ t('consoleSettings.resilience.cap') }}</FieldLabel>
                  <NumberInput
                    v-model="resilienceCapSecs"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceBackoffCapSecs)"
                    id="resilience-cap"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="resilience-growth">{{ t('consoleSettings.resilience.growth') }}</FieldLabel>
                  <Select
                    :model-value="resilienceGrowth"
                    @update:model-value="(v: unknown) => (resilienceGrowth = String(v) === 'exponential' ? 'exponential' : 'linear')"
                  >
                    <SelectTrigger id="resilience-growth" class="max-w-48">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="linear">{{ t('consoleSettings.resilience.growthLinear') }}</SelectItem>
                      <SelectItem value="exponential">{{ t('consoleSettings.resilience.growthExponential') }}</SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
                <Field>
                  <FieldLabel for="resilience-max-cooldowns">{{ t('consoleSettings.resilience.maxCooldowns') }}</FieldLabel>
                  <NumberInput
                    v-model="resilienceMaxCooldowns"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceMaxCooldowns)"
                    id="resilience-max-cooldowns"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="resilience-threshold">{{ t('consoleSettings.resilience.threshold') }}</FieldLabel>
                  <NumberInput
                    v-model="resilienceThreshold"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceFailureThreshold)"
                    id="resilience-threshold"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="resilience-probes">{{ t('consoleSettings.resilience.probes') }}</FieldLabel>
                  <NumberInput
                    v-model="resilienceProbes"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceHalfOpenProbes)"
                    id="resilience-probes"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="resilience-error-window">{{ t('consoleSettings.resilience.errorRateWindow') }}</FieldLabel>
                  <NumberInput
                    v-model="errorRateWindow"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceErrorRateWindowSecs)"
                    id="resilience-error-window"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="resilience-error-min-samples">{{ t('consoleSettings.resilience.errorRateMinSamples') }}</FieldLabel>
                  <NumberInput
                    v-model="errorRateMinSamples"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceErrorRateMinSamples)"
                    id="resilience-error-min-samples"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="resilience-error-threshold">{{ t('consoleSettings.resilience.errorRateThreshold') }}</FieldLabel>
                  <NumberInput
                    v-model="errorRateThreshold"
                    v-bind="numBounds(SETTINGS_KEYS.resilienceErrorRateThresholdPermille)"
                    id="resilience-error-threshold"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="retry-same-leg">{{ t('consoleSettings.resilience.sameLeg') }}</FieldLabel>
                  <NumberInput
                    v-model="retrySameLeg"
                    v-bind="numBounds(SETTINGS_KEYS.retrySameLegMax)"
                    id="retry-same-leg"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="retry-time-budget">{{ t('consoleSettings.resilience.timeBudget') }}</FieldLabel>
                  <NumberInput
                    v-model="retryTimeBudgetMs"
                    v-bind="numBounds(SETTINGS_KEYS.retryTotalTimeBudgetMs)"
                    id="retry-time-budget"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="rematch-max-attempts">{{ t('consoleSettings.resilience.rematchMax') }}</FieldLabel>
                  <NumberInput
                    v-model="rematchMaxAttempts"
                    v-bind="numBounds(SETTINGS_KEYS.rematchMaxAttempts)"
                    id="rematch-max-attempts"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="decision-sample-rate">{{ t('consoleSettings.resilience.sampleRate') }}</FieldLabel>
                  <NumberInput
                    v-model="decisionSampleRate"
                    v-bind="numBounds(SETTINGS_KEYS.decisionSampleRatePermille)"
                    id="decision-sample-rate"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
              </div>
              <div :class="SWITCH_GROUP">
                <SettingsSwitchRow
                  :label="t('consoleSettings.resilience.attributionGate')"
                  :checked="attributionEnabled"
                  :disabled="resilienceSaving || loading"
                  @update:checked="(v: boolean) => (attributionEnabled = v)"
                />
                <SettingsSwitchRow
                  :label="t('consoleSettings.resilience.billEstimated')"
                  :checked="billEstimated"
                  :disabled="resilienceSaving || loading"
                  @update:checked="(v: boolean) => (billEstimated = v)"
                />
                <SettingsSwitchRow
                  :label="t('consoleSettings.resilience.rematchEmpty')"
                  :checked="rematchOnEmpty"
                  :disabled="resilienceSaving || loading"
                  @update:checked="(v: boolean) => (rematchOnEmpty = v)"
                />
              </div>
              <div>
                <Button
                  type="submit"
                  :disabled="resilienceSaving || resilienceInvalid"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>
      </SettingsGroup>
    </template>

    <!-- 计费域:调用资金冻结(WO-164 令⑨ 自推理分区独立) -->
    <template v-else-if="section === 'billing'">
      <BillingHoldCard />
    </template>

    <!-- 账号与认证 -->
    <template v-else-if="section === 'auth'">
      <SettingsGroup :title="t('consoleSettings.groups.signupLogin')">
      <!-- AURORA_V1 D2:注册与登录开关(WO-164 令⑨ 归账号与登录) -->
      <Card :class="CARD_W.settings">
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <div
            v-else
            :class="SWITCH_GROUP"
          >
            <SettingsSwitchRow
              v-for="sw in SWITCHES_ACCOUNT"
              :key="sw.key"
              :label="t(sw.labelKey)"
              :checked="switchModel(sw.key).get"
              :disabled="busyKey === sw.key || loading"
              @update:checked="(v: boolean) => toggleSwitch(sw.key, v)"
            />
          </div>
        </CardContent>
      </Card>
      <!-- OBSIDIAN_V2 要求⑩:第三方账号解绑总闸(默认关闭 ⇒ 互联页不出现解绑入口;
           管理员在此即时停用/启用,每请求读库即生效,零重启) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.loginSecurityTitle') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-20"
          />
          <div
            v-else
            :class="SWITCH_GROUP"
          >
            <SettingsSwitchRow
              v-for="sw in SWITCHES_IDENTITY"
              :key="sw.key"
              :label="t(sw.labelKey)"
              :checked="switchModel(sw.key).get"
              :disabled="busyKey === sw.key || loading"
              @update:checked="(v: boolean) => toggleSwitch(sw.key, v)"
            />
          </div>
        </CardContent>
      </Card>
      </SettingsGroup>

      <SettingsGroup :title="t('consoleSettings.groups.identity')">
      <!-- GRANITE_V1 D12:身份策略(用户名/密码长度与复杂度) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('aurum.granite.policy.title') }}</CardTitle>
          <CardDescription>{{ t('aurum.granite.policy.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <form
            novalidate
            @submit.prevent="savePolicy"
          >
            <FieldGroup>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="username-min">{{ t('aurum.granite.policy.usernameMin') }}</FieldLabel>
                  <NumberInput
                    v-model="usernameMin"
                    v-bind="numBounds(SETTINGS_KEYS.usernameMinLength)"
                    id="username-min"
                    class="tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="username-max">{{ t('aurum.granite.policy.usernameMax') }}</FieldLabel>
                  <NumberInput
                    v-model="usernameMax"
                    v-bind="numBounds(SETTINGS_KEYS.usernameMaxLength)"
                    id="username-max"
                    class="tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="policy-charset">{{ t('aurum.granite.policy.usernameCharset') }}</FieldLabel>
                  <Select v-model="usernameCharset">
                    <SelectTrigger id="policy-charset">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="alnum">{{ t('aurum.granite.policy.charsetAlnum') }}</SelectItem>
                      <SelectItem value="alnum_underscore">{{ t('aurum.granite.policy.charsetAlnumUnderscore') }}</SelectItem>
                      <SelectItem value="free">{{ t('aurum.granite.policy.charsetFree') }}</SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
              </div>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="password-min">{{ t('aurum.granite.policy.passwordMin') }}</FieldLabel>
                  <NumberInput
                    v-model="passwordMin"
                    v-bind="numBounds(SETTINGS_KEYS.passwordMinLength)"
                    id="password-min"
                    class="tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="password-max">{{ t('aurum.granite.policy.passwordMax') }}</FieldLabel>
                  <NumberInput
                    v-model="passwordMax"
                    v-bind="numBounds(SETTINGS_KEYS.passwordMaxLength)"
                    id="password-max"
                    class="tabular-nums"
                  />
                </Field>
              </div>
              <!-- PALLADIUM D5(V80):四枚密码复杂度开关原为 `Field` 套 `rounded-lg border p-3`
                   盒装行,与本页其余开关组(`divide-y` 裸行)是同一件事的两种载体 ⇒ 统一走
                   `SettingsSwitchRow`(官方 `Field orientation="horizontal"` 的行级封装)。
                   id 保留 ⇒ 点标签即切、键盘可达零回退。 -->
              <div :class="SWITCH_GROUP">
                <SettingsSwitchRow
                  for-id="policy-require-upper"
                  :label="t('aurum.granite.policy.requireUpper')"
                  :checked="requireUpper"
                  :disabled="policyFlagBusy !== null"
                  @update:checked="(v: boolean) => { togglePolicyFlag('password_require_upper', v) }"
                />
                <SettingsSwitchRow
                  for-id="policy-require-lower"
                  :label="t('aurum.granite.policy.requireLower')"
                  :checked="requireLower"
                  :disabled="policyFlagBusy !== null"
                  @update:checked="(v: boolean) => { togglePolicyFlag('password_require_lower', v) }"
                />
                <SettingsSwitchRow
                  for-id="policy-require-digit"
                  :label="t('aurum.granite.policy.requireDigit')"
                  :checked="requireDigit"
                  :disabled="policyFlagBusy !== null"
                  @update:checked="(v: boolean) => { togglePolicyFlag('password_require_digit', v) }"
                />
                <SettingsSwitchRow
                  for-id="policy-require-symbol"
                  :label="t('aurum.granite.policy.requireSymbol')"
                  :checked="requireSymbol"
                  :disabled="policyFlagBusy !== null"
                  @update:checked="(v: boolean) => { togglePolicyFlag('password_require_symbol', v) }"
                />
              </div>
              <div>
                <Button
                  type="submit"
                  :disabled="policySaving || policyInvalid()"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      </SettingsGroup>

      <SettingsGroup :title="t('consoleSettings.groups.security')">
      <!-- HARMONY_V1 D9:认证节流(per-IP 60s 滑窗;0 = 不限) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('aurum.granite.rate.authTitle') }}</CardTitle>
        </CardHeader>
        <CardContent>
          <form
            novalidate
            @submit.prevent="saveAuthRate"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="rate-auth-rpm">{{ t('aurum.granite.rate.authRpm') }}</FieldLabel>
                <NumberInput
                  v-model="authRateRpm"
                  v-bind="numBounds(SETTINGS_KEYS.authRateLimitRpm)"
                  id="rate-auth-rpm"
                  class="max-w-32 tabular-nums"
                />
              </Field>
              <div>
                <Button
                  type="submit"
                  :disabled="authRateSaving || numericInvalid(authRateRpm, SETTINGS_KEYS.authRateLimitRpm)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- APOGEE V1 D4.3:JWT 会话 TTL(逐请求读;改后新签发即生效;即时登出与 TTL 正交) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.sessionTtl.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.sessionTtl.description') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveJwtTtl"
          >
            <FieldGroup>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="jwt-access-ttl">{{ t('consoleSettings.sessionTtl.access') }}</FieldLabel>
                  <NumberInput
                    v-model="jwtAccessTtl"
                    v-bind="numBounds(SETTINGS_KEYS.jwtAccessTtlSecs)"
                    id="jwt-access-ttl"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="jwt-refresh-ttl">{{ t('consoleSettings.sessionTtl.refresh') }}</FieldLabel>
                  <NumberInput
                    v-model="jwtRefreshTtl"
                    v-bind="numBounds(SETTINGS_KEYS.jwtRefreshTtlSecs)"
                    id="jwt-refresh-ttl"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
              </div>
              <div>
                <Button
                  type="submit"
                  :disabled="jwtTtlSaving || fieldsInvalid(JWT_TTL_FIELDS)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- APOGEE_V1 D5(D-3):受信代理 CIDR(settings 键为运行时唯一事实源;
           写后热重建鉴权关节内的信任集,无需重启) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.trustedProxy.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.trustedProxy.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveTrustedProxy"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="trusted-proxy-cidrs">{{ t('consoleSettings.trustedProxy.cidrs') }}</FieldLabel>
                <Textarea
                  id="trusted-proxy-cidrs"
                  v-model="trustedProxyText"
                  rows="4"
                  class="font-mono text-sm"
                  :placeholder="t('consoleSettings.trustedProxy.placeholder')"
                />
              </Field>
              <div>
                <Button
                  type="submit"
                  :disabled="trustedProxySaving"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      </SettingsGroup>

      <SettingsGroup :title="t('consoleSettings.groups.verification')">
      <!-- ZENITH D15:验证码策略(五键 PATCH 通道;后端越界 400 invalid_verification_setting) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.verificationCode.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.verificationCode.description') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveVerification"
          >
            <FieldGroup>
              <div class="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel for="verify-code-length">{{ t('consoleSettings.verificationCode.length') }}</FieldLabel>
                  <NumberInput
                    v-model="codeLength"
                    v-bind="numBounds(SETTINGS_KEYS.verificationCodeLength)"
                    id="verify-code-length"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="verify-code-ttl">{{ t('consoleSettings.verificationCode.ttl') }}</FieldLabel>
                  <NumberInput
                    v-model="codeTtl"
                    v-bind="numBounds(SETTINGS_KEYS.verificationCodeTtlSecs)"
                    id="verify-code-ttl"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="verify-code-resend">{{ t('consoleSettings.verificationCode.resendInterval') }}</FieldLabel>
                  <NumberInput
                    v-model="codeResend"
                    v-bind="numBounds(SETTINGS_KEYS.verificationResendIntervalSecs)"
                    id="verify-code-resend"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="verify-code-daily">{{ t('consoleSettings.verificationCode.dailyLimit') }}</FieldLabel>
                  <NumberInput
                    v-model="codeDaily"
                    v-bind="numBounds(SETTINGS_KEYS.verificationDailyLimit)"
                    id="verify-code-daily"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
                <Field>
                  <FieldLabel for="verify-code-attempts">{{ t('consoleSettings.verificationCode.maxAttempts') }}</FieldLabel>
                  <NumberInput
                    v-model="codeMaxAttempts"
                    v-bind="numBounds(SETTINGS_KEYS.verificationMaxAttempts)"
                    id="verify-code-attempts"
                    class="max-w-32 tabular-nums"
                  />
                </Field>
              </div>
              <div>
                <Button
                  type="submit"
                  :disabled="verificationSaving || loading || fieldsInvalid(VERIFICATION_FIELDS)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- VANTAGE_V1 D8(REQ-04):OAuth 治理整段迁出 → 专属页 /console/oauth;
           本页仅留摘要行 + 跳转(保留可达性,零重复实现) -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>
            {{ t('oauth.admin.pageTitle') }}
          </CardTitle>
        </CardHeader>
        <CardContent>
          <Button
            variant="outline"
            size="sm"
            data-testid="console-oauth-jump"
            @click="router.push('/console/oauth')"
          >
            {{ t('oauth.openAdmin') }}
          </Button>
        </CardContent>
      </Card>

      </SettingsGroup>

      <!-- SILICON_V1 D7/V272(零隐性功能):账户级登录防爆破三键 —— 它是 OWASP ASR
           的凭据填充对策,故**不删除**而是收编为可控设置(病灶是「不可控」不是「存在」;
           与业主令⑦字面的偏差在册,见任务书 §9 Q2)。0 = 关闭该闸。 -->
      <Card :class="CARD_W.settings">
        <CardHeader>
          <CardTitle>{{ t('consoleSettings.loginThrottle.title') }}</CardTitle>
          <CardDescription>{{ t('consoleSettings.loginThrottle.intro') }}</CardDescription>
        </CardHeader>
        <CardContent>
          <Skeleton
            v-if="loading"
            class="h-24"
          />
          <form
            v-else
            novalidate
            @submit.prevent="saveLoginThrottle"
          >
            <FieldGroup>
              <Field>
                <FieldLabel for="login-throttle-fails">{{ t('consoleSettings.loginThrottle.fails') }}</FieldLabel>
                <NumberInput
                  v-model="loginThrottleFails"
                  v-bind="numBounds(SETTINGS_KEYS.loginThrottleMaxFails)"
                  id="login-throttle-fails"
                  class="max-w-32 tabular-nums"
                />
              </Field>
              <Field>
                <FieldLabel for="login-throttle-max-delay">{{ t('consoleSettings.loginThrottle.maxDelay') }}</FieldLabel>
                <NumberInput
                  v-model="loginThrottleMaxDelay"
                  v-bind="numBounds(SETTINGS_KEYS.loginThrottleMaxDelaySecs)"
                  id="login-throttle-max-delay"
                  class="max-w-32 tabular-nums"
                />
              </Field>
              <Field>
                <FieldLabel for="login-throttle-base-delay">{{ t('consoleSettings.loginThrottle.baseDelay') }}</FieldLabel>
                <NumberInput
                  v-model="loginThrottleBaseDelay"
                  v-bind="numBounds(SETTINGS_KEYS.loginThrottleBaseDelaySecs)"
                  id="login-throttle-base-delay"
                  class="max-w-32 tabular-nums"
                />
              </Field>
              <div>
                <Button
                  type="submit"
                  :disabled="loginThrottleSaving
                    || numericInvalid(loginThrottleFails, SETTINGS_KEYS.loginThrottleMaxFails)
                    || numericInvalid(loginThrottleMaxDelay, SETTINGS_KEYS.loginThrottleMaxDelaySecs)
                    || numericInvalid(loginThrottleBaseDelay, SETTINGS_KEYS.loginThrottleBaseDelaySecs)"
                >
                  {{ t('consoleSettings.save') }}
                </Button>
              </div>
            </FieldGroup>
          </form>
        </CardContent>
      </Card>

      <!-- PORTAL_V3 D6:保留用户名 -->
      <ReservedUsernamesCard />
    </template>

    <!-- 数据与维护(C5/F16 销项:显式绑定 —— 旧形态尾部 v-else 隐式承载 data
         分区,SETTINGS_SECTIONS 重排即串区;fail-closed,未知分区不渲染)
         UNTRISEPTIUM_V1 令⑩:本分区只管最底层 DB —— 模型数据同步器是应用功能,
         迁往模型管理页(?view=sync);ModelCatalogPanel 只读残留板拆除。 -->
    <template v-else-if="section === 'data'">
      <SettingsGroup :title="t('consoleSettings.groups.debugArchive')">
      <!-- WO-164 令③:调试模式原始报文留存(开关/阈值/用量/清理/查看) -->
      <DebugCaptureCard />
      <!-- CRAFT_V1 D15:数据维护(备份/恢复,重启生效) -->
      <DataMaintenanceCard />
      </SettingsGroup>
    </template>

    <!-- 页脚与法务(WO-164 令⑦⑨) -->
    <template v-else-if="section === 'legal'">
      <SettingsGroup :title="t('consoleSettings.groups.footerLegal')">
      <FooterSettingsCard />
      <LegalSettingsCard />
      </SettingsGroup>
    </template>
    </div>
  </div>
</template>
