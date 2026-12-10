<script setup lang="ts">
/**
 * 顶栏导航（UNBIHEXIUM_V1 D1 建;**UNTRISEPTIUM_V1 令⑦⑬（第一百三十五次业主令,
 * 2026-11-19)再改判**:「顶栏中的按钮要求仅仅移动端才收纳入菜单中，桌面端不需要
 * 收纳」+「顺序 = 控制台、模型目录、市场观测、生态图鉴、关于，然后是群组、通知和
 * 头像组件。不再显示“门户”」⇒
 *  * 桌面端（md+）= **平铺按钮列**（publicNav 单源,选中态高亮,令⑦）+ 群组内联;
 *    通知铃/头像由壳层动作区续接（顶栏序 = 导航 → 群组 → 通知 → 头像,令⑦）;
 *  * 移动端（<md）= 「更多」收纳窗（**HoverCard**;UNHEXBIUM W6 令⑥:悬停展开,
 *    触屏点按等价;公共导航 + 群组单源入窗）;
 *  * 侧栏条目禁入顶栏（令① 续用:顶栏与侧栏集合互斥,侧栏单源零回潮）。
 * 形态分叉 = 纯 CSS 断点类（`hidden md:flex` / `md:hidden`）,零 JS 媒体查询
 * （appbar_order ④ 臂续用）;门户条目已随令⑦自 publicNav 退役（路由 `/` 保留）。
 */
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Menu } from 'lucide'
import type { IconNode } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { RouterLink, useRoute } from 'vue-router'
import { publicNavOf } from '@/lib/publicNav'
import { prefetchTo } from '@/lib/routePrefetch'
import { t, type MessageKey } from '@/locales'
import { usePublicConfigStore } from '@/stores/public-config'
import { useSessionStore } from '@/stores/session'
import { Button } from '@/components/ui/button'
import {
  HoverCard,
  HoverCardContent,
  HoverCardTrigger,
} from '@/components/ui/hover-card'
import CommunityGroupsMenu from '@/components/layout/CommunityGroupsMenu.vue'

const props = defineProps<{
  /** 消费壳(公共导航 scope 过滤单源 = `lib/publicNav.ts::publicNavOf`) */
  shell: 'public' | 'console'
}>()

const open = ref(false)
/** UNHEXBIUM W6(令⑥):移动收纳窗 = 悬停菜单。
 *  * 指针设备(pointer:fine):hover 开/关(由触发区与内容层 pointerenter/leave 驱动);
 *  * 触屏(pointer:coarse):无 hover 物理能力 ⇒ 点按开合;reka 的 pointerleave 关闭
 *    在触屏上会在抬手瞬间触发 ⇒ 粗指针下忽略它的 close,只认点按/Esc/外部点击。
 *  * 两档同:Esc 与外部 pointerdown 关闭(旧 DropdownMenu 语义等价)。 */
const coarse = typeof window !== 'undefined' && (window.matchMedia?.('(pointer: coarse)').matches ?? false)

function onOpenChange(v: boolean) {
  if (v) open.value = true
  else if (!coarse) open.value = false
}

function onDocPointerDown(e: Event) {
  const el = e.target as Element | null
  if (el?.closest('[data-testid="appbar-topmenu"],[data-testid="appbar-topmenu-trigger"]')) return
  open.value = false
}
function onDocKeydown(e: Event) {
  if ((e as KeyboardEvent).key === 'Escape') open.value = false
}
watch(open, (v) => {
  const fn = v ? 'addEventListener' : 'removeEventListener'
  document[fn]('pointerdown', onDocPointerDown, true)
  document[fn]('keydown', onDocKeydown)
})
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onDocPointerDown, true)
  document.removeEventListener('keydown', onDocKeydown)
})

const config = usePublicConfigStore()
const session = useSessionStore()
const route = useRoute()

interface TopMenuEntry {
  key: string
  to: string
  icon: IconNode
  labelKey: MessageKey
  testId: string
}

/** 公共导航(publicNav 单源;testId 同源,j25 两档共用锚) */
const publicEntries = computed<TopMenuEntry[]>(() =>
  publicNavOf(props.shell, {
    isAuthed: session.isAuthed,
    landingEnabled: config.landingEnabled,
    ecosystemEnabled: config.ecosystemEnabled,
    rankingsPublic: config.rankingsPublic,
    modelsPublic: config.modelsPublic,
  }).map(e => ({ key: e.key, to: e.to, icon: e.icon, labelKey: e.labelKey, testId: e.testId })),
)

/** 当前路由是否命中条目(`/` 精确;其余按段前缀;与 publicNav 同律) */
function isActive(to: string): boolean {
  if (to === '/') return route.path === '/'
  return route.path === to || route.path.startsWith(`${to}/`)
}

/** 选中态高亮(令⑦:选中的按钮展示被选中,非隐藏) */
function entryClass(to: string): string {
  return isActive(to)
    ? 'bg-accent text-accent-foreground'
    : 'text-muted-foreground hover:bg-accent/40 hover:text-foreground'
}
</script>

<template>
  <!-- 桌面平铺(md+;UNTRISEPTIUM 令⑬:桌面端不收纳) -->
  <nav
    class="hidden items-center gap-0.5 md:flex"
    data-testid="appbar-flat-nav"
  >
    <Button
      v-for="e in publicEntries"
      :key="e.key"
      variant="ghost"
      size="sm"
      as-child
    >
      <RouterLink
        :to="e.to"
        :data-testid="e.testId"
        :aria-current="isActive(e.to) ? 'page' : undefined"
        class="gap-1.5 px-2.5"
        :class="entryClass(e.to)"
        @pointerenter="prefetchTo(e.to)"
        @focusin="prefetchTo(e.to)"
      >
        <MorphIcon :icon="e.icon" reducedMotion="user" class="size-4 shrink-0" aria-hidden="true" />
        <span>{{ t(e.labelKey) }}</span>
      </RouterLink>
    </Button>
    <!-- 群组(同件复用;桌面内联 = 令⑦ 群组居导航之后) -->
    <CommunityGroupsMenu />
  </nav>
  <!-- 移动收纳窗(<md;UNTRISEPTIUM 令⑬:仅移动端收纳;UNHEXBIUM W6:悬停菜单) -->
  <span
    class="md:hidden"
    @pointerenter="!coarse && (open = true)"
    @pointerleave="!coarse && (open = false)"
  >
    <HoverCard
      :open="open"
      :open-delay="80"
      :close-delay="120"
      @update:open="onOpenChange"
    >
      <HoverCardTrigger as-child>
        <Button
          variant="ghost"
          size="icon-sm"
          :aria-label="t('common.moreActions')"
          :aria-expanded="open"
          data-testid="appbar-topmenu-trigger"
          @click="coarse ? (open = !open) : (open = true)"
        >
          <MorphIcon :icon="Menu" reducedMotion="user" />
        </Button>
      </HoverCardTrigger>
      <HoverCardContent
        align="start"
        :side-offset="8"
        class="w-auto min-w-56 max-h-[70vh] overflow-y-auto p-1"
        data-testid="appbar-topmenu"
      >
        <!-- 公共导航(publicNav 单源;顶栏按钮禁与侧栏有关系 = 令①,窗内零侧栏条目) -->
        <nav
          class="flex flex-col"
          role="navigation"
        >
          <RouterLink
            v-for="e in publicEntries"
            :key="e.key"
            :to="e.to"
            :data-testid="e.testId"
            :aria-current="isActive(e.to) ? 'page' : undefined"
            class="flex items-center gap-2 rounded-sm px-2 py-1.5 text-sm"
            :class="entryClass(e.to)"
            @pointerenter="prefetchTo(e.to)"
            @focusin="prefetchTo(e.to)"
            @click="open = false"
          >
            <MorphIcon :icon="e.icon" reducedMotion="user" class="size-4 shrink-0" aria-hidden="true" />
            <span>{{ t(e.labelKey) }}</span>
          </RouterLink>
          <!-- 群组图标钮(同件复用;群组唯一住址 = 本窗,侧栏 footer 不再承载) -->
          <div
            v-if="publicEntries.length > 0"
            class="my-1 h-px bg-border"
          />
          <div
            class="flex items-center gap-1 px-2 py-1.5"
            data-testid="appbar-topmenu-groups"
          >
            <CommunityGroupsMenu />
          </div>
        </nav>
      </HoverCardContent>
    </HoverCard>
  </span>
</template>
