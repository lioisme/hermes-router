<script setup lang="ts">
/**
 * Telegram Login Widget 桥接(UNPENTENNIUM D1,业主令①):Telegram 无 OAuth2
 * 授权码流,标准登录 = 官方 widget 脚本(bot token 服务端 HMAC 核验)。
 *
 * 本组件只做**协议桥**:调用方(oauthApi.start / linkStart)取得 bot_username
 * 与 state 后装配本组件 → 官方按钮授权 → 载荷经 `/auth?code=<payload>&state=`
 * 桥接到既有回调页 —— 登录/绑定闭环(会话落地 / 绑定跳转 / 错误呈现)全复用,
 * 零第二份实现。CSP = web.rs `script-src https://telegram.org` +
 * `frame-src https://oauth.telegram.org`(不放行则 widget 静默不渲染)。
 * 平台具名豁免 = widget 协议本身 bespoke。
 * (按钮清单仍零平台具名:分叉由 start 出参 `login_mode` 数据驱动)。
 */
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { t } from '@/locales'

const props = defineProps<{
  providerId: string
  botUsername: string
  state: string
}>()

const router = useRouter()
const mount = ref<HTMLDivElement | null>(null)
const failed = ref(false)
const GLOBAL_CB = `__oauthWidgetAuth_${props.providerId.replace(/[^a-z0-9]/gi, '')}`
const SCRIPT_ID = `telegram-widget-script-${props.providerId}`

function onAuth(user: Record<string, unknown>): void {
  // 载荷桥接:code = widget 载荷 JSON(后端 telegram exchange() 内核验 hash/auth_date)
  void router.push({
    path: '/auth',
    query: { provider: props.providerId, code: JSON.stringify(user), state: props.state },
  })
}

onMounted(() => {
  ;(window as unknown as Record<string, unknown>)[GLOBAL_CB] = onAuth
  // 重复装配(SPA 内二次进入)时先清旧脚本再重挂 —— widget 脚本只在装载时扫描
  document.getElementById(SCRIPT_ID)?.remove()
  const s = document.createElement('script')
  s.id = SCRIPT_ID
  s.src = 'https://telegram.org/js/telegram-widget.js?22'
  s.async = true
  s.dataset.telegramLogin = props.botUsername
  s.dataset.size = 'large'
  s.dataset.onauth = `${GLOBAL_CB}(user)`
  s.onerror = () => {
    failed.value = true
  }
  mount.value?.appendChild(s)
})

onBeforeUnmount(() => {
  document.getElementById(SCRIPT_ID)?.remove()
  delete (window as unknown as Record<string, unknown>)[GLOBAL_CB]
})
</script>

<template>
  <div
    class="flex flex-col items-center gap-2"
    data-testid="oauth-widget-arm"
  >
    <div
      ref="mount"
      class="flex min-h-10 items-center justify-center"
    />
    <p
      v-if="failed"
      class="text-destructive text-xs"
    >
      {{ t('oauth.widgetLoadFailed') }}
    </p>
  </div>
</template>
