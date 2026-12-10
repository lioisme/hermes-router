<script setup lang="ts">
/**
 * 公共模型标签库管理弹层（唯一候选集；平台模型多选引用）。
 * 官方 Dialog/Input/Button/Switch 组合，零自研原语；四问见 EXCEPTIONS.md。
 */
import { ref } from 'vue'
import { modelTagsApi } from '@/api'
import type { ModelTagDto } from '@/api'
import { t } from '@/locales'
import { notifyError, notifySuccess } from '@/lib/notify'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'

const open = defineModel<boolean>('open', { default: false })
const rows = ref<ModelTagDto[]>([])
const busy = ref(false)
const newName = ref('')

async function load(): Promise<void> {
  busy.value = true
  try {
    rows.value = await modelTagsApi.list()
  }
  catch (e) {
    notifyError(e)
  }
  finally {
    busy.value = false
  }
}

function onOpenChange(value: boolean): void {
  open.value = value
  if (value) void load()
}

async function add(): Promise<void> {
  const name = newName.value.trim()
  if (!name || busy.value) return
  try {
    await modelTagsApi.create({ name })
    newName.value = ''
    await load()
    notifySuccess('common.createSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}

async function toggle(tag: ModelTagDto): Promise<void> {
  try {
    await modelTagsApi.update(tag.id, { is_active: !tag.is_active })
    await load()
  }
  catch (e) {
    notifyError(e)
  }
}

async function remove(tag: ModelTagDto): Promise<void> {
  try {
    await modelTagsApi.remove(tag.id)
    await load()
    notifySuccess('common.deleteSuccess')
  }
  catch (e) {
    notifyError(e)
  }
}
</script>

<template>
  <Dialog :open="open" @update:open="onOpenChange">
    <DialogContent>
      <DialogHeader>
        <DialogTitle>{{ t('virtualModels.manageTags') }}</DialogTitle>
      </DialogHeader>
      <div class="flex flex-col gap-2 sm:flex-row sm:items-end">
        <Input
          v-model="newName"
          :placeholder="t('virtualModels.newTagPlaceholder')"
          :aria-label="t('virtualModels.newTagPlaceholder')"
          :disabled="busy"
          @keydown.enter.prevent="add"
        />
        <Button :disabled="busy || !newName.trim()" @click="add">
          {{ t('common.create') }}
        </Button>
      </div>
      <div class="flex max-h-80 flex-col gap-1 overflow-y-auto">
        <div
          v-for="tag in rows"
          :key="tag.id"
          class="flex items-center justify-between gap-2 rounded-md border px-3 py-2"
        >
          <span class="font-mono text-sm">{{ tag.name }}</span>
          <div class="flex items-center gap-2">
            <Switch
              :model-value="tag.is_active"
              :aria-label="tag.name"
              @update:model-value="() => toggle(tag)"
            />
            <Button
              variant="ghost"
              size="sm"
              :disabled="busy"
              @click="remove(tag)"
            >
              {{ t('common.delete') }}
            </Button>
          </div>
        </div>
        <p v-if="!rows.length" class="text-muted-foreground py-4 text-center text-sm">
          {{ t('common.noResults') }}
        </p>
      </div>
    </DialogContent>
  </Dialog>
</template>
