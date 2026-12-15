<script setup lang="ts">
import PublicFooter from '@/components/layout/PublicFooter.vue'
import AppTopBar from '@/components/layout/AppTopBar.vue'
import AppbarUser from '@/components/layout/AppbarUser.vue'
import AppbarAccountMenu from '@/components/layout/AppbarAccountMenu.vue'
import { useSessionStore } from '@/stores/session'

/**
 * **NEPTUNIUM_V1 D8（第七十四次业主令④，2026-10-17）**：公共壳账号位。
 * **ZINC_V1 D7（第八十一次业主令⑦；ADR-ZN-06；R-ZN-04 同批）改判**：账号位补
 * **已登录分支**。
 *
 * 病灶（审计 A-05 → ZN-25，业主本轮实报「门户、关于页 Appbar 菜单错位，疑与缺头像
 * 组件有关」= **确证**）：本件只在**匿名态**渲染登录/注册，已登录访客在门户 / 关于 /
 * 图鉴 / 认证页**没有任何账号位**（`account` 槽为空），而控制台壳恒有 `AppbarUser`
 * ⇒ 两壳右缘宽度不一致：已登录用户从门户切到控制台时，Appbar 右端**突然多出一块**，
 * 右侧动作区（菜单触发器）的位置随登录态跳变 —— 这正是业主看到的「菜单错位」。
 *
 * 现行契约（**两壳同构**）：`account` 槽 = 已登录 ⇒ `AppbarUser`（**复用控制台壳
 * 同一件，零第二实现**）；匿名 ⇒ 登录（恒在）+ 注册（随
 * `public-config.registration_enabled` —— 关闸时后端不接受注册，给入口 = 死链）。
 * 位序仍按令④（菜单紧左、账号紧右），载体仍是官方 `NavigationMenu` 基元
 * （**不引入裸按钮**，`appbar_order.mjs` 的「零裸标签」臂继续守）。
 * 判据 = `appbar_order.mjs`（静态：账号位在菜单之后）+ e2e `j25`（两壳 × 已登录/
 * 匿名四态，已登录的 `appbar-user` 右缘与控制台壳同值）。
 */
import { onBeforeUnmount, onMounted } from 'vue'
import { registerScrollHost, unregisterScrollHost } from '@/lib/scrollHost'

const session = useSessionStore()

/**
 * EINSTEINIUM_V1 D3(EI-09):公共壳框架化 —— 顶栏是固定兄弟,`#public-scroll`
 * 是唯一纵向滚动宿主(与控制台 `#app-scroll` 同构)。旧形态把滚动交给文档 +
 * `sticky`;弹层锁滚动/移动端回弹/祖先 overflow 变化都会让 sticky 的 scrollport
 * 降级(业主实报「关于/市场观测纵向滑动时顶栏也会动」)。宿主登记进
 * `lib/scrollHost.ts`,换页回顶与其它渲染腿同源。
 */
const SCROLL_HOST_ID = 'public-shell'
onMounted(() => {
  registerScrollHost(SCROLL_HOST_ID, () => document.getElementById('public-scroll'))
})
onBeforeUnmount(() => {
  unregisterScrollHost(SCROLL_HOST_ID)
})

// OPAL_V1 D4(第四十三次业主后令④):门户壳复用 ——
// `brandTo`:头部品牌链接目标(门户页 → 自身 `/`;认证页保持 `/usage`);
// `wide`:宽内容档(门户 hero 全宽、顶部对齐;认证页保持居中窄卡)。
// 两枚缺省值 = 认证页行为逐字节不变。
withDefaults(defineProps<{
  brandTo?: string
  wide?: boolean
}>(), {
  brandTo: '/usage',
  wide: false,
})

/** 认证页公共骨架:极简居中卡片 + 细网格底纹 + 品牌角标(UI_V4 D7:偏好控件收敛至设置页) */
</script>

<template>
  <div class="relative flex h-svh flex-col overflow-hidden bg-background">
    <div
      aria-hidden="true"
      class="pointer-events-none fixed inset-0 [background-image:linear-gradient(to_right,var(--border)_1px,transparent_1px),linear-gradient(to_bottom,var(--border)_1px,transparent_1px)] [background-size:44px_44px] opacity-40 [mask-image:radial-gradient(ellipse_60%_60%_at_50%_40%,black,transparent)]"
    />
    <!-- COBALT_V1 D17:公共壳品牌位 = `AppTopBar` 单源(固定 sticky、与控制台
         Appbar 同高同内距、品牌 size-8 同尺);旧形态本件自写 `<header>` +
         `size-6` 徽标 + 非 sticky,与控制台两处各不相同。 -->
    <AppTopBar :brand-to="brandTo" class="shrink-0">
      <template #account>
        <!-- ZINC_V1 D7（令⑦；ADR-ZN-06）：**已登录 = AppbarUser**（与控制台壳
             同一件，零第二实现）—— 两壳右缘因此一致，菜单触发器位置不随登录态
             跳变（业主所报「门户/关于页 Appbar 菜单错位」的根因即此位为空）。
        LANTHANUM_V1 D5（WO-110 TG11 令源正例）：匿名账号位 = `AppbarAccountMenu`
             （登录/注册收入单菜单，触发器 = 账号图标 ghost 钮，与已登录头像菜单
             形态对齐）；NEPTUNIUM D8 的「两枚文本入口」原契约随本令退役。 -->
        <AppbarUser v-if="session.isAuthed" />
        <AppbarAccountMenu v-else />
      </template>
    </AppTopBar>
    <!-- EINSTEINIUM_V1 D3(EI-09):唯一纵向滚动宿主。顶栏在上方作为固定兄弟;
         内容区 `overflow-x-clip` = 页级零横滚(卡片内 HScroll/Table 仍可自滚)。
         宿主 id 供 `lib/scrollHost.ts` 换页回顶登记。 -->
    <div
      id="public-scroll"
      tabindex="0"
      class="relative z-10 flex min-h-0 flex-1 flex-col overflow-x-clip overflow-y-auto"
    >
    <!-- STRONTIUM_V1 D12(业主令⑭):认证卡与 Appbar 保持距离 —— 窄卡档
         `pt-[var(--header-height,3rem)]`(卡顶距 Appbar 底 ≥ 一个栏高),宽档
         `py-8` 已含同值上距。居中基准含上距(flex-1 剩余空间再均分)⇒ 视觉重心
         恒在 Appbar 之下,零重叠可能。 -->
    <main
      class="relative z-10 flex flex-1 justify-center px-4 pb-[calc(4rem+env(safe-area-inset-bottom))]"
      :class="wide ? 'items-start py-8' : 'items-center pt-[var(--header-height,3rem)]'"
    >
      <div :class="wide ? 'w-full max-w-5xl' : 'w-full max-w-sm'">
        <slot />
      </div>
    </main>
    <!-- WO-162 令⑤:公共页脚 = 独立可配置件(管理台「品牌」分区;非控制台壳唯一消费面)。
         旧内联固定文案与 foot-start 死插槽同批退役。 -->
    <PublicFooter />
    </div>
  </div>
</template>
