<script setup lang="ts">
/**
 * OAuth 提供方**编辑页**(CHROMA_V1 D5,业主要求⑤「列表仅展示列表,编辑时可以编辑
 * 每一个配置」+「密钥要求支持查看」)。
 *
 * 三条设计约束:
 *  1. **泛化渲染**:可改字段全部来自服务端下发的 `config_fields` 声明
 *     (内置 = 驱动声明的覆盖位,自建 = generic 全量)⇒ 前端零平台具名(审计 N5);
 *     `kind === 'url'` 才给 `type=url`,其余 `type=text`,禁按平台名分叉。
 *  2. **懒 reveal + 竞态守卫**:密文只在打开本页时取一次(旧形态在**列表加载期**
 *     对每个 `has_secret` 平台各打一次解密请求);回填仅当「仍在同一提供方
 *     且用户尚未输入」时发生 —— 逐字复用 `ProviderEditPage` 的 ZENITH D6 范式,
 *     否则慢响应会把管理员刚打的字盖掉。
 *  3. **保存后返回列表**(与提供商表单对称,CREST D4 口径);启停是即时单键 PATCH,
 *     不随 Save 走(行内 Switch 同一语义,两处不产生第二套)。
 *
 * 后端 PUT 是「顶层三态 PATCH + `config` 整列替换」⇒ 一次 Save 提交全表单
 * (任务书 Q5 拍板:不做逐字段端点,收益仅「少点一次钮」)。
 */
import { onMounted, ref } from 'vue'
import { MorphIcon } from 'morphicons/vue'
import { ExternalLink } from 'lucide'
import { useRoute, useRouter } from 'vue-router'
import { oauthAdminApi } from '@/oauth/api'
import type { OAuthConfigFieldDto, OAuthProviderAdminDto } from '@/api'
import { t, type MessageKey } from '@/locales'
import { notifyError, notifyErrorText, notifySuccess, notifyWarn } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { PageHeader } from '@/lib/components'
import { PasswordInput } from '@/lib/components'
import { OAuthProviderIcon } from '@/lib/components'
import { Field, FieldLabel } from '@/components/ui/field'

const route = useRoute()
const router = useRouter()

const provider = String(route.params.provider ?? '').trim().toLowerCase()
const loading = ref(true)
const saving = ref(false)
const detail = ref<OAuthProviderAdminDto | null>(null)

const displayName = ref('')
/** BERKELIUM_V1 D4(令③):图标 URL(仅自建平台可见;空串 = 显式清除) */
const iconUrl = ref('')
const clientId = ref('')
/** undefined = 尚未回看(提交时不发该字段 = 后端保留原密文);'' = 显式空 */
const clientSecret = ref<string | undefined>(undefined)
/** 声明字段的编辑值:field key → value */
const configValues = ref<Record<string, string>>({})
/** 非整数输入的字段标签(buildConfig 拦下保存时用于吐司定位) */
const invalidNumberField = ref('')

const LIST_PATH = '/console/oauth'

/** 字段标签语种单源:`oauth.fields.${key}` 命中用之,回落驱动声明的 label */
function fieldLabel(f: OAuthConfigFieldDto): string {
  const key = `oauth.fields.${f.key}`
  const rendered = t(key as MessageKey)
  return rendered === key ? f.label : rendered
}

/** 表单态一律字符串(Switch 用 'true'/'false');提交时按 kind 归回 JSON 形态。 */
function seedValue(f: OAuthConfigFieldDto, raw: unknown): string {
  if (f.kind === 'switch') return raw === true ? 'true' : 'false'
  // 逐型取文本:声明值只可能是标量,`String(object)` 的默认串化即是缺陷形态
  if (typeof raw === 'string') return raw
  if (typeof raw === 'number' || typeof raw === 'boolean') return String(raw)
  return ''
}

function seed(p: OAuthProviderAdminDto): void {
  displayName.value = p.display_name
  iconUrl.value = p.icon_url ?? ''
  clientId.value = p.client_id
  configValues.value = Object.fromEntries(
    p.config_fields.map(f => [f.key, seedValue(f, p.config?.[f.key])]),
  )
}

async function load(): Promise<void> {
  loading.value = true
  try {
    const all = await oauthAdminApi.list()
    const found = all.find(p => p.provider === provider) ?? null
    detail.value = found
    if (!found) {
      notifyErrorText(t('oauth.admin.notFound'))
      return
    }
    seed(found)
    if (found.has_secret) void reveal()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
}

/**
 * 密文回看(要求⑤「密钥要求支持查看」)。竞态守卫两条件缺一不可:
 * 仍在本页这一提供方 ∧ 用户还没动手改过 —— 与 `ProviderEditPage`、
 * `MailSendersCard` 同形,不是本地习惯而是本仓已确立的唯一范式。
 */
async function reveal(): Promise<void> {
  try {
    const { client_secret } = await oauthAdminApi.reveal(provider)
    if (detail.value?.provider === provider && !clientSecret.value) clientSecret.value = client_secret
  }
  catch (e) {
    // 未配置/无密文 = 404,主密钥缺失或解密失败 = 503;两种都不该打断其余字段编辑
    notifyWarn('oauth.secretRevealFail', { provider: detail.value?.display_name ?? provider })
  }
}

onMounted(load)

async function toggleEnabled(next: boolean): Promise<void> {
  if (!detail.value) return
  try {
    const updated = await oauthAdminApi.update(provider, { is_enabled: next })
    detail.value = updated
    displayName.value = updated.display_name
    notifySuccess(next ? 'oauth.admin.enabled' : 'oauth.admin.disabled')
  }
  catch (e) {
    notifyError(e)
  }
}

/**
 * 组装 `config`:文本/URL 空值不下发(整列替换语义下,留空即清除该项 = 服务端回落缺省)。
 * number/switch 轨(RHODIUM D11 按平台门槛)按 kind 归回 JSON 原生形态。
 *
 * ⚠ 数字档**永不走「留空即省略」路径**:留空写显式 `0`(= 不限)。config 是整列
 * 替换语义,省略键与写 0 虽同义,但「省略」会让脏输入(`type=number` 被浏览器
 * 净化成空串)静默变成「清除门槛」= fail-open;显式 0 让意图必须经过一次判定。
 * 非整数脏值一律拦下保存(`NaN` 序列化成 `null` 同样会被读成不限)。
 * 合法域(0..=36500)由服务端 `parse_gate_config` 单源判定,前端不复述数字。
 */
function buildConfig(): Record<string, unknown> | null | undefined {
  const p = detail.value
  if (!p || p.config_fields.length === 0) return undefined
  const out: Record<string, unknown> = {}
  for (const f of p.config_fields) {
    // String() 归一:`type=number` 的输入件可能吐 number(AURORA D5 同源病灶),
    // 直接 .trim() 会在保存时抛未捕获异常。
    const v = String(configValues.value[f.key] ?? '').trim()
    if (f.kind === 'switch') {
      out[f.key] = v === 'true'
      continue
    }
    if (f.kind === 'number') {
      if (!v) {
        out[f.key] = 0
        continue
      }
      if (!/^\d+$/.test(v)) {
        invalidNumberField.value = fieldLabel(f)
        return null
      }
      out[f.key] = Number(v)
      continue
    }
    if (!v) continue
    out[f.key] = v
  }
  return out
}

async function save(): Promise<void> {
  if (!detail.value || saving.value) return
  const cfg = buildConfig()
  if (cfg === null) {
    notifyErrorText(t('oauth.numberInvalid', { field: invalidNumberField.value }))
    return
  }
  saving.value = true
  try {
    const payload: Parameters<typeof oauthAdminApi.update>[1] = {
      display_name: displayName.value.trim() || undefined,
    }
    // 仅自建平台可配图标 URL(内置 = 代码声明图标);空串 = 显式清除。
    if (detail.value.kind === 'custom') payload.icon_url = iconUrl.value.trim()
    const cid = clientId.value.trim()
    if (cid) payload.client_id = cid
    if (clientSecret.value) payload.client_secret = clientSecret.value
    if (cfg) payload.config = cfg
    const updated = await oauthAdminApi.update(provider, payload)
    detail.value = updated
    seed(updated)
    notifySuccess('oauth.admin.saved')
    // CREST D4(与创建态对称):主表单保存成功后返回列表,不停留在编辑态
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
      :title="t('oauth.admin.editTitle', { name: detail?.display_name || provider })"
      :loading="loading"
      :back-to="LIST_PATH"
      :back-label="t('oauth.admin.backToList')"
    >
      <!-- UNPENTENNIUM D1(业主令①):平台「创建 OAuth 应用」官方页直达
           (后端 setup_url 声明面;自建/未声明平台不渲染) -->
      <template
        v-if="detail?.setup_url"
        #actions
      >
        <Button
          as-child
          variant="outline"
          data-testid="oauth-setup-link"
        >
          <a
            :href="detail.setup_url"
            target="_blank"
            rel="noopener noreferrer"
          >
            <MorphIcon :icon="ExternalLink" reducedMotion="user" data-icon="inline-start" />
            {{ t('oauth.setupApp') }}
          </a>
        </Button>
      </template>
    </PageHeader>
    <Skeleton
      v-if="loading"
      class="h-64"
    />
    <Card v-else-if="detail">
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          <OAuthProviderIcon
            :icon-key="detail.icon_key"
            :icon-url="detail.icon_url"
            :provider="detail.provider"
            :label="detail.display_name"
            size="size-5"
          />
          {{ detail.display_name }}
        </CardTitle>
        <CardDescription>        </CardDescription>
      </CardHeader>
      <CardContent>
        <form
          class="grid gap-4"
          novalidate
          @submit.prevent="save"
        >
          <Field>
            <FieldLabel for="oauth-display-name">{{ t('oauth.admin.displayName') }}</FieldLabel>
            <Input
              id="oauth-display-name"
              v-model="displayName"
              autocomplete="off"
            />
          </Field>

          <!-- BERKELIUM_V1 D4(令③):图标 URL 仅自建平台可见(内置走代码声明图标);
               空串 = 显式清除,加载失败由图标件回落本地资产 -->
          <Field v-if="detail.kind === 'custom'">
            <FieldLabel for="oauth-icon-url">{{ t('oauth.admin.iconUrl') }}</FieldLabel>
            <Input
              id="oauth-icon-url"
              v-model="iconUrl"
              class="font-mono"
              type="url"
              autocomplete="off"
              placeholder="https://example.com/logo.svg"
            />
          </Field>

          <Field>
            <FieldLabel for="oauth-client-id">{{ t('oauth.admin.clientId') }}</FieldLabel>
            <Input
              id="oauth-client-id"
              v-model="clientId"
              class="font-mono"
              autocomplete="off"
            />
          </Field>

          <Field>
            <FieldLabel for="oauth-client-secret">{{ t('oauth.admin.clientSecret') }}</FieldLabel>
            <!-- 要求⑤「密钥支持查看」:默认明文可编辑;回看在打开本页时一次完成 -->
            <PasswordInput
              id="oauth-client-secret"
              v-model="clientSecret"
              autocomplete="new-password"
            />
          </Field>

          <!-- 驱动声明字段(泛化渲染;内置 = 覆盖位,自建 = generic 全量;
               RHODIUM D11:门槛三字段随声明面自动出现在**每个**平台,零平台具名) -->
          <template v-if="detail.config_fields.length">
            <template
              v-for="f in detail.config_fields"
              :key="f.key"
            >
              <Field
                v-if="f.kind === 'switch'"
                orientation="horizontal"
              >
                <Switch
                  :id="`oauth-field-${f.key}`"
                  :model-value="configValues[f.key] === 'true'"
                  :disabled="saving"
                  @update:model-value="(v: boolean) => (configValues[f.key] = v ? 'true' : 'false')"
                />
                <div class="flex min-w-0 flex-1 flex-col gap-1">
                  <FieldLabel :for="`oauth-field-${f.key}`">{{ fieldLabel(f) }}</FieldLabel>
                </div>
              </Field>
              <Field v-else>
                <FieldLabel :for="`oauth-field-${f.key}`">{{ fieldLabel(f) }}</FieldLabel>
                <Input
                  :id="`oauth-field-${f.key}`"
                  v-model="configValues[f.key]"
                  :class="f.kind === 'number' ? 'max-w-40' : 'font-mono'"
                  :type="f.kind === 'url' ? 'url' : f.kind === 'number' ? 'number' : 'text'"
                  :min="f.kind === 'number' ? 0 : undefined"
                  :step="f.kind === 'number' ? 1 : undefined"
                  inputmode="numeric"
                  autocomplete="off"
                />
              </Field>
            </template>
          </template>

          <Field orientation="horizontal">
            <Switch
              id="oauth-enabled"
              :model-value="detail.is_enabled"
              :disabled="saving"
              :aria-label="t('oauth.admin.toggleAria', { name: detail.display_name })"
              @update:model-value="(v: boolean) => toggleEnabled(v)"
            />
            <div class="flex min-w-0 flex-1 flex-col gap-1">
              <FieldLabel for="oauth-enabled">{{ t('oauth.admin.enabledLabel') }}</FieldLabel>            </div>
          </Field>

          <div class="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              @click="router.push(LIST_PATH)"
            >
              {{ t('common.cancel') }}
            </Button>
            <Button
              type="submit"
              :disabled="saving"
            >
              {{ t('common.save') }}
            </Button>
          </div>
        </form>
      </CardContent>
    </Card>
  </div>
</template>
