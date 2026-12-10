<script setup lang="ts">
/**
 * WO-162 令⑤:公共页脚配置(系统设置「品牌」分区)。
 *
 * 自装载自保存(GET /admin/settings 快照回填;PATCH 四键);校验单源 = 服务端
 * (400 `invalid_footer_*`),前端只做明显坏形提示与空行折叠。保存后
 * 公共配置即时重取(匿名页脚唯一消费面 = public-config)。
 */
import { onMounted, ref } from 'vue'
import { Plus, X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { settingsApi, type FooterLinkGroupDto } from '@/api'
import { notifyError, notifySuccess } from '@/lib/notify'
import { t } from '@/locales'
import { CARD_W } from '@/lib/cards'
import { usePublicConfigStore } from '@/stores/public-config'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'

const loading = ref(true)
const saving = ref(false)
const enabled = ref(true)
const tagline = ref('')
const legal = ref('')
const groups = ref<FooterLinkGroupDto[]>([])

function apply(s: Awaited<ReturnType<typeof settingsApi.updateSettings>>): void {
  enabled.value = s.footer_enabled ?? true
  tagline.value = s.footer_tagline ?? ''
  legal.value = s.footer_legal ?? ''
  groups.value = Array.isArray(s.footer_links)
    ? s.footer_links.map(g => ({ title: g.title, links: g.links.map(l => ({ ...l })) }))
    : []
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

function addGroup(): void {
  if (groups.value.length >= 6) return
  groups.value = [...groups.value, { title: '', links: [] }]
}

function addLink(group: FooterLinkGroupDto): void {
  if (group.links.length >= 8) return
  group.links = [...group.links, { label: '', url: '' }]
}

function normalized(): FooterLinkGroupDto[] {
  return groups.value
    .map(g => ({
      title: g.title.trim(),
      links: g.links
        .map(l => ({ label: l.label.trim(), url: l.url.trim() }))
        .filter(l => l.label !== '' || l.url !== ''),
    }))
    .filter(g => g.title !== '' || g.links.length > 0)
}

async function save(): Promise<void> {
  if (saving.value) return
  saving.value = true
  try {
    apply(await settingsApi.updateSettings({
      footer_enabled: enabled.value,
      footer_tagline: tagline.value.trim(),
      footer_legal: legal.value.trim(),
      footer_links: normalized(),
    }))
    void usePublicConfigStore().fetchPublicConfig()
    notifySuccess('footerSettings.saved')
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
  <Card :class="CARD_W.settings">
    <CardHeader>
      <CardTitle>
        {{ t('footerSettings.title') }}
      </CardTitle>
    </CardHeader>
    <CardContent>
      <div
        v-if="loading"
        class="flex flex-col gap-2"
      >
        <Skeleton
          v-for="i in 4"
          :key="i"
          class="h-9"
        />
      </div>
      <form
        v-else
        class="flex flex-col gap-6"
        @submit.prevent="save"
      >
        <FieldGroup>
          <Field orientation="horizontal">
            <div class="flex flex-col gap-1">
              <FieldLabel for="footer-enabled">{{ t('footerSettings.enabled') }}</FieldLabel>
            </div>
            <Switch
              id="footer-enabled"
              v-model="enabled"
            />
          </Field>
          <Field>
            <FieldLabel for="footer-tagline">{{ t('footerSettings.tagline') }}</FieldLabel>
            <Input
              id="footer-tagline"
              v-model="tagline"
              maxlength="500"
              :placeholder="t('footerSettings.taglinePlaceholder')"
            />
          </Field>
          <Field>
            <FieldLabel for="footer-legal">{{ t('footerSettings.legal') }}</FieldLabel>
            <Input
              id="footer-legal"
              v-model="legal"
              maxlength="500"
              :placeholder="t('footerSettings.legalPlaceholder')"
            />
          </Field>
        </FieldGroup>

        <div class="flex flex-col gap-3">
          <div class="flex items-center justify-between gap-2">
            <div class="flex flex-col gap-1">
              <span class="text-sm font-medium">{{ t('footerSettings.links') }}</span>
            </div>
            <Button
              type="button"
              variant="outline"
              size="sm"
              :disabled="groups.length >= 6"
              @click="addGroup"
            >
              <MorphIcon
                :icon="Plus"
                reducedMotion="user"
                data-icon="inline-start"
              />
              {{ t('footerSettings.addGroup') }}
            </Button>
          </div>
          <div
            v-for="(group, gi) in groups"
            :key="gi"
            class="flex flex-col gap-3 rounded-md border p-3"
          >
            <div class="flex items-center gap-2">
              <Input
                v-model="group.title"
                maxlength="40"
                :placeholder="t('footerSettings.groupTitle')"
                :aria-label="t('footerSettings.groupTitle')"
              />
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                :aria-label="t('footerSettings.removeGroup')"
                @click="groups.splice(gi, 1)"
              >
                <MorphIcon
                  :icon="X"
                  reducedMotion="user"
                />
              </Button>
            </div>
            <div
              v-for="(link, li) in group.links"
              :key="li"
              class="flex flex-col gap-2 @min-stack:flex-row"
            >
              <Input
                v-model="link.label"
                maxlength="40"
                :placeholder="t('footerSettings.linkLabel')"
                :aria-label="t('footerSettings.linkLabel')"
              />
              <Input
                v-model="link.url"
                maxlength="2048"
                :placeholder="t('footerSettings.linkUrl')"
                :aria-label="t('footerSettings.linkUrl')"
              />
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                :aria-label="t('footerSettings.removeLink')"
                @click="group.links.splice(li, 1)"
              >
                <MorphIcon
                  :icon="X"
                  reducedMotion="user"
                />
              </Button>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              class="self-start"
              :disabled="group.links.length >= 8"
              @click="addLink(group)"
            >
              <MorphIcon
                :icon="Plus"
                reducedMotion="user"
                data-icon="inline-start"
              />
              {{ t('footerSettings.addLink') }}
            </Button>
          </div>
        </div>

        <div class="flex items-center justify-end">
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
</template>
