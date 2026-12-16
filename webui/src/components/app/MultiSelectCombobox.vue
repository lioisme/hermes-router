<script setup lang="ts">
/**
 * 多选下拉(POLISH_V1 D6/R5;ORION_V1 D4 分组模式):Popover + Command 搜索
 * + Checkbox 项。
 * - 选中不关闭浮层(区别于单选 Select 的 item-aligned 语义),支持一次勾选多项;
 * - 平铺模式:options 为 `string[]`,Command 内建过滤(既有行为不变);
 * - 分组模式(ORION_V1 D4):groups 来自 `lib/catalog.ts::groupCatalogModels`,
 *   组头三态 Checkbox 整组选(仅作用于当前搜索可见项),搜索改为自管过滤
 *   (`:should-filter="false"` + CommandInput v-model),组无可见项时整组隐藏;
 * - 用于上游模型「获取列表 → 勾选 → 导入」与提供商表单模型区;
 * - 列表消失根因(item-aligned 在 Dialog 内闪退)由浮层定位规避。
 */
import { Check, ChevronsUpDown, Loader2 } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import ModelIcon from '@/components/app/ModelIcon.vue'
import { computed, ref } from 'vue'
import { t } from '@/locales'
import type { CatalogGroup } from '@/lib/domain/catalog'
import { CATALOG_OTHER_GROUP } from '@/lib/domain/catalog'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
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

const props = withDefaults(defineProps<{
  /** 平铺模式选项(与 groups 二选一;groups 优先) */
  options?: string[]
  /** 分组模式选项(ORION_V1 D4) */
  groups?: CatalogGroup[]
  placeholder?: string
  /** 控件的可访问名(A11-06):触发钮的可见文本是「已选摘要」，未选时为空 ⇒
   *  读屏只剩一个无名 combobox。名一律由调用方给(它才知道这个框在选择什么)。 */
  label?: string
  disabled?: boolean
  loading?: boolean
  id?: string
  /** TOPAZ_V1 D4:已存在项(渲染为**勾选 + 置灰**,不可反选;防重复导入)。
   *  不计入 `selected`(调用方零改),组头三态对它们按「已选」计。 */
  disabledKeys?: string[]
  /** UNHEXHEXIUM_V1 W4:值 → 展示名映射(实例/平台/客户端等非模型域复用本件;
   *  缺省 = 原值,零回归)。 */
  optionLabels?: Record<string, string>
  /** UNHEXHEXIUM_V1 W4:行内模型图标开关(非模型域关掉,避免语义误示)。 */
  showIcons?: boolean
  /** T2 宽度封顶:模型目录勾选用 `sm:w-64`;表单域父容器约束时留空。 */
  width?: string
}>(), {
  options: () => [],
  groups: undefined,
  placeholder: '',
  label: undefined,
  showIcons: true,
  disabled: false,
  loading: false,
  id: undefined,
  disabledKeys: () => [],
  width: undefined,
})

const selected = defineModel<string[]>({ default: () => [] })

/** 值 → 展示名（非模型域复用本件时由调用方提供）。 */
const labelOf = (value: string) => props.optionLabels?.[value] ?? value

const selectedSet = computed(() => new Set(selected.value))
const disabledSet = computed(() => new Set(props.disabledKeys))

function toggle(value: string) {
  if (disabledSet.value.has(value)) return
  const next = new Set(selectedSet.value)
  if (next.has(value)) next.delete(value)
  else next.add(value)
  selected.value = [...next]
}

// ─── 分组模式:自管搜索过滤 + 组头三态全选(仅作用当前可见项)───────────────
const query = ref('')
const matchQuery = (item: string) => {
  const q = query.value.trim().toLowerCase()
  return q === '' || item.toLowerCase().includes(q)
}
const visibleGroups = computed(() =>
  (props.groups ?? [])
    .map(g => ({ group: g, visible: g.items.filter(matchQuery) }))
    .filter(g => g.visible.length > 0),
)
function groupState(visible: string[]): boolean | 'indeterminate' {
  // TOPAZ_V1 D4:已存在项按「已选」计(不可反选);全为已存在 ⇒ 全选态
  const selectable = visible.filter(item => !disabledSet.value.has(item))
  if (selectable.length === 0) return true
  const sel = selectable.filter(item => selectedSet.value.has(item)).length
  if (sel === 0) return false
  return sel === selectable.length
}
function toggleGroup(visible: string[]) {
  const selectable = visible.filter(item => !disabledSet.value.has(item))
  const allSelected = groupState(visible) === true
  const next = new Set(selectedSet.value)
  for (const item of selectable) {
    if (allSelected) next.delete(item)
    else next.add(item)
  }
  selected.value = [...next]
}
// STRONTIUM_V1 D7(业主令⑧):「全选所有」—— 作用**全量**选项(跨组、不受当前
// 搜索过滤影响);已存在项(disabled)不可反选恒排除。全选态 = 全部可选均已选。
const allSelectable = computed(() =>
  (props.groups ?? []).flatMap(g => g.items).filter(item => !disabledSet.value.has(item)),
)
const allSelectedState = computed(() =>
  allSelectable.value.length > 0
    && allSelectable.value.every(item => selectedSet.value.has(item)),
)
function toggleAll() {
  const next = new Set(selectedSet.value)
  if (allSelectedState.value) next.clear()
  else for (const item of allSelectable.value) next.add(item)
  selected.value = [...next]
}
const groupLabel = (g: CatalogGroup) =>
  g.key === CATALOG_OTHER_GROUP ? t('physicalModels.catalogOtherGroup') : g.label

const summary = computed(() => {
  if (selected.value.length === 0) {
    return props.placeholder || t('common.select')
  }
  if (selected.value.length === 1) return labelOf(selected.value[0] ?? '')
  return t('physicalModels.catalogSelected', { n: selected.value.length })
})
</script>

<template>
  <Popover>
    <PopoverTrigger as-child>
      <!-- eslint-disable-next-line vuejs-accessibility/role-has-required-aria-props -- aria-controls/expanded 由 reka Popover 在运行期接线 -->
      <Button
        :id="props.id"
        variant="outline"
        role="combobox"
        :aria-label="props.label"
        :title="summary"
        :disabled="props.disabled || props.loading"
        class="w-full justify-between font-normal"
        :class="props.width"
      >
        <span class="truncate">{{ summary }}</span>
        <!-- THORIUM_V1 D2(令①):busy 范式 = 单枚 MorphIcon Loader2⇄ChevronsUpDown
             动态变形 + CSS 持续旋转(禁 Spinner/icon 换件互斥挂载)。 -->
        <MorphIcon
          :icon="props.loading ? Loader2 : ChevronsUpDown"
          reducedMotion="user"
          class="size-4 shrink-0 opacity-50"
          :class="props.loading ? 'animate-spin' : ''"
        />
      </Button>
    </PopoverTrigger>
    <PopoverContent
      class="w-auto min-w-(--reka-popover-trigger-width) max-w-96 p-0"
      align="start"
    >
      <!-- 分组模式:自管过滤(ORION_V1 D4) -->
      <Command :should-filter="props.groups != null">
        <CommandInput
          v-model="query"
          :placeholder="t('physicalModels.catalogSearch')"
          :aria-label="props.label ?? t('physicalModels.catalogSearch')"
        />
        <CommandList>
          <CommandEmpty>{{ t('common.noResults') }}</CommandEmpty>
          <!-- 分组模式:全选所有(STRONTIUM D7)+ 组头三态全选 + 组内条目 -->
          <template v-if="props.groups != null">
            <!-- 全选所有行自成一组(无 heading;CommandItem 须在 CommandGroup 上下文内) -->
            <CommandGroup>
              <CommandItem
                :value="'__select_all__'"
                class="gap-2 border-b px-2 py-1.5"
                :aria-label="t('physicalModels.catalogSelectAll')"
                data-testid="catalog-select-all"
                @select="() => toggleAll()"
              >
                <Checkbox
                  :model-value="allSelectedState"
                  class="pointer-events-none"
                  aria-hidden="true"
                  tabindex="-1"
                />
                <span class="text-xs font-semibold">
                  {{ allSelectedState ? t('physicalModels.catalogDeselectAll') : t('physicalModels.catalogSelectAll') }}
                </span>
                <span class="text-muted-foreground text-xs">{{ allSelectable.length }}</span>
              </CommandItem>
            </CommandGroup>
            <CommandGroup
              v-for="{ group, visible } in visibleGroups"
              :key="group.key"
              :heading="groupLabel(group)"
            >
              <CommandItem
                :value="`__group__${group.key}`"
                class="gap-2 border-b px-2 py-1.5"
                :aria-label="t('physicalModels.catalogSelectGroup', { n: visible.length })"
                @select="() => toggleGroup(visible)"
              >
                <!-- 视觉三态指示器;交互语义由 CommandItem 行承担(键盘 Enter 可触发) -->
                <Checkbox
                  :model-value="groupState(visible)"
                  class="pointer-events-none"
                  aria-hidden="true"
                  tabindex="-1"
                />
                <span class="text-muted-foreground text-xs font-medium">
                  {{ t('physicalModels.catalogSelectGroup', { n: visible.length }) }}
                </span>
              </CommandItem>
              <CommandItem
                v-for="opt in visible"
                :key="opt"
                :value="opt"
                class="gap-2"
                :disabled="disabledSet.has(opt)"
                :data-already-added="disabledSet.has(opt) ? '' : undefined"
                @select="() => toggle(opt)"
              >
                <!-- TOPAZ_V1 D4:已存在项 = 勾选 + 置灰(不可反选,防重复导入) -->
                <span
                  class="flex size-4 shrink-0 items-center justify-center rounded-sm border"
                  :class="(selectedSet.has(opt) || disabledSet.has(opt)) ? 'border-primary bg-primary text-primary-foreground' : 'border-input'"
                >
                  <MorphIcon :icon="Check" reducedMotion="user"
                    v-if="selectedSet.has(opt) || disabledSet.has(opt)"
                    class="size-3"
                  />
                </span>
                <!-- XENON_V1 D12/V260:本件唯一域 = 模型 id 多选(上游目录导入),
                     行内必挂 ModelIcon(与其余模型选择面同律) -->
                <ModelIcon :name="opt" v-if="props.showIcons"
                  size="size-3.5"
                />
                <span class="min-w-0 whitespace-normal break-words font-mono text-md">{{ labelOf(opt) }}</span>
                <span
                  v-if="disabledSet.has(opt)"
                  class="ml-auto shrink-0 text-2xs text-muted-foreground"
                >
                  {{ t('physicalModels.catalogAlreadyAdded') }}
                </span>
              </CommandItem>
            </CommandGroup>
            <!-- URANIUM D10(令⑪):空态归官方 CommandEmpty 单轨(旧自管 div 第二实现退役;
                 should-filter=false 下的可见性由 v-if 承担,样式吃官方件) -->
            <CommandEmpty v-if="visibleGroups.length === 0">
              {{ t('common.noResults') }}
            </CommandEmpty>
          </template>
          <!-- 平铺模式:既有行为 -->
          <CommandGroup v-else>
            <CommandItem
              v-for="opt in props.options"
              :key="opt"
              :value="opt"
              class="gap-2"
              @select="() => toggle(opt)"
            >
              <span
                class="flex size-4 shrink-0 items-center justify-center rounded-sm border"
                :class="selectedSet.has(opt) ? 'border-primary bg-primary text-primary-foreground' : 'border-input'"
              >
                <MorphIcon :icon="Check" reducedMotion="user"
                  v-if="selectedSet.has(opt)"
                  class="size-3"
                />
              </span>
              <!-- XENON_V1 D12/V260:本件唯一域 = 模型 id 多选(上游目录导入),
                   行内必挂 ModelIcon(与其余模型选择面同律) -->
              <ModelIcon :name="opt" v-if="props.showIcons"
                size="size-3.5"
              />
              <span class="min-w-0 whitespace-normal break-words font-mono text-md">{{ labelOf(opt) }}</span>
            </CommandItem>
          </CommandGroup>
        </CommandList>
      </Command>
    </PopoverContent>
  </Popover>
</template>
