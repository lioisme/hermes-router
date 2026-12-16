<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, watch } from 'vue'
import { useRoute } from 'vue-router'
import AppSidebar from '@/components/layout/AppSidebar.vue'
import SiteHeader from '@/components/layout/SiteHeader.vue'
import ActivityDock from '@/components/layout/ActivityDock.vue'
import { SidebarInset, SidebarProvider } from '@/components/ui/sidebar'
import { resetConfirm } from '@/composables/useConfirm'
import { t } from '@/locales'
import { registerScrollHost, unregisterScrollHost } from '@/lib/scrollHost'
import { useUiStore } from '@/stores/ui'

const route = useRoute()
const ui = useUiStore()

/**
 * PALLADIUM_V1 D6(业主要求⑤):框架不得替页面记住状态。换页一律回顶
 * (旧「路径→scrollTop 记账」整体退役,理由见 HEAD 版本在册注释);
 * 确认框属发起页的态,换页按取消归还(模块级 confirmState 跨页驻留 = 幽灵弹层)。
 * OBSIDIAN_D2:唯一纵向滚动宿主 = 内容层 `#app-scroll`(Appbar 是兄弟)。
 *
 * **PLUMBUM_V1 D7(第七十一次业主令⑧ / 审计 PB-36)**:复位职责**上移**到
 * `lib/scrollHost.ts` 注册表 + 路由层单点(`router/index.ts` 的 `afterEach`)。
 * 本件只把控制台宿主 `#app-scroll` 登记进注册表;公共壳另登记 `#public-scroll`
 * (`AuthShell`)。旧形态把宿主写成私有 id ⇒ 其余渲染腿静默丢失复位能力
 * (业主实报:A 页滑到底 → 进 B 页仍在底部)。新增渲染腿只需登记,无需改本件。
 */
const SCROLL_HOST_ID = 'app-shell-console'
onMounted(() => {
  registerScrollHost(SCROLL_HOST_ID, () => document.getElementById('app-scroll'))
})
onBeforeUnmount(() => {
  unregisterScrollHost(SCROLL_HOST_ID)
})

watch(
  () => route.path,
  () => {
    void nextTick(() => {
      resetConfirm()
    })
  },
  { immediate: true },
)

/**
 * EINSTEINIUM_V1 D4(EI-12):旧 OPAL D7「匿名公网开放腿」已退役 ——
 * 公开面全部升顶层路由(公共壳 `AuthShell`),AppShell 恒为登录态控制台壳。
 */
</script>

<template>
  <SidebarProvider
    v-model:open="ui.sidebarOpen"
    class="h-svh overflow-hidden"
    :style="{ '--sidebar-width': 'calc(var(--spacing) * 72)', '--header-height': 'calc(var(--spacing) * 12)' }"
  >
    <a
      href="#main-content"
      class="sr-only focus:not-sr-only focus:absolute focus:left-4 focus:top-4 focus:z-50 focus:rounded-md focus:bg-primary focus:px-3 focus:py-2 focus:text-sm focus:text-primary-foreground"
    >
      {{ t('common.skipToContent') }}
    </a>
    <AppSidebar />
    <!-- CAESIUM D8(要求⑧):Appbar 与滚动区是**兄弟**,不是包含关系。
         旧形态把 SiteHeader 放进滚动宿主 ⇒ 宿主的纵向滚动条自 inset 顶边画起,
         一路盖过 Appbar 那一带(业主原话「纵向滑动条包括了 Appbar 的区域」)。
         宿主下移到内容层,滚动条天然只覆盖内容区;`sticky top-0` 的钉位随之失效
         但无副作用(它本就在流内固定行位)。`h-svh overflow-hidden` 在 provider 上,
         文档永不承担滚动 ⇒ 视口级滚动条不可达(禁回潮)。 -->
    <SidebarInset>
      <SiteHeader />
      <div
        id="app-scroll"
        tabindex="0"
        class="flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain"
      >
        <!-- OBSIDIAN D2(要求②/⑦类同项):
             ① 标签由 `main` 改 `div` —— SidebarInset(官方件)自身已渲染 `<main>`,
                此处再开一个即「双 main 地标」(实测 mainCount=2),既违反 a11y 单地标,
                又使门禁 `querySelector('main')` 命中外层。改在**本仓布局层**收敛,
                不魔改 vendored 组件(AGENTS/EXCEPTIONS「禁改第三方组件」)。
                `tabindex="-1"` 保 skip-link 聚焦能力。
             ② 删 `min-h-svh` —— 外层链已提供整屏高度,内容区再声明一次会使内容
                恒比视口高约 96px(48 头部 + 48 自身),即「短页也必出竖滚动条」。
             ③ CAESIUM D8:`min-h-0` 让 flex 子项可收缩(否则内容溢出会撑破宿主
                而不是触发滚动)。 -->
        <div
          id="main-content"
          tabindex="-1"
          class="relative flex min-h-0 min-w-0 flex-1 flex-col gap-4 bg-background p-(--gutter-page) @container/main outline-none"
        >
          <RouterView />
        </div>
      </div>
    </SidebarInset>
    <!-- Popup activity dock (console only; hidden on the activity center page). -->
    <ActivityDock />
  </SidebarProvider>
</template>
