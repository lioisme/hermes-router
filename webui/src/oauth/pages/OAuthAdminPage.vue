<script setup lang="ts">
/**
 * 第三方平台管理页(VANTAGE_V1 D8 / REQ-04,VO-01 管理侧根因清算):
 * OAuth 治理的**唯一**管理界面 —— 旧形态是控制台设置页「身份」分区内嵌
 * `OAuthProvidersCard` + 同页再摊 state TTL 与账号年龄两卡。
 *
 * 三区:①平台目录(内置 ∪ 自建凭据治理 + 绑定面 VO-09);②授权流程参数
 * (state TTL;RHODIUM_V1 D11:账号年龄门槛改**按平台**,编辑面在各平台编辑页);
 * ③注册总闸(`oauth_signup_enabled`,与站内注册门解耦 —— HARMONY D8 语义)。
 *
 * 全部呈现声明驱动:平台清单/可配置字段由后端 registry 下发(N5 零具名),
 * 图标经 Lobe 全量池 `assets/lobe/` + `icon_key`;设置写入一律即时单键 PATCH(SUMMIT D3)。
 */
import { onMounted, ref } from 'vue'
import { notifyError, notifySuccess } from '@/lib/notify'
import { SETTINGS_KEYS, settingsApi } from '@/api'
import { useSettingsBounds } from '@/composables/useSettingsBounds'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { NumberInput } from '@/lib/components'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { PageHeader } from '@/lib/components'
import { t } from '@/locales'
import { OAuthProvidersCard } from '@/lib/components'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'

/** 设置写响应快照(与 ConsoleSettingsPage 同法派生,零重复类型面) */
type SettingsSnapshot = Awaited<ReturnType<typeof settingsApi.updateSettings>>

const loading = ref(true)
const busy = ref<string | null>(null)

const oauthSignupEnabled = ref(true)
const stateTtl = ref<number | undefined>(600)

// HORIZON_V1 D5(NM-35):区间与默认值单源 = 服务端 bounds(旧 120/1800 与
// 0/36500 的本地副本退役;PUT 域校验与本页预校验同一张表)
const { applyBounds, numericInvalid } = useSettingsBounds()

async function applySnapshot(s: SettingsSnapshot): Promise<void> {
  applyBounds(s.bounds)
  oauthSignupEnabled.value = Boolean(s.oauth_signup_enabled)
  stateTtl.value = s.oauth_state_ttl_secs ?? 600
}

onMounted(async () => {
  try {
    void applySnapshot(await settingsApi.settings())
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
})

/** 即时单键 PATCH(SUMMIT D3 独立开关口径);公共配置失效现由 SDK 写方法内建发射(ST-04) */
async function patch(body: Record<string, unknown>): Promise<void> {
  const key = Object.keys(body)[0]!
  if (busy.value)
    return
  busy.value = key
  try {
    void applySnapshot(await settingsApi.updateSettings(body))
    notifySuccess('common.updateSuccess')
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = null
  }
}

function toggleSignup(next: boolean): Promise<void> {
  return patch({ oauth_signup_enabled: next })
}
function saveStateTtl(): Promise<void> {
  if (numericInvalid(stateTtl.value, SETTINGS_KEYS.oauthStateTtlSecs))
    return Promise.resolve()
  return patch({ oauth_state_ttl_secs: stateTtl.value! })
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <!-- IRIDIUM D9(业主要求⑨「整理界面内的功能,排版要求合理规范」):
         ① `:description` **不是 PageHeader 的 prop**(它只有 title/subtitle/loading/backTo)⇒
            页说明此前从未渲染(LUMEN 期 `CardDescription` 漏 import 同一盲区:模板内
            组件与 prop 名 vue-tsc 零覆盖 ⇒ 判据只能是真挂载断言);
         ② 三分区纵排(序被 OSMIUM D13 改为「通用设置在前、平台清单在后」,见下方);
         ③ 三处 `max-w-xl` 删除 = 「一屏三种密度」的直接来源(清单卡全宽、策略卡被截在半宽),
            同一页面内卡片宽度必须同源。 -->
    <PageHeader
      :title="t('oauth.admin.pageTitle')"
    />

    <!-- OSMIUM_V1 D13(业主要求⑪「通用设置在第三方平台列表上方」):序改为
         ① 授权流程参数(state TTL)→ ② 注册总闸 → ③ 平台清单。
         顺序 = 行为判据(见 `oauth-admin-split.spec` 与 e2e `j21`),不是观感偏好。 -->
    <!-- 授权流程参数(FORGE D10 / APOGEE G4:键与控件四端对等;
         RHODIUM D11:账号年龄门槛已改按平台 ⇒ 本页只剩 state TTL 一枚参数卡) -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('oauth.stateTtl.title') }}</CardTitle>
        <CardDescription>{{ t('oauth.stateTtl.intro') }}</CardDescription>
      </CardHeader>
      <CardContent>
        <Skeleton
          v-if="loading"
          class="h-24"
        />
        <form
          v-else
          novalidate
          @submit.prevent="saveStateTtl"
        >
          <FieldGroup>
            <Field>
              <FieldLabel for="oauth-state-ttl">{{ t('oauth.stateTtl.ttl') }}</FieldLabel>
              <NumberInput
                id="oauth-state-ttl"
                v-model="stateTtl"
                class="max-w-32 tabular-nums"
              />
            </Field>
            <div>
              <Button
                type="submit"
                :disabled="busy !== null || numericInvalid(stateTtl, SETTINGS_KEYS.oauthStateTtlSecs)"
              >
                {{ t('consoleSettings.save') }}
              </Button>
            </div>
          </FieldGroup>
        </form>
      </CardContent>
    </Card>

    <!-- 注册总闸(HARMONY D8:与站内注册门解耦;即时单键 PATCH + 公共配置总线) -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('oauth.signupLabel') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <Skeleton
          v-if="loading"
          class="h-8 w-40"
        />
        <Switch
          v-else
          data-testid="oauth-signup-switch"
          :aria-label="t('oauth.signupLabel')"
          :model-value="oauthSignupEnabled"
          :disabled="busy !== null"
          @update:model-value="toggleSignup"
        />
      </CardContent>
    </Card>

    <!-- 平台清单(通用于本页的两枚设置在上方 ⇒ 业主要求⑪) -->
    <OAuthProvidersCard />
  </div>
</template>
