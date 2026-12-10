<script setup lang="ts">
/**
 * 行操作**唯一入口**（BROMINE_V1 D2；第八十二次业主令③⑩；ADR-BR-02/07）。
 *
 * 令⑩ 逐字：「接入板块按钮只保留一个「更多」按钮，不把操作按钮平铺」。全站行尾
 * 因此只允许一枚触发器 + 一个官方 `DropdownMenu`；页面把动作声明成 `items`，禁再
 * 手写 `div.flex.justify-end.gap-1 > Button` 的平铺簇。
 *
 * 几何契约（AC-03）：单枚 `icon-sm` 触发器 = 32px，单元格 `px-2` ⇒ 操作列宽 48px；
 * `StackTable` 用实测控件簇墨宽派生列宽，本件不写任何 px 魔数。
 */
import type { Component } from 'vue'
import { EllipsisVertical } from 'lucide'
import { MorphIcon, type IconInput } from 'morphicons/vue'
import { t } from '@/locales'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

export interface RowActionItem {
  /** 稳定键（测试/去重锚；不渲染） */
  key: string
  /** 可见文案（已翻译） */
  label: string
  /**
   * 前置图标（lucide 组件）—— **必填**（CALIFORNIUM_V1 D6 / CF-16 类型级门禁:
   * AURUM_V2「动作菜单项必须有图标」;此前为可选,数据驱动 items 的缺图标
   * 静态门禁探不到 ⇒ 类型面收口,vue-tsc 直拦新违例)。
   */
  icon: Component
  /** 危险动作（删除/解绑） */
  destructive?: boolean
  disabled?: boolean
  /** 选中回调；由页面决定导航 / 弹层 / API 调用 */
  onSelect: () => void
  /** 菜单项 testid（可选；页面需按名定位单项时给，缺省只出 data-action） */
  testId?: string
}

const props = withDefaults(defineProps<{
  items: readonly RowActionItem[]
  /** 触发器可访问名；缺省 = `common.moreActions`（五语同源） */
  label?: string
  /** 触发器 testid；缺省 = `row-more`（既有表格行锚位；卡面可传具名 id） */
  testId?: string
}>(), {
  label: undefined,
  testId: undefined,
})

const emit = defineEmits<{ select: [key: string] }>()

/** lucide 组件与 morphicons 的 `IconInput` 在运行期同席；类型面收口在组件边界。 */
function iconOf(item: RowActionItem): IconInput {
  return item.icon as unknown as IconInput
}

function run(item: RowActionItem): void {
  if (item.disabled) return
  item.onSelect()
  emit('select', item.key)
}
</script>

<template>
  <div class="flex justify-end">
    <DropdownMenu>
      <DropdownMenuTrigger as-child>
        <Button
          variant="ghost"
          size="icon-sm"
          class="shrink-0"
          :aria-label="props.label ?? t('common.moreActions')"
          :data-testid="props.testId ?? 'row-more'"
        >
          <MorphIcon :icon="EllipsisVertical" reducedMotion="user" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem
          v-for="item in items"
          :key="item.key"
          :variant="item.destructive ? 'destructive' : 'default'"
          :disabled="item.disabled"
          :data-action="item.key"
          :data-testid="item.testId"
          @select="run(item)"
        >
          <MorphIcon
            :icon="iconOf(item)"
            reducedMotion="user"
          />
          {{ item.label }}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  </div>
</template>
