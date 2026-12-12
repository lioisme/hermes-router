<script setup lang="ts">
/**
 * 社群群组设置卡（业主 2026-12-12）。
 *
 * 旧形态寄生在「品牌与站点」卡内：每行 `Select + 名称 + URL + 三个文字按钮`
 * 最小约 696px，而卡宽仅 672px，必然换行；无字段标签、无空态、删除无确认。
 * 现独立成卡并按设置页表单规范重排：响应式网格、Field 标签、图标动作、
 * 空态、上限计数、逐行校验与删除确认。
 */
import { computed, onMounted, ref } from 'vue'
import { ChevronDown, ChevronUp, Plus, Trash2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { settingsApi, type CommunityGroupDto } from '@/api'
import { useConfirm } from '@/composables/useConfirm'
import { notifyError, notifySuccess } from '@/lib/notify'
import { CARD_W } from '@/lib/cards'
import { t } from '@/locales'
import { TooltipIconButton } from '@/lib/components'
import { usePublicConfigStore } from '@/stores/public-config'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Field, FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'

const MAX_GROUPS = 20
const { ask } = useConfirm()
const publicConfig = usePublicConfigStore()

const loading = ref(true)
const saving = ref(false)
const rows = ref<CommunityGroupDto[]>([])
const saved = ref('[]')

function clean(g: CommunityGroupDto): CommunityGroupDto {
  return { kind: g.kind, name: g.name.trim(), url: g.url.trim() }
}

function isHttp(url: string): boolean {
  const v = url.trim()
  return v.startsWith('https://') || (v.startsWith('http://') && v.length > 7)
}

function rowInvalid(g: CommunityGroupDto): boolean {
  const name = g.name.trim()
  return name === '' || name.length > 64 || !isHttp(g.url)
}

const invalid = computed(() => rows.value.some(rowInvalid))
const dirty = computed(() => JSON.stringify(rows.value.map(clean)) !== saved.value)

async function load() {
  loading.value = true
  try {
    const s = await settingsApi.settings()
    const list = Array.isArray(s.community_groups) ? s.community_groups : []
    rows.value = list.map(g => ({ ...g }))
    saved.value = JSON.stringify(list.map(clean))
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    loading.value = false
  }
}

onMounted(load)

function add() {
  if (rows.value.length >= MAX_GROUPS) return
  rows.value = [...rows.value, { kind: 'qq', name: '', url: '' }]
}

function remove(i: number) {
  rows.value = rows.value.filter((_, idx) => idx !== i)
}

async function removeWithConfirm(i: number) {
  const g = rows.value[i]
  if (!g) return
  const ok = await ask({
    title: t('consoleSettings.communityGroupDeleteTitle'),
    body: t('consoleSettings.communityGroupDeleteBody', { name: g.name || t('consoleSettings.communityGroupKindOther') }),
    confirmText: t('common.delete'),
    destructive: true,
  })
  if (ok) remove(i)
}

function move(i: number, delta: number) {
  const j = i + delta
  if (j < 0 || j >= rows.value.length) return
  const next = [...rows.value]
  const [row] = next.splice(i, 1)
  next.splice(j, 0, row!)
  rows.value = next
}

async function save() {
  if (saving.value || invalid.value) return
  saving.value = true
  try {
    const body = rows.value.map(clean)
    const s = await settingsApi.updateSettings({ community_groups: body })
    const list = Array.isArray(s.community_groups) ? s.community_groups : body
    rows.value = list.map(g => ({ ...g }))
    saved.value = JSON.stringify(list.map(clean))
    notifySuccess('consoleSettings.communityGroupsSaved')
    void publicConfig.fetchPublicConfig()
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
  <Card :class="CARD_W.settings" data-testid="settings-community-groups-card">
    <CardHeader>
      <CardTitle>{{ t('consoleSettings.communityGroupsLabel') }}</CardTitle>
    </CardHeader>
    <CardContent>
      <Skeleton v-if="loading" class="h-24" />
      <form v-else novalidate data-testid="settings-community-groups-form" @submit.prevent="save">
        <div class="flex flex-col gap-3">
          <Empty v-if="rows.length === 0" class="py-3">
            <EmptyHeader>
              <EmptyTitle class="text-sm">{{ t('consoleSettings.communityGroupEmpty') }}</EmptyTitle>
            </EmptyHeader>
          </Empty>

          <div
            v-for="(g, i) in rows"
            :key="i"
            class="grid gap-3 border-b pb-3 last:border-b-0 sm:grid-cols-[8rem_minmax(0,1fr)_minmax(0,2fr)_auto] sm:items-end"
            data-testid="settings-community-group-row"
          >
            <Field>
              <FieldLabel :for="`community-group-kind-${i}`">{{ t('consoleSettings.communityGroupKindLabel') }}</FieldLabel>
              <Select
                :model-value="g.kind"
                @update:model-value="(v) => (g.kind = String(v) as CommunityGroupDto['kind'])"
              >
                <SelectTrigger :id="`community-group-kind-${i}`" class="w-full" data-testid="settings-community-group-kind">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="qq">QQ</SelectItem>
                  <SelectItem value="telegram">Telegram</SelectItem>
                  <SelectItem value="other">{{ t('consoleSettings.communityGroupKindOther') }}</SelectItem>
                </SelectContent>
              </Select>
            </Field>

            <Field>
              <FieldLabel :for="`community-group-name-${i}`">{{ t('consoleSettings.communityGroupNameLabel') }}</FieldLabel>
              <Input
                :id="`community-group-name-${i}`"
                v-model="g.name"
                maxlength="64"
                :aria-invalid="rowInvalid(g)"
                :placeholder="t('consoleSettings.communityGroupNamePlaceholder')"
                data-testid="settings-community-group-name"
              />
            </Field>

            <Field>
              <FieldLabel :for="`community-group-url-${i}`">{{ t('consoleSettings.communityGroupUrlLabel') }}</FieldLabel>
              <Input
                :id="`community-group-url-${i}`"
                v-model="g.url"
                :aria-invalid="rowInvalid(g)"
                placeholder="https://t.me/example"
                data-testid="settings-community-group-url"
              />
            </Field>

            <div class="flex items-center gap-1 sm:pb-0.5">
              <TooltipIconButton
                :label="t('common.up')"
                :icon="ChevronUp"
                :disabled="i === 0"
                test-id="settings-community-group-up"
                @click="move(i, -1)"
              />
              <TooltipIconButton
                :label="t('common.down')"
                :icon="ChevronDown"
                :disabled="i === rows.length - 1"
                test-id="settings-community-group-down"
                @click="move(i, 1)"
              />
              <TooltipIconButton
                :label="t('common.delete')"
                :icon="Trash2"
                variant="ghost"
                class="text-muted-foreground hover:text-destructive"
                test-id="settings-community-group-remove"
                @click="removeWithConfirm(i)"
              />
            </div>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2">
            <Button
              variant="outline"
              size="sm"
              type="button"
              data-testid="settings-community-group-add"
              :disabled="rows.length >= MAX_GROUPS"
              @click="add"
            >
              <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
              {{ t('consoleSettings.communityGroupAdd') }}
            </Button>
            <span class="text-xs text-muted-foreground tabular-nums">
              {{ t('consoleSettings.communityGroupLimit', { n: rows.length, max: MAX_GROUPS }) }}
            </span>
          </div>

          <FieldError v-if="invalid" :errors="[t('errCodes.invalid_community_groups')]" />

          <div>
            <Button type="submit" :disabled="saving || invalid || !dirty" data-testid="settings-community-group-save">
              {{ t('consoleSettings.save') }}
            </Button>
          </div>
        </div>
      </form>
    </CardContent>
  </Card>
</template>
