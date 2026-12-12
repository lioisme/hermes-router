<script setup lang="ts">
import type { AcceptableValue } from '@/components/ui/select'
import { computed } from 'vue'
import { ALL_LANGS, setLang, t, lang, type Lang, type MessageKey } from '@/locales'
import { useUiStore, type ThemeMode } from '@/stores/ui'
import { PageHeader } from '@/lib/components'
import { CARD_W } from '@/lib/cards'
import { MAX_PAGE_SIZE, PAGE_SIZE_OPTIONS, normalizePageSize } from '@/lib/list'
import { setTokenUnitMode, tokenUnitMode, type TokenUnitMode } from '@/lib/tokenUnits'
import { Card, CardContent } from '@/components/ui/card'
import { Switch } from '@/components/ui/switch'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Field, FieldLabel } from '@/components/ui/field'

/**
 * 终端偏好唯一面 = 外观(主题 + 语言 + 侧栏折叠形态)。
 *
 * 两次后令把本页削到这一块:
 * · CLARITY_V1 D6(要求⑤):「账户」「安全」整迁个人资料页 `/user/:id`;
 * · IRIDIUM_V1 D3(要求③):「接入信息」整迁 API 密钥页(接入面唯一宿主 = `/keys`,
 *   V15 范式;RUTHENIUM D2 后线路集 = 管理员单源 `gatewayBaseUrls`,
 *   旧的单值 `gatewayBaseUrl` 死导出已物理删除)。
 *
 * CAESIUM_V1 D14(业主要求⑭;**撤销** IRIDIUM_V1 D15「零偏好、折叠形态唯一 = 图标栏」):
 * 侧栏须同时支持「完全隐藏」与「折叠时显示图标」⇒ 缺省完全折叠 + 一枚形态开关。
 * 与主题/语言同级 = 纯前端偏好(`UI 偏好键(单源见 lib/storage.ts)` 单源,零后端往返、零 cookie)。
 *
 * 剩单板块 ⇒ Tabs 壳成负资产(两枚 Tab 的 Tabs 只有一枚可选),随之退役。
 */
const ui = useUiStore()

const themeOptions = computed<Array<{ value: ThemeMode, label: string }>>(() => [
  { value: 'light', label: t('theme.light') },
  { value: 'dark', label: t('theme.dark') },
  { value: 'system', label: t('theme.system') },
])

// RHODIUM_V1 D14(业主要求⑮)/ 不变量 V63:语种清单从 `ALL_LANGS` 派生 ——
// 新增语种 = 改 `locales/index.ts` 一处;本页与测试面都不再持有语种字面量表。
const langOptions = computed(() =>
  ALL_LANGS.map(l => ({ value: l, label: t(`lang.${l}` as MessageKey) })),
)

// RHODIUM_V1 D5(业主要求⑤):每页条数与主题/语言**同级** —— 同一个 store ref、
// 同一份选项常量(`lib/list.ts`,上界与服务端 page_size_max 同值 ⇒ 不复述数字)。
// PagerBar 的就地快调保留:两处只是同一事实源的两个入口,不是两份事实源。
const pageSizeOptions = computed(() =>
  PAGE_SIZE_OPTIONS.filter(n => n <= MAX_PAGE_SIZE).map(String),
)

const tokenUnitOptions = computed<Array<{ value: TokenUnitMode, label: string }>>(() => [
  { value: 'en', label: t('settings.tokenUnitsEn') },
  { value: 'zh', label: t('settings.tokenUnitsZh') },
])
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('settings.title')" />

    <Card :class="CARD_W.settings">
      <CardContent class="flex flex-col gap-6">
        <Field>
          <FieldLabel for="settings-theme">{{ t('settings.theme') }}</FieldLabel>
          <Select
            :model-value="ui.theme"
            @update:model-value="(val: AcceptableValue) => ui.setTheme(String(val) as ThemeMode)"
          >
            <SelectTrigger id="settings-theme" class="w-full max-w-52" :aria-label="t('settings.theme')">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="opt in themeOptions"
                :key="opt.value"
                :value="opt.value"
              >
                {{ opt.label }}
              </SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <Field>
          <FieldLabel for="settings-lang">{{ t('settings.language') }}</FieldLabel>
          <Select
            :model-value="lang"
            @update:model-value="(val: AcceptableValue) => setLang(String(val) as Lang)"
          >
            <SelectTrigger id="settings-lang" class="w-full max-w-52" :aria-label="t('settings.language')">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="opt in langOptions"
                :key="opt.value"
                :value="opt.value"
              >
                {{ opt.label }}
              </SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <Field>
          <FieldLabel for="settings-token-units">{{ t('settings.tokenUnits') }}</FieldLabel>
          <Select
            :model-value="tokenUnitMode"
            @update:model-value="(val: AcceptableValue) => setTokenUnitMode(String(val) as TokenUnitMode)"
          >
            <SelectTrigger id="settings-token-units" class="w-full max-w-52" :aria-label="t('settings.tokenUnits')">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="opt in tokenUnitOptions"
                :key="opt.value"
                :value="opt.value"
              >
                {{ opt.label }}
              </SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <Field>
          <FieldLabel for="settings-page-size">{{ t('settings.pageSize') }}</FieldLabel>
          <Select
            :model-value="String(ui.listPageSize)"
            @update:model-value="(val: AcceptableValue) => (ui.listPageSize = normalizePageSize(val))"
          >
            <SelectTrigger
              id="settings-page-size"
              class="w-full max-w-52"
              data-testid="settings-page-size"
              :aria-label="t('common.rowsPerPage', { n: ui.listPageSize })"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="opt in pageSizeOptions"
                :key="opt"
                :value="opt"
              >
                {{ t('common.rowsPerPage', { n: opt }) }}
              </SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <Field orientation="horizontal">
          <Switch
            id="settings-sidebar-icons"
            :model-value="ui.sidebarIcons"
            data-testid="settings-sidebar-icons"
            @update:model-value="(v: boolean) => (ui.sidebarIcons = v)"
          />
          <div class="flex min-w-0 flex-col gap-1">
            <FieldLabel for="settings-sidebar-icons">{{ t('settings.sidebarIcons') }}</FieldLabel>
          </div>
        </Field>
      </CardContent>
    </Card>
  </div>
</template>
