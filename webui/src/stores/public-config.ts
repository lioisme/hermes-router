import { useQuery } from '@tanstack/vue-query'
import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import { authApi } from '@/api'
import type { IngressLegDto, OAuthProviderInfo, PublicConfigDto } from '@/api'
import { notifyWarn } from '@/lib/notify'
import { gatewayLinesOf } from '@/lib/domain/ingress'
import { identityPolicyFromPublic } from '@/lib/domain/policy'
import { PUBLIC_CONFIG_QUERY_KEY, queryClient } from '@/lib/query'
import { defaultPublicConfig } from '@/lib/domain/publicConfigDefaults'
import { providerLabel } from '@/locales'
import { useBrandStore } from './brand'
/**
 * STACK_V1 PS-02：公开配置快照独立成域(取数 = vue-query 官方机制 ST-01/PS-03;
 * useQuery 挂 pinia setup = 活的 effect scope)。本域只读不写：写点在服务端,
 * 这里只有快照与派生面(品牌位另成一路 ⇒ `stores/brand.ts`)。
 */
const PUBLIC_CONFIG_TTL_MS = 60_000

export const usePublicConfigStore = defineStore('public-config', () => {
  const brand = useBrandStore()
  const publicConfig = ref<PublicConfigDto>(defaultPublicConfig(brand.brandName ?? ''))

  const q = useQuery(
    {
      queryKey: PUBLIC_CONFIG_QUERY_KEY,
      queryFn: () => authApi.publicConfig(),
      staleTime: PUBLIC_CONFIG_TTL_MS,
      refetchOnWindowFocus: true,
    },
    queryClient,
  )

/** 成功快照 → 展示快照(逐字段容错;`flush: 'sync'` = 读 brandName 即新值的品牌双闸契约)。 */
  watch(q.data, (c) => {
    if (!c) return
    publicConfig.value = {
      brand_name: c.brand_name || publicConfig.value.brand_name,
      registration_enabled: c.registration_enabled, login_password_enabled: c.login_password_enabled, email_otp_login_enabled: c.email_otp_login_enabled ?? false,
      email_enabled: c.email_enabled,
      oauth: { providers: Array.isArray(c.oauth?.providers) ? c.oauth.providers : [] },
      verification: c.verification && typeof c.verification.code_length === 'number'
        ? c.verification
        : publicConfig.value.verification,
      // HORIZON_V1 D5:身份策略边界(缺字段 = 保留现值,消费面逐字段容错)
      validation: c.validation ?? publicConfig.value.validation,
      // LUMEN D4:入口腿清单(缺字段 = 保留现值)
      ingress: Array.isArray(c.ingress) ? c.ingress : publicConfig.value.ingress ?? [],
      // STRATUM D8:运维登记的对外线路(缺字段 = 保留现值)
      ingress_lines: Array.isArray(c.ingress_lines)
        ? c.ingress_lines
        : publicConfig.value.ingress_lines ?? [],
      brand_color: c.brand_color ?? publicConfig.value.brand_color ?? '',
      invite_enabled: c.invite_enabled ?? publicConfig.value.invite_enabled ?? false,
      invite_required: c.invite_required ?? publicConfig.value.invite_required ?? false,
      landing_enabled: c.landing_enabled ?? publicConfig.value.landing_enabled ?? true,
      ecosystem_public: c.ecosystem_public ?? publicConfig.value.ecosystem_public ?? true,
      rankings_public: c.rankings_public ?? publicConfig.value.rankings_public ?? true,
      models_public: c.models_public ?? publicConfig.value.models_public ?? true,
      legal_privacy_enabled: c.legal_privacy_enabled ?? publicConfig.value.legal_privacy_enabled ?? false, legal_terms_enabled: c.legal_terms_enabled ?? publicConfig.value.legal_terms_enabled ?? false,
      site_avatar_url: c.site_avatar_url ?? publicConfig.value.site_avatar_url ?? '',
      redeem_code_url: c.redeem_code_url ?? publicConfig.value.redeem_code_url ?? '', redeem_code_note: c.redeem_code_note ?? publicConfig.value.redeem_code_note ?? '',
      community_groups: Array.isArray(c.community_groups) ? c.community_groups : publicConfig.value.community_groups ?? [],
      footer: c.footer ?? publicConfig.value.footer ?? { enabled: true, tagline: '', links: [], legal: '' },
      uptime_window_days: c.uptime_window_days ?? publicConfig.value.uptime_window_days ?? 30,
      // URANIUM_V1 D3(业主第九十一次令⑤):缺字段 = 保留现值(未升级后端放行)
      topup_enabled: c.topup_enabled ?? publicConfig.value.topup_enabled,
      withdraw_enabled: c.withdraw_enabled ?? publicConfig.value.withdraw_enabled,
      // CALIFORNIUM_V1 D1(CF-02):部署角色(缺字段 = 保留现值 standalone)
      deployment_role: c.deployment_role ?? publicConfig.value.deployment_role,
    }
    // 品牌位唯一写点在 brand store;本域只把服务端真值交给它
    brand.applyFromConfig(publicConfig.value.brand_name, publicConfig.value.brand_color ?? '')
  }, { flush: 'sync' })

  // HORIZON_V1 D7:刷新失败 = 降级警告(保留现值)
  watch(q.error, (e) => {
    if (e) notifyWarn('common.configRefreshFail')
  }, { flush: 'sync' })

  /** 立即重取一次(忽略 `staleTime`)；失败走上面的告警腿 */
  function fetchPublicConfig(): Promise<void> {
    return q.refetch().then(() => undefined)
  }

  /** 惰性 TTL 重取(路由导航 / 页签回前台)—— 时效判断由库给出 */
  function ensurePublicConfigFresh(): void {
    if (q.isStale.value) void q.refetch()
  }

/** OPAL_V1 D7:公网路由判据就绪等待(冷启动误弹登录的病灶;失败 = 安全锁)。 */
  async function ensurePublicConfigReady(): Promise<void> {
    if (q.status.value === 'pending') {
      try {
        await q.suspense()
      } catch {
        // 拉取失败 → 快照保留缺省(守卫仍按关态收敛 = 不误放行)
      }
    }
  }

  // ---- 派生消费面(全部 computed;快照迟到即随动,无第二份状态) ----
  const registrationEnabled = computed(() => publicConfig.value.registration_enabled)
  const inviteEnabled = computed(() => publicConfig.value.invite_enabled ?? false)
  const inviteRequired = computed(() => publicConfig.value.invite_required === true)
  const landingEnabled = computed(() => publicConfig.value.landing_enabled ?? true)
  const ecosystemEnabled = computed(() => publicConfig.value.ecosystem_public === true)
  const rankingsPublic = computed(() => publicConfig.value.rankings_public === true)
  /** STRONTIUM_V1 D6:模型列表免鉴权总闸(开 ⇒ /v1/models 匿名可拉;前端守卫显隐单源) */
  const modelsPublic = computed(() => publicConfig.value.models_public === true)
  /** STRONTIUM_V1 D14:网站图标 URL(空串 = 项目出厂图标;消费面 = applyFavicon) */
  const siteAvatarUrl = computed(() => publicConfig.value.site_avatar_url ?? '')
  /** MOSCOVIUM_V1 D7(令⑦):钱包兑换码板块二维码呈现面(空串 = 未配置 = 零新增) */
  const redeemCodeUrl = computed(() => publicConfig.value.redeem_code_url ?? '')
  const redeemCodeNote = computed(() => publicConfig.value.redeem_code_note ?? '')
  /** 令①:社群群组(空数组 = 顶栏无群组菜单) */
  const communityGroups = computed(() => publicConfig.value.community_groups ?? [])
  const footer = computed(() => publicConfig.value.footer ?? { enabled: true, tagline: '', links: [], legal: '' })
  /** IODINE_V1 D1（令①）:Uptime 日桶窗口（服务端设置键单源;缺字段 = 30）。 */
  const uptimeWindowDays = computed(() => publicConfig.value.uptime_window_days ?? 30)
  /** CALIFORNIUM_V1 D1(CF-02)→ EINSTEINIUM_V1 D1(EI-05):部署角色单源。 */
  const deploymentRole = computed(() => publicConfig.value.deployment_role ?? 'standalone')
  /** 历史角色(库为生产副本、每次发版覆盖);仅解析兼容,新部署不再使用。 */
  const isTestReplica = computed(() => deploymentRole.value === 'test-replica')
  /** 持久化测试环境(独立库,发版默认保留)。 */
  const isStaging = computed(() => deploymentRole.value === 'staging')
  const loginPasswordEnabled = computed(() => publicConfig.value.login_password_enabled)
  /** 业主令②:邮箱验证码登录(默认停用;后端字段缺失也按停用处理)。 */
  const emailOtpLoginEnabled = computed(() => publicConfig.value.email_otp_login_enabled === true)
  const emailEnabled = computed(() => publicConfig.value.email_enabled !== false)
  /** HARMONY_V1 D7:可用第三方登录 provider(registry 声明面驱动,零具名) */
  const oauthProviders = computed<OAuthProviderInfo[]>(
    () => publicConfig.value.oauth.providers ?? [],
  )
  /** 既有 string 消费面兼容(id 数组;绑定面等纯遍历用) */
  const oauthProviderIds = computed<string[]>(() => oauthProviders.value.map(p => p.id))
  /** 展示名单源:服务端 display_name 优先 → locale 键 → 首字母大写 */
  function oauthProviderLabel(id: string): string {
    const meta = oauthProviders.value.find(p => p.id === id)
    return meta?.display_name || providerLabel(id)
  }
  /** ZENITH_V1 D5:验证码策略匿名面(OTP 槽位/倒计时/提示文案参数化单源) */
  const verification = computed(() => {
    const v = publicConfig.value.verification
    return v
      ? { codeLength: v.code_length, ttlSecs: v.ttl_secs, resendIntervalSecs: v.resend_interval_secs, dailyLimit: v.daily_limit }
      : { codeLength: 6, ttlSecs: 600, resendIntervalSecs: 60, dailyLimit: 10 }
  })
  /** HORIZON_V1 D5:身份策略边界单源 —— zod 边界与文案插值一律吃本 computed */
  const validationPolicy = computed(() => identityPolicyFromPublic(publicConfig.value.validation))

  /** LUMEN_V1 D4:网关推理入口腿清单(唯一消费面 = API 密钥页「接入方式」卡) */
  const ingressLegs = computed<IngressLegDto[]>(() => publicConfig.value.ingress ?? [])

/** RUTHENIUM_V1 D2/V88:可调用线路全集(装配单源 `lib/ingress.ts::gatewayLinesOf`;空配置 = 空态卡)。 */
  const gatewayLines = computed(() => gatewayLinesOf(
    publicConfig.value.ingress_lines ?? [],
    ingressLegs.value.map(l => l.path),
  ))
  const gatewayBaseUrls = computed<string[]>(() => gatewayLines.value.map(l => l.url))

/** MOLYBDENUM_V1 D4(V113):装载相位三值互斥(卡级空态唯一判据来源)。 */
  const configPhase = computed<'loading' | 'error' | 'ready'>(() => {
    if (q.data.value) return 'ready'
    if (q.error.value) return 'error'
    return 'loading'
  })

  return {
    publicConfig,
    configPhase,
    fetchPublicConfig,
    ensurePublicConfigFresh,
    ensurePublicConfigReady,
    registrationEnabled,
    inviteEnabled,
    inviteRequired,
    landingEnabled,
    ecosystemEnabled,
    rankingsPublic,
    modelsPublic,
    siteAvatarUrl,
    redeemCodeUrl,
    redeemCodeNote,
    communityGroups,
    footer,
    uptimeWindowDays,
    deploymentRole,
    isTestReplica,
    isStaging,
    loginPasswordEnabled,
    emailOtpLoginEnabled,
    emailEnabled,
    oauthProviders,
    oauthProviderIds,
    oauthProviderLabel,
    verification,
    validationPolicy,
    ingressLegs,
    gatewayLines,
    gatewayBaseUrls,
  }
})
