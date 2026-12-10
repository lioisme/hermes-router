import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import { accessToken, authApi, clearTokens, hasPersistentRefresh, loadRefreshToken, normalizeError, storeTokens } from '@/api'
import type { MeResponse, TokenPair } from '@/api'
import { notifyWarn } from '@/lib/notify'
import { useUiStore } from '@/stores/ui'

export const useSessionStore = defineStore('session', () => {
  const me = ref<MeResponse | null>(null)
  const ready = ref(false)

  const isAuthed = computed(() => accessToken.value !== null)
  const isAdmin = computed(() => me.value?.user.is_admin ?? false)
  /**
   * CAESIUM_V1 D8(业主要求⑧ · 不变量 V50):chrome 首帧的管理域判定。
   * 根因 = 侧栏条目在 `probe()` 完成前按 `isAdmin=false` 渲染,探测落地后
   * ~12 条管理条目一次性弹出 = 业主所见「刷新时侧栏在动」。
   * 会话未就位时读上一次登录的角色快照(`ui.adminRoleHint`),就位后一律读权威值。
   * ⚠ **只**供导航条目可见性;路由守卫与一切数据面读 `isAdmin` ——
   * 权限的唯一事实源始终是服务端(`AdminContext`),快照最坏后果是多看一帧条目。
   */
  const chromeIsAdmin = computed(() =>
    ready.value ? isAdmin.value : useUiStore().adminRoleHint,
  )
  const displayName = computed(() => me.value?.user.username ?? '')
  /** ATLAS_V1 D4:null = 未绑定邮箱 */
  const email = computed(() => me.value?.user.email ?? null)
  const bearerToken = computed(() => accessToken.value)

  async function fetchMe(): Promise<MeResponse> {
    const data = await authApi.me()
    me.value = data
    return data
  }

  // CAESIUM_V1 D8(要求⑧/V50):角色快照 = me 的派生写点(登录/注册/探测/登出
  // 四条路径都汇于此,不留第二份)。
  watch(me, (v) => {
    useUiStore().noteAdminRole(v?.user.is_admin ?? false)
  })

  /** SUMMIT_V1 D3(业主要求③):会话快照就地打补丁 —— 兑换/调整等写操作响应
   * 携带权威值(如 balance)时回写 me,避免其他消费页(个人资料等)读到旧余额
   * 而须重进/刷新 */
  function patchMe(patch: Partial<MeResponse>): void {
    if (me.value) me.value = { ...me.value, ...patch }
  }

  async function login(username: string, password: string, remember: boolean): Promise<void> {
    me.value = await authApi.login(username, password, remember)
  }

  /** 业主令②:邮箱验证码登录(与密码/第三方并列;后端默认停用)。 */
  async function loginWithEmailCode(email: string, code: string, remember: boolean): Promise<void> {
    me.value = await authApi.emailOtpVerify(email, code, remember)
  }

  /** AURUM_V1 D8:OAuth 回调结果落地(登录 = 存 token + 拉 me;
   * 绑定 = 仅刷新 me 显示面)。返回落地形态供回调页路由分流。 */
  async function completeOAuth(
    result: TokenPair | { linked: true; provider: string },
  ): Promise<'login' | 'linked'> {
    if ('access_token' in result) {
      storeTokens(result.access_token, result.refresh_token, true)
      await fetchMe()
      return 'login'
    }
    // HORIZON_V1 D7(TST-16):绑定态 me 刷新失败 = 降级警告(绑定流程不受影响,但目录/资料可能滞后)
    await fetchMe().catch(() => notifyWarn('common.meRefreshFail'))
    return 'linked'
  }

  /** 注册 + 自动登录;PORTAL_V3 返回是否需要邮箱验证码(真 = 未登录,
   * 前端验证码步完成后自行 login);ATLAS_V1 D4:email 可选 */
  async function register(body: { username: string; email?: string; password: string; invite?: string }): Promise<boolean> {
    const { me: data, verificationRequired } = await authApi.register(body)
    me.value = data
    return verificationRequired
  }

  /**
   * 应用启动时的静默会话恢复：access 可用则拉 me；否则尝试 refresh。
   * 错误语义（HARDEN_V1 T4.2）：仅会话失效类（401/403）清 token；
   * 429 限流/网络异常/5xx 属暂态错误，保持登录态等待下一次路由切换重试，
   * 不得把用户踢回登录页。
   */
  async function probe(): Promise<void> {
    if (ready.value) return
    try {
      if (accessToken.value) {
        await fetchMe()
      }
      else if (loadRefreshToken()) {
        const pair = await authApi.refresh()
        if (pair) {
          storeTokens(pair.access_token, pair.refresh_token, hasPersistentRefresh())
          await fetchMe()
        }
      }
    }
    catch (e) {
      const err = normalizeError(e)
      if (err.isSessionInvalid) {
        clearTokens()
        me.value = null
        // OBSIDIAN_V1 D9(业主要求⑭):probe 只在**持有时**才会进入本分支
        // (无 token 时 probe 不发请求),走到这里 = 用户原有会话已失效。
        // 旧形态静默清 token + 跳登录 ⇒ 用户看到「莫名其妙被登出」,
        // 且这条路径不在任何吐司清单里(此前多次整改仍漏的类别 B 缺口)。
        notifyWarn('auth.sessionExpired')
      }
      // 暂态错误（429/网络/5xx）：保留令牌，ready 置位让路由放行，
      // 页面级请求会自行携带有效 access（或再次触发单飞刷新）
    }
    finally {
      ready.value = true
    }
  }

  let probeOnce: Promise<void> | null = null

  /** 守卫/页面等待会话恢复完成（单飞） */
  function ensureReady(): Promise<void> {
    if (ready.value) return Promise.resolve()
    if (!probeOnce) probeOnce = probe().finally(() => (probeOnce = null))
    return probeOnce
  }

  /** 清空本地会话（登出或被广播下线） */
  function reset() {
    clearTokens()
    me.value = null
  }

  return { me, ready, isAuthed, isAdmin, chromeIsAdmin, displayName, email, bearerToken, login, loginWithEmailCode, register, completeOAuth, logout: reset, reset, probe, ensureReady, fetchMe, patchMe }
})
