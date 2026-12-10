<script setup lang="ts">
/**
 * OAuth 平台**新建页**(BERKELIUM_V1 D4,第九十四次业主令③)。
 *
 * 令源逐字:「新建 OAuth 平台的编辑配置要求使用独立的界面,而不是对话框。
 * 也不要命名为『新建自建 OAuth 平台』这样的病句。要求支持配置图标(URL)。」
 *
 * 设计约束(与 `OAuthProviderEditPage` 同族,单一配置表单方向):
 *  - 创建 = 独立路由页(`/console/oauth/providers/new`),对话框物理退役;
 *  - 字段集 = generic 自建平台全量声明(端点/映射/凭据)+ 图标 URL(可选);
 *  - 保存后返回列表(与编辑页 CREST D4 口径对称);条件不足时前端只做轻校验,
 *    权威校验仍在服务端(形态/唯一性/必填三面)。
 */
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { oauthAdminApi } from '@/oauth/api'
import { t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { PageHeader, PasswordInput } from '@/lib/components'
import { Spinner } from '@/components/ui/spinner'
import { Field, FieldLabel } from '@/components/ui/field'

const router = useRouter()
const LIST_PATH = '/console/oauth'

const form = ref({
  provider: '',
  display_name: '',
  icon_url: '',
  authorize_url: '',
  token_url: '',
  userinfo_url: '',
  scope: '',
  id_path: 'id',
  username_path: 'username',
  email_path: 'email',
  token_endpoint_auth: 'client_secret_post',
  client_id: '',
  client_secret: '',
})
const saving = ref(false)

const formValid = computed(() =>
  !!form.value.provider.trim()
  && !!form.value.display_name.trim()
  && !!form.value.authorize_url.trim()
  && !!form.value.token_url.trim()
  && !!form.value.userinfo_url.trim()
  && !!form.value.client_id.trim()
  && !!form.value.client_secret.trim(),
)

async function create(): Promise<void> {
  if (saving.value || !formValid.value) return
  saving.value = true
  try {
    await oauthAdminApi.create({
      provider: form.value.provider.trim(),
      display_name: form.value.display_name.trim(),
      icon_url: form.value.icon_url.trim() || undefined,
      config: {
        authorize_url: form.value.authorize_url.trim(),
        token_url: form.value.token_url.trim(),
        userinfo_url: form.value.userinfo_url.trim(),
        scope: form.value.scope.trim(),
        id_path: form.value.id_path.trim() || 'id',
        username_path: form.value.username_path.trim() || 'username',
        email_path: form.value.email_path.trim() || 'email',
        token_endpoint_auth: form.value.token_endpoint_auth.trim() || 'client_secret_post',
      },
      client_id: form.value.client_id.trim(),
      client_secret: form.value.client_secret,
    })
    notifySuccess('oauth.admin.created')
    await router.push(LIST_PATH)
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="flex min-w-0 flex-col gap-6">
    <PageHeader
      :title="t('oauth.admin.addTitle')"
      :back-to="LIST_PATH"
      :back-label="t('oauth.admin.backToList')"
    />
    <Card>
      <CardHeader>
        <!-- EINSTEINIUM_V1 D3：页题已承担「新建 OAuth 平台」；卡头不再复读
             (d01 同屏零重复文本门禁;描述保留 = 表单用途)。 -->
      </CardHeader>
      <CardContent>
        <form
          class="grid gap-4"
          novalidate
          @submit.prevent="create"
        >
          <div class="grid gap-3 sm:grid-cols-2">
            <Field>
              <FieldLabel for="oauth-new-provider">{{ t('oauth.admin.providerId') }}</FieldLabel>
              <Input
                id="oauth-new-provider"
                v-model="form.provider"
                class="font-mono"
                autocomplete="off"
                placeholder="keycloak"
              />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-display_name">{{ t('oauth.admin.displayName') }}</FieldLabel>
              <Input
                id="oauth-new-display_name"
                v-model="form.display_name"
                autocomplete="off"
              />
            </Field>
            <Field class="sm:col-span-2">
              <FieldLabel for="oauth-new-icon_url">{{ t('oauth.admin.iconUrl') }}</FieldLabel>
              <Input
                id="oauth-new-icon_url"
                v-model="form.icon_url"
                class="font-mono"
                type="url"
                autocomplete="off"
                placeholder="https://example.com/logo.svg"
              />
            </Field>
            <Field class="sm:col-span-2">
              <FieldLabel for="oauth-new-authorize_url">{{ t('oauth.fields.authorize_url') }}</FieldLabel>
              <Input
                id="oauth-new-authorize_url"
                v-model="form.authorize_url"
                class="font-mono"
                type="url"
                autocomplete="off"
              />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-token_url">{{ t('oauth.fields.token_url') }}</FieldLabel>
              <Input
                id="oauth-new-token_url"
                v-model="form.token_url"
                class="font-mono"
                type="url"
                autocomplete="off"
              />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-userinfo_url">{{ t('oauth.fields.userinfo_url') }}</FieldLabel>
              <Input
                id="oauth-new-userinfo_url"
                v-model="form.userinfo_url"
                class="font-mono"
                type="url"
                autocomplete="off"
              />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-scope">{{ t('oauth.fields.scope') }}</FieldLabel>
              <Input
                id="oauth-new-scope"
                v-model="form.scope"
                class="font-mono"
                autocomplete="off"
              />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-token_endpoint_auth">{{ t('oauth.fields.token_endpoint_auth') }}</FieldLabel>
              <Input
                id="oauth-new-token_endpoint_auth"
                v-model="form.token_endpoint_auth"
                class="font-mono"
                autocomplete="off"
              />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-id_path">{{ t('oauth.fields.id_path') }}</FieldLabel>
              <Input id="oauth-new-id_path" v-model="form.id_path" class="font-mono" autocomplete="off" />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-username_path">{{ t('oauth.fields.username_path') }}</FieldLabel>
              <Input id="oauth-new-username_path" v-model="form.username_path" class="font-mono" autocomplete="off" />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-email_path">{{ t('oauth.fields.email_path') }}</FieldLabel>
              <Input id="oauth-new-email_path" v-model="form.email_path" class="font-mono" autocomplete="off" />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-client_id">{{ t('oauth.admin.clientId') }}</FieldLabel>
              <Input
                id="oauth-new-client_id"
                v-model="form.client_id"
                class="font-mono"
                autocomplete="off"
              />
            </Field>
            <Field>
              <FieldLabel for="oauth-new-client_secret">{{ t('oauth.admin.clientSecret') }}</FieldLabel>
              <PasswordInput
                id="oauth-new-client_secret"
                v-model="form.client_secret"
                autocomplete="new-password"
              />
            </Field>
          </div>
          <div class="flex justify-end gap-2">
            <Button type="button" variant="outline" @click="router.push(LIST_PATH)">
              {{ t('common.cancel') }}
            </Button>
            <Button type="submit" :disabled="!formValid || saving">
              <Spinner v-if="saving" data-icon="inline-start" />
              {{ t('common.create') }}
            </Button>
          </div>
        </form>
      </CardContent>
    </Card>
  </div>
</template>
