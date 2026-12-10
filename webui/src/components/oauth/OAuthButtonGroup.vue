<script setup lang="ts">
/**
 * VANTAGE_V1 D9(V-OAT-04 三件套之二):登录/注册页第三方登录按钮组 ——
 * 遍历 `/api/v1/public/config` 声明面(registry 唯一事实源,零平台具名 N5),
 * 出站发起一律经域内 `oauthApi.start`(VO-05 根因清算:登录页旧直调
 * `authApi.oauthStart`,域包装形同虚设)。
 *
 * 待绑定源在跳转前落域内存档(`setPendingProvider`):未配置
 * `public_base_url` 时平台不回传 provider,回调页据此归位(V-OAT 链)。
 */
import { ref } from 'vue'
import { notifyError } from '@/lib/notify'
import { LoadingButton } from '@/lib/components'
import { usePublicConfigStore } from '@/stores/public-config'
import { t } from '@/locales'
import OAuthProviderIcon from '@/components/oauth/OAuthProviderIcon.vue'
import TelegramLoginWidget from '@/components/oauth/TelegramLoginWidget.vue'
import { oauthApi } from '@/oauth/api'
import { setPendingProvider } from '@/oauth/pending'

const config = usePublicConfigStore()
const pending = ref<string | null>(null)
// UNPENTENNIUM D1:widget 形态装配态(start 出参 login_mode 数据驱动,零平台具名)
const widgetArm = ref<{ provider: string; botUsername: string; state: string } | null>(null)

async function start(provider: string): Promise<void> {
  pending.value = provider
  setPendingProvider(provider)
  try {
    const res = await oauthApi.start(provider)
    // widget 形态(Telegram):不跳转 —— 携 bot_username + state 装配官方 widget,
    // 载荷由桥接组件送既有 /auth 回调页(登录/绑定闭环全复用)
    if (res.login_mode === 'widget') {
      widgetArm.value = {
        provider,
        botUsername: res.bot_username ?? '',
        state: res.state ?? '',
      }
      pending.value = null
      return
    }
    // HORIZON exempt(TST-13):成功即整页跳转 authorize_url,吐司无意义
    window.location.href = res.authorize_url!
  }
  catch (e) {
    notifyError(e)
    pending.value = null
  }
}
</script>

<template>
  <!-- YTTRIUM_V1 D5.3(第三十八次业主后令⑨):「或」分隔线 + 统一规格按钮
       (旧裸按钮堆 = 与密码表单无视觉断点,层次读不出「两条登录路径」) -->
  <div
    v-if="config.oauthProviders.length"
    class="flex flex-col gap-3"
    data-testid="oauth-button-group"
  >
    <div
      class="flex items-center gap-3"
      data-testid="oauth-divider"
      aria-hidden="true"
    >
      <span class="h-px flex-1 bg-border" />
      <span class="text-muted-foreground text-xs">{{ t('oauth.orContinueWith') }}</span>
      <span class="h-px flex-1 bg-border" />
    </div>
    <LoadingButton
      v-for="p in config.oauthProviders"
      :key="p.id"
      type="button"
      variant="outline"
      class="w-full"
      :loading="pending === p.id"
      :disabled="pending !== null && pending !== p.id"
      :data-testid="`oauth-login-${p.id}`"
      @click="start(p.id)"
    >
      <OAuthProviderIcon
        v-if="pending !== p.id"
        :icon-key="p.icon_key"
        :provider="p.id"
        data-icon="inline-start"
      />
      {{ t('oauth.continueWith', { provider: config.oauthProviderLabel(p.id) }) }}
    </LoadingButton>
    <TelegramLoginWidget
      v-if="widgetArm"
      :key="widgetArm.state"
      :provider-id="widgetArm.provider"
      :bot-username="widgetArm.botUsername"
      :state="widgetArm.state"
    />
  </div>
</template>
