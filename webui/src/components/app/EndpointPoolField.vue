<script setup lang="ts">
/**
 * ACTINIUM_V1 D6:提供商**接入点池**编辑器(第八十八次业主令⑤)。
 *
 * 呈现 = 一份「多 BaseURL + 内置标记 + 排序 + 启停」的行表;语义全部由
 * `lib/endpointDraft.ts` 承担(校验/移动/转换),本件只做渲染与事件。
 *
 * 纪律:
 *  * 排序真源 = 数组序(上/下移即整表重排,提交走整表替换);
 *  * 内置行(`built_in`)+ 锁定驱动(`locked`)= 地址禁改、行禁删(服务端 409 兜底);
 *  * 零原生控件:输入走 `ui/input`,开关走 `ui/switch`,动作走 `ui/button` + `RowActions`;
 *  * 零厂商名分支:协议徽标来自行声明,不按驱动名特判。
 */
import { ArrowDown, ArrowUp, Plus, Signal, Trash2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed } from 'vue'
import type { EndpointDraft } from '@/lib/domain/endpointDraft'
import { draftErrors, draftFormError, emptyDraft, moveDraft } from '@/lib/domain/endpointDraft'
import { t } from '@/locales'
import { protocolLabel } from '@/lib/domain/protocolLabels'
import { RowActions } from '@/lib/components'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Switch } from '@/components/ui/switch'

const props = withDefaults(defineProps<{
  modelValue: EndpointDraft[]
  disabled?: boolean
}>(), {
  disabled: false,
})

const emit = defineEmits<{
  'update:modelValue': [value: EndpointDraft[]]
  /** PROTACTINIUM D4(令⑤):行内连通测试(已保存行;宿主页承接 API 调用) */
  probe: [row: EndpointDraft]
}>()

const errors = computed(() => draftErrors(props.modelValue))
const formError = computed(() => draftFormError(props.modelValue))

function patch(index: number, next: Partial<EndpointDraft>) {
  emit('update:modelValue', props.modelValue.map((row, i) => (i === index ? { ...row, ...next } : row)))
}

function add() {
  emit('update:modelValue', [...props.modelValue, emptyDraft()])
}

function remove(index: number) {
  emit('update:modelValue', props.modelValue.filter((_, i) => i !== index))
}

function move(index: number, delta: number) {
  emit('update:modelValue', moveDraft(props.modelValue, index, index + delta))
}

function rowError(index: number): string | null {
  const err = errors.value[index]
  if (err === 'dup') return t('provider.endpointDuplicate')
  if (err === 'url') return t('provider.endpointInvalid')
  return null
}
</script>

<template>
  <section class="flex flex-col gap-3" data-testid="endpoint-pool">
    <header class="flex flex-wrap items-baseline justify-between gap-2">
      <div class="flex flex-col gap-0.5">
        <h3 class="text-sm font-medium">{{ t('provider.endpointsTitle') }}</h3>
      </div>
      <Button variant="outline" size="sm" :disabled="disabled" data-testid="endpoint-add" @click="add">
        <MorphIcon :icon="Plus" reducedMotion="user" data-icon="inline-start" />
        {{ t('provider.endpointsAdd') }}
      </Button>
    </header>

    <!-- URANIUM D10(令⑪):空态归官方 Empty 习语(旧自制虚线盒退役) -->
    <Empty
      v-if="modelValue.length === 0"
      class="rounded-md border border-dashed py-6"
    >
      <EmptyHeader>
        <EmptyTitle class="text-xs">{{ t('provider.endpointsEmpty') }}</EmptyTitle>
      </EmptyHeader>
    </Empty>

    <ul v-else class="flex flex-col gap-2">
      <li
        v-for="(row, index) in modelValue"
        :key="row.key"
        class="flex flex-col gap-2 rounded-md border p-3"
        :data-testid="`endpoint-row-${index}`"
        :data-builtin="row.built_in || undefined"
      >
        <div class="flex items-center gap-2">
          <span class="w-8 shrink-0 text-xs tabular-nums text-muted-foreground">{{ index + 1 }}</span>
          <Input
            :id="`endpoint-url-${index}`"
            :model-value="row.base_url"
            :disabled="disabled"
            :aria-invalid="Boolean(rowError(index)) || undefined"
            :placeholder="'https://api.example.com/v1'"
            :aria-label="t('provider.baseUrl')"
            class="font-mono text-xs"
            @update:model-value="(v: string | number) => patch(index, { base_url: String(v) })"
          />
          <Switch
            :model-value="row.is_active"
            :disabled="disabled"
            :aria-label="`${t('provider.active')} ${index + 1}`"
            @update:model-value="(v: boolean) => patch(index, { is_active: v })"
          />
          <RowActions
            :items="[
              {
                key: 'probe',
                label: t('provider.probe'),
                icon: Signal,
                disabled: disabled || !row.id,
                onSelect: () => emit('probe', row),
              },
              { key: 'up', label: t('provider.endpointMoveUp'), icon: ArrowUp, disabled: disabled || index === 0, onSelect: () => move(index, -1) },
              { key: 'down', label: t('provider.endpointMoveDown'), icon: ArrowDown, disabled: disabled || index === modelValue.length - 1, onSelect: () => move(index, 1) },
              { key: 'remove', label: t('common.delete'), icon: Trash2, destructive: true, disabled: disabled, onSelect: () => remove(index) },
            ]"
          />
        </div>
        <div class="flex flex-wrap items-center gap-1 ps-10">
          <!-- PROTACTINIUM D2(令②):「内置」徽章 = 非阻断溯源标注(无禁用态/无锁定说明) -->
          <Badge v-if="row.built_in" variant="secondary">{{ t('provider.endpointBuiltin') }}</Badge>
          <Badge v-if="row.preferred" variant="outline">{{ t('provider.endpointDefault') }}</Badge>
          <Badge v-for="p in row.protocols" :key="p" variant="outline">{{ protocolLabel(p) }}</Badge>
        </div>
        <p v-if="rowError(index)" class="ps-10 text-xs text-destructive">{{ rowError(index) }}</p>
      </li>
    </ul>

    <p v-if="formError === 'noActive'" class="text-xs text-destructive">{{ t('provider.endpointLastActive') }}</p>
  </section>
</template>
