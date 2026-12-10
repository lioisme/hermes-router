<script setup lang="ts">
import { computed, onMounted } from 'vue'
import type { IconNode } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { useRoute } from 'vue-router'
import {
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  useSidebar,
} from '@/components/ui/sidebar'
import { prefetchIdle, prefetchTo } from '@/lib/routePrefetch'
import { useSessionStore } from '@/stores/session'

export interface NavItem {
  title: string
  to: string
  icon?: IconNode
  exact?: boolean
  /** ORION_V1 D11:条目级管理域判定(业务管理组对非 admin 仅显用户域条目) */
  adminOnly?: boolean
}

// RHENIUM_V1(V137):本组件恒单层平铺渲染,禁二级分组归并/子标签
//(第二十五次后令;领域语义住 ARCHITECTURE §8.11,不入呈现面)。
const props = defineProps<{
  label?: string
  items: NavItem[]
}>()

const route = useRoute()
const session = useSessionStore()
// CRAFT_V1 D13(要求⑯):移动端点导航后自动收起抽屉(桌面折叠行为不变)
const { isMobile, setOpenMobile } = useSidebar()

// ORION_V1 D11:条目级权限过滤(adminOnly 条目对非 admin 隐藏;组内全部隐藏
// 时整组不渲染 —— 由 visibleItems 判空驱动)。
// CAESIUM_V1 D8(要求⑧/V50):读 `chromeIsAdmin` 而非 `isAdmin` —— 后者在会话探测
// 完成前恒为 false,于是每次刷新管理条目一次性弹出 = 业主所见「侧栏在闪/在动」。
const visibleItems = computed(() =>
  props.items.filter(item => !item.adminOnly || session.chromeIsAdmin),
)

function isActive(item: NavItem): boolean {
  if (item.exact) return route.path === item.to
  return route.path === item.to || route.path.startsWith(`${item.to}/`)
}

function onNavClick(): void {
  if (isMobile.value) setOpenMobile(false)
}

// MOSCOVIUM_V1 D10(令⑤):空闲期预取本组导航项页壳 chunk(悬停预取之外的兜底;
// 幂等,失败静默 —— 点击时正常加载)。
onMounted(() => {
  prefetchIdle(visibleItems.value.map(i => i.to))
})
</script>

<template>
  <SidebarGroup v-if="visibleItems.length > 0">
    <SidebarGroupLabel v-if="props.label">
      {{ props.label }}
    </SidebarGroupLabel>
    <SidebarGroupContent>
      <SidebarMenu>
        <SidebarMenuItem v-for="item in visibleItems" :key="item.to">
          <SidebarMenuButton as-child :is-active="isActive(item)" :tooltip="item.title">
            <RouterLink
              :to="item.to"
              @click="onNavClick"
              @pointerenter="prefetchTo(item.to)"
              @focusin="prefetchTo(item.to)"
            >
              <MorphIcon :icon="item.icon" reducedMotion="user" v-if="item.icon" />
              <span>{{ item.title }}</span>
            </RouterLink>
          </SidebarMenuButton>
        </SidebarMenuItem>
      </SidebarMenu>
    </SidebarGroupContent>
  </SidebarGroup>
</template>
