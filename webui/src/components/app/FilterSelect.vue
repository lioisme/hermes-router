<script setup lang="ts">
/**
 * FilterSelect — the single searchable single-select used by every data filter.
 *
 * Owner brief §8 (2026-12-13): all filter controls use the same visual and
 * interaction as the provider filter on the provider management page. Use this
 * component instead of a bare `Select`/`ToggleGroup` for filtering lists.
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
}>(), {
  placeholder: '',
  searchPlaceholder: '',
  emptyText: '',
  disabled: false,
  testid: undefined,
  class: '',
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
        :disabled="disabled"
        class="w-full justify-between font-normal sm:w-56"
        :class="props.class"
        :data-testid="testid"
      >
        <span class="flex min-w-0 items-center gap-2">
          <slot name="icon" :option="selected" />
          <span class="truncate">{{ selected?.label ?? placeholder }}</span>
        </span>
        <MorphIcon :icon="ChevronsUpDown" reducedMotion="user" class="size-4 shrink-0 opacity-50" />
      </Button>
    </PopoverTrigger>
    <PopoverContent class="w-(--reka-popover-trigger-width) p-0" align="start">
      <Command>
        <CommandInput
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
              class="gap-2"
              :data-testid="testid ? `${testid}-option-${option.value}` : undefined"
              @select="() => pick(option.value)"
            >
              <MorphIcon
                :icon="Check"
                reducedMotion="user"
                class="size-4"
                :class="option.value === modelValue ? 'opacity-100' : 'opacity-0'"
              />
              <slot name="icon" :option="option" />
              <span class="truncate">{{ option.label }}</span>
            </CommandItem>
          </CommandGroup>
        </CommandList>
      </Command>
    </PopoverContent>
  </Popover>
</template>
