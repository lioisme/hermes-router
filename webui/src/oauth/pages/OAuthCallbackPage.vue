<script setup lang="ts">
/**
 * OAuth 回调页(AURUM_V1 D8;路由 /auth;HARMONY_V1 D7 工厂化):读取
 * ?code&state&provider → POST /auth/oauth/{provider}/callback(state 双重提交
 * 由后端 cookie 闭环)→ 登录模式落地 TokenPair / 绑定模式回设置页。
 * provider 解析序:query.provider(redirect_uri 携带)→ start 时落地的
 * localStorage 快照 → 唯一已配置 provider;全部落空 → 回登录页。
 * guest/authed 双态可达(绑定流由已登录用户发起),故路由不设 guestOnly。
 */
import { TriangleAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { notifyErrorText, notifySuccess } from '@/lib/notify'
import { userProfilePath } from '@/lib/userNav'
import { oauthApi } from '../api'
import { clearPendingProvider, getPendingProvider } from '../pending'
import { oauthErrorMessage } from '@/api'
import { postLoginTarget } from '@/router/guards'
import { useSessionStore } from '@/stores/session'
import { usePublicConfigStore } from '@/stores/public-config'
import { t } from '@/locales'
import AuthShell from '@/components/layout/AuthShell.vue'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Spinner } from '@/components/ui/spinner'

// FORGE_V1 D8:待绑定快照归域内 pending 单源

const session = useSessionStore()
const config = usePublicConfigStore()
const router = useRouter()
const route = useRoute()

const status = ref<'working' | 'error'>('working')
const errorMessage = ref('')

/** HARMONY_V1 D7:provider 身份解析(呈现层零具名) */
function resolveProvider(): string | null {
  const fromQuery = route.query.provider
  if (typeof fromQuery === 'string' && fromQuery) return fromQuery
  try {
    const pending = getPendingProvider()
    if (pending) return pending
  }
  catch { /* ignore */ }
  if (config.oauthProviders.length === 1) return config.oauthProviders[0]!.id
  return null
}

onMounted(async () => {
  const code = route.query.code
  const state = route.query.state
  const oauthError = route.query.error
  // 无回调参数(直接访问)→ 回登录页;平台拒绝授权(error=access_denied)→ 错误态
  if (typeof code !== 'string' || typeof state !== 'string') {
    if (typeof oauthError === 'string') {
      status.value = 'error'
      errorMessage.value = t('oauth.denied')
      return
    }
    void router.replace('/login')
    return
  }
  const provider = resolveProvider()
  if (!provider) {
    status.value = 'error'
    errorMessage.value = t('common.errOauthStateInvalid')
    return
  }
  try {
    const result = await oauthApi.callback(provider, code, state)
    clearPendingProvider()
    const kind = await session.completeOAuth(result)
    if (kind === 'linked') {
      // VANTAGE_V1 D8(VO-04):品牌名单源 = ui store(display_name 优先);
      // CLARITY_V1 D6(要求④):绑定成功落本人资料页的「第三方登录」段
      // (`/connections` 专属页已退役;UNQUADUNIUM_V1 令⑧:优先 `/id/{username}`)
      notifySuccess('oauth.linkedSuccess', { provider: config.oauthProviderLabel(provider) })
      void router.push(userProfilePath(session.me?.user))
    } else {
      notifySuccess('auth.welcomeBack')
      await router.push(postLoginTarget(route.query as Record<string, unknown>))
    }
  }
  catch (e) {
    status.value = 'error'
    // SPECTRUM_V1 D8:link 模式会话过期/状态无效语境化呈现
    errorMessage.value = oauthErrorMessage(e)
    // HORIZON_V1 D7(TST-15):失败除内联卡外必吐司(仅成功吐司态清零)
    notifyErrorText(oauthErrorMessage(e))
  }
})
</script>

<template>
  <AuthShell>
    <Card class="w-full max-w-sm">
      <CardHeader class="text-center">
        <CardTitle class="text-xl">
          {{ t('oauth.callbackTitle') }}
        </CardTitle>
        <CardDescription>{{ t('oauth.callbackDesc') }}</CardDescription>
      </CardHeader>
      <CardContent class="flex flex-col items-center gap-4 pb-6">
        <template v-if="status === 'working'">
          <Spinner class="size-6" />
        </template>
        <template v-else>
          <div class="flex items-center gap-2 text-sm text-destructive">
            <MorphIcon :icon="TriangleAlert" reducedMotion="user" class="size-4" />
            {{ errorMessage }}
          </div>
          <Button
            variant="outline"
            class="w-full"
            @click="router.replace('/login')"
          >
            {{ t('oauth.backToLogin') }}
          </Button>
        </template>
      </CardContent>
    </Card>
  </AuthShell>
</template>
