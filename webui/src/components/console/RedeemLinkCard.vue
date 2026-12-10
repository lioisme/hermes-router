<script setup lang="ts">
/**
 * UNBIHEXIUM_V1 D3(业主令③「分类、整理和归纳系统设置」):兑换码获取地址/说明 ——
 * 自系统设置 branding 分区迁入**商业治理页**(与兑换码台账同域;MOSCOVIUM_V1 D7
 * 令⑦ 的钱包兑换码板块入口配置)。
 *
 * 自装载自保存(GET `/api/v1/admin/settings` 快照回填 + 表单 PUT;校验单源 = 服务端
 * 400 `invalid_redeem_code_url`/`invalid_redeem_code_note`,前端只做脏比较);
 * 保存后公共配置即时联动(钱包板块消费面单源 = public-config)。
 * KV 键与 `settingsApi` 零改动,零迁移。消费面 = `RedeemCodesAdminPage`(获取入口分区)。
 */
import { onMounted, ref } from 'vue'
import { settingsApi } from '@/api'
import { notifyError, notifySuccess } from '@/lib/notify'
import { t } from '@/locales'
import { usePublicConfigStore } from '@/stores/public-config'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Field, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field'

const loading = ref(true)
const saving = ref(false)
const redeemCodeUrl = ref('')
const redeemCodeUrlSaved = ref('')
const redeemCodeNote = ref('')
const redeemCodeNoteSaved = ref('')

function apply(s: Awaited<ReturnType<typeof settingsApi.updateSettings>>): void {
  redeemCodeUrl.value = s.redeem_code_url ?? ''
  redeemCodeUrlSaved.value = s.redeem_code_url ?? ''
  redeemCodeNote.value = s.redeem_code_note ?? ''
  redeemCodeNoteSaved.value = s.redeem_code_note ?? ''
}

onMounted(async () => {
  try {
    apply(await settingsApi.settings())
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
})

/** 校验单源 = 服务端 400;前端只拦明显坏形(非空须 http(s) 绝对前缀,≤2048) */
function redeemCodeInvalid(): boolean {
  const v = redeemCodeUrl.value.trim()
  if (v === '') return false
  if (v.length > 2048) return true
  return !(v.startsWith('https://') || (v.startsWith('http://') && v.length > 7))
}

async function saveRedeemCode(): Promise<void> {
  if (saving.value || redeemCodeInvalid()) return
  saving.value = true
  try {
    apply(await settingsApi.updateSettings({
      redeem_code_url: redeemCodeUrl.value.trim(),
      redeem_code_note: redeemCodeNote.value,
    }))
    // 钱包板块即时联动(公共配置消费面单源 = public-config)
    void usePublicConfigStore().fetchPublicConfig()
    notifySuccess('consoleSettings.redeemCodeSaved')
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
  <Card>
    <CardHeader>
      <CardTitle>{{ t('consoleSettings.redeemCodeTitle') }}</CardTitle>
    </CardHeader>
    <CardContent>
      <Skeleton
        v-if="loading"
        class="h-10"
      />
      <form
        v-else
        novalidate
        data-testid="settings-redeem-code-form"
        @submit.prevent="saveRedeemCode"
      >
        <FieldGroup>
          <Field>
            <FieldLabel for="redeem-code-url">{{ t('consoleSettings.redeemCodeUrlLabel') }}</FieldLabel>
            <Input
              id="redeem-code-url"
              v-model="redeemCodeUrl"
              class="max-w-md"
              placeholder="https://shop.example.com/redeem"
              data-testid="settings-redeem-code-url"
            />
            <FieldError v-if="redeemCodeInvalid()" :errors="[t('errCodes.invalid_redeem_code_url')]" />
          </Field>
          <Field>
            <FieldLabel for="redeem-code-note">{{ t('consoleSettings.redeemCodeNoteLabel') }}</FieldLabel>
            <Input
              id="redeem-code-note"
              v-model="redeemCodeNote"
              class="max-w-md"
              data-testid="settings-redeem-code-note"
            />
          </Field>
          <div class="flex flex-wrap gap-2">
            <Button
              type="submit"
              :disabled="saving || redeemCodeInvalid() || (redeemCodeUrl.trim() === redeemCodeUrlSaved && redeemCodeNote === redeemCodeNoteSaved)"
            >
              {{ t('consoleSettings.save') }}
            </Button>
            <Button
              variant="outline"
              type="button"
              data-testid="settings-redeem-code-reset"
              :disabled="saving || redeemCodeUrlSaved === ''"
              @click="redeemCodeUrl = ''; saveRedeemCode()"
            >
              {{ t('consoleSettings.redeemCodeReset') }}
            </Button>
          </div>
        </FieldGroup>
      </form>
    </CardContent>
  </Card>
</template>
