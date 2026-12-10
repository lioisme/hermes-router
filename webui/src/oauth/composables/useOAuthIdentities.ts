/**
 * VANTAGE_V1 D9(V-VO-04 三件套之一):身份链接状态机 —— 目录读取 +
 * 绑定/解绑/档案刷新三个写动作的唯一实现。
 *
 * 消费方 = `OAuthIdentitiesCard`(互联页 / 设置页摘要 / 登录页复用同一逻辑),
 * 宿主页面零 `authApi.oauth*` 触达(FG7 审计臂),零第二份绑定实现(VO-06 根因)。
 *
 * 更新范式 = ATLAS D3 行级就地快照(后端写响应不含目录行形态时按注释豁免整取);
 * 反馈范式 = V12 写后必吐司(成功/失败均吐司,文案 i18n 键);startLink 成功态 =
 * 整页跳转 authorize_url,吐司无意义(HORIZON exempt,TST-14)。
 */
import { computed, ref } from 'vue'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { oauthErrorMessage } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useConfirm } from '@/composables/useConfirm'
import { usePublicConfigStore } from '@/stores/public-config'
import { t } from '@/locales'
import { oauthApi, type OAuthDirectory, type OAuthDirectoryEntry } from '../api'
import { setPendingProvider } from '../pending'

export function useOAuthIdentities() {
const config = usePublicConfigStore()
  const { ask } = useConfirm()
  /** 行级动作忙态(provider id;防连点 + 行内 Spinner) */
  const busy = ref<string | null>(null)
  /** UNPENTENNIUM D1:widget 形态装配态(linkStart 出参 login_mode 驱动,零平台具名) */
  const widgetArm = ref<{ provider: string; botUsername: string; state: string } | null>(null)

  // immediate:false ⇒ 取数时机由消费方掌控(只读态零请求;交互态 onMounted 一发)
  const handle = useAsyncData<OAuthDirectory>(
    async signal => oauthApi.directory(signal),
    { immediate: false, arrayKey: 'providers' },
  )

  /** 目录行(消费方面向数组,不感知响应外层对象) */
  const rows = computed<OAuthDirectoryEntry[]>(() => handle.data.value?.providers ?? [])
  /**
   * 自助解绑是否开放(OBSIDIAN_V2 要求⑩):服务端裁决位(`oauth_unbind_enabled`,
   * 预置 false)⇒ 互联页据此隐藏解绑入口,与管理端开关同源。
   */
  const unbindEnabled = computed(() => handle.data.value?.unbindEnabled ?? true)

  function label(provider: string): string {
    return config.oauthProviderLabel(provider)
  }

  /** 绑定跳转:授权 URL 由服务端产出(前端零端点拼装);待绑定源在域内落存;
   *  widget 形态(Telegram)不跳转 —— 装配官方 widget,载荷桥接既有 /auth 回调页 */
  async function startLink(provider: string, currentPassword?: string): Promise<void> {
    busy.value = provider
    try {
      const res = await oauthApi.linkStart(provider, currentPassword)
      if (res.login_mode === 'widget') {
        widgetArm.value = {
          provider,
          botUsername: res.bot_username ?? '',
          state: res.state ?? '',
        }
        return
      }
      setPendingProvider(provider)
      // HORIZON exempt(TST-14):成功即整页跳转 authorize_url,吐司无意义
      window.location.href = res.authorize_url!
    }
    catch (e) {
      // SPECTRUM_V1 D8:会话过期/当前密码错误语境化呈现(不入全局错误表防误标)
      notifyErrorText(oauthErrorMessage(e))
    }
    finally {
      busy.value = null
    }
  }

  /** 解绑:破坏性 → 前置确认;DELETE 无行快照 ⇒ 本地改写该行(零整取) */
  async function unbind(provider: string): Promise<void> {
    // 要求⑩双保险:入口 normally 已按 `unbindEnabled` 隐藏;此处防陈旧快照
    if (!unbindEnabled.value)
      return
    const ok = await ask({
      title: t('oauth.unbindConfirmTitle', { provider: label(provider) }),
      body: t('oauth.unbindConfirmBody'),
      confirmText: t('oauth.unbind'),
      destructive: true,
    })
    if (!ok)
      return
    busy.value = provider
    try {
      await oauthApi.unbind(provider)
      notifySuccess('oauth.unbound', { provider: label(provider) })
      // SPECTRUM D5 exempt: DELETE 无行快照,目录位以服务端裁决为准就地降级
      handle.patchItem<OAuthDirectoryEntry>(
        i => i.id === provider,
        i => ({ ...i, linked: false, identity: null }),
      )
    }
    catch (e) {
      notifyError(e)
    }
    finally {
      busy.value = null
    }
  }

  /** 档案刷新(FORGE D9 服务端出站腿):成功即原位换快照 */
  async function refresh(provider: string): Promise<void> {
    busy.value = provider
    try {
      const updated = await oauthApi.refreshProfile(provider)
      handle.patchItem<OAuthDirectoryEntry>(
        i => i.id === provider,
        i => ({ ...i, identity: updated, linked: true }),
      )
      notifySuccess('oauth.profileRefreshed', { provider: label(provider) })
    }
    catch (e) {
      notifyErrorText(oauthErrorMessage(e))
    }
    finally {
      busy.value = null
    }
  }

  return {
    rows,
    unbindEnabled,
    loading: handle.loading,
    error: handle.error,
    loadedOnce: handle.loadedOnce,
    phase: handle.phase,
    run: handle.run,
    busy,
    label,
    startLink,
    unbind,
    refresh,
    widgetArm,
  }
}
