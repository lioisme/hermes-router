<script setup lang="ts">
/**
 * FilterSelect — the single-select used by every data filter.
 *
 * T1(2026-12-14 令①改判):搜索是**白名单语义**,非缺省行为——只有
 * 提供商驱动/提供商实例/模型厂商/模型四类传 `searchable`;固定闭集
 * (时间窗/类型/模态/方向/档位/状态等)一律普通下拉无搜索框;时间口径与
 * 类型口径走 ToggleGroup/RangeToggle(见 T2),本件不再收编。
 * 宽度经 `width` 档位 prop(短 `sm:w-40` / 中 `sm:w-48` / 长缺省 `sm:w-56`)。
 */
import { Check, ChevronsUpDown } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed } from 'vue'
import { Button } from '@/components/ui/button'
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from '@/components/ui/command'
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover'

export interface FilterOption {
  value: string
  label: string
}

const props = withDefaults(defineProps<{
  modelValue: string
  options: FilterOption[]
  /** Accessible name of the control. */
  label: string
  placeholder?: string
  searchPlaceholder?: string
  emptyText?: string
  disabled?: boolean
  /** Stable test id; derived ids use `-search`, `-option-<value>`. */
  testid?: string
  class?: string
  /** T1 白名单:仅四类传 true(展开带搜索框);缺省 false = 普通下拉。 */
  searchable?: boolean
  /** T2 宽度档:短文案 `sm:w-40`、中文案 `sm:w-48`、缺省 `sm:w-56`。 */
  width?: string
}>(), {
  placeholder: '',
  searchPlaceholder: '',
  emptyText: '',
  disabled: false,
  testid: undefined,
  class: '',
  searchable: false,
  width: 'w-full justify-between font-normal sm:w-56',
})

const emit = defineEmits<{ 'update:modelValue': [value: string] }>()

const selected = computed(() =>
  props.options.find(option => option.value === props.modelValue) ?? null)

function pick(value: string): void {
  emit('update:modelValue', value)
}
</script>

<template>
  <Popover>
    <PopoverTrigger as-child>
      <!-- eslint-disable-next-line vuejs-accessibility/role-has-required-aria-props -- aria-controls/expanded 由 reka Popover 在运行期接线 -->
      <Button
        variant="outline"
        role="combobox"
        :aria-label="label"
        :title="selected?.label ?? placeholder"
        :disabled="disabled"
        :class="[props.width, 'font-normal', props.class]"
        :data-testid="testid"
      >
        <span class="flex min-w-0 items-center gap-2">
          <slot name="icon" :option="selected" />
          <span class="truncate">{{ selected?.label ?? placeholder }}</span>
        </span>
        <MorphIcon :icon="ChevronsUpDown" reducedMotion="user" class="size-4 shrink-0 opacity-50" />
      </Button>
    </PopoverTrigger>
    <PopoverContent class="w-auto min-w-(--reka-popover-trigger-width) max-w-96 p-0" align="start">
      <Command>
        <CommandInput
          v-if="searchable"
          :placeholder="searchPlaceholder || placeholder"
          :aria-label="label"
          :data-testid="testid ? `${testid}-search` : undefined"
        />
        <CommandList>
          <CommandEmpty>{{ emptyText }}</CommandEmpty>
          <CommandGroup>
            <CommandItem
              v-for="option in options"
              :key="option.value"
              :value="`${option.value} ${option.label}`"
              class="items-start gap-2"
              :data-testid="testid ? `${testid}-option-${option.value}` : undefined"
              @select="() => pick(option.value)"
            >
              <MorphIcon
                :icon="Check"
                reducedMotion="user"
                class="mt-0.5 size-4 shrink-0"
                :class="option.value === modelValue ? 'opacity-100' : 'opacity-0'"
              />
              <slot name="icon" :option="option" />
              <span class="min-w-0 whitespace-normal break-words">{{ option.label }}</span>
            </CommandItem>
          </CommandGroup>
        </CommandList>
      </Command>
    </PopoverContent>
  </Popover>
</template>
