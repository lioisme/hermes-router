<script setup lang="ts">
import Breadcrumbs from '@/components/layout/Breadcrumbs.vue'
import AppbarUser from '@/components/layout/AppbarUser.vue'
import AppbarTopMenu from '@/components/layout/AppbarTopMenu.vue'
import AnnouncementCenter from '@/components/layout/AnnouncementCenter.vue'
import { Separator } from '@/components/ui/separator'
import { SidebarTrigger } from '@/components/ui/sidebar'

/**
 * 控制台壳 Appbar(沿革见 git;**UNTRIHEXIUM_V1 D1（第一百三十四次业主令①,本批
 * 改判,推翻 133次令② 桌面平铺与 129①「控制台壳禁引 AppbarTopMenu」**):
 *
 * 业主令① 逐字:「顶栏中的按钮无论是移动端还是桌面端禁止和侧边栏有关系。侧边栏
 * 仅仅放置侧边栏的项目。顶栏中的按钮要求是用顶栏的一个菜单或者视图收纳」⇒
 * 两档动作区同构 = **「更多」收纳窗(公共导航+群组,AppbarTopMenu;UNHEXBIUM W6
 * 起 = 官方 `HoverCard` 悬停菜单,触屏点按等价) → 通知铃 → 头像**;侧栏专属件保留:`SidebarTrigger`
 * (侧栏自身开关,非导航重复;两档常驻 = 129①)与 `Breadcrumbs`(定位面包屑,
 * 非入口钮)。
 * 位序判据同 `appbar_order.mjs`(134① 判据) + e2e `j25`。
 */
</script>

<template>
  <!-- CERIUM_V1 D5(业主令⑤「和最开始的不一样」):基线(0150cda = 官方 demo 配套)里
       本件带 `transition-[width,height] ease-linear` —— 折叠形态 = icon 档时
       `group-has-…:h-(--header-height)` 的高度变化即官方动画的一部分;TITANIUM D1
       以「布局过渡禁令」删除了它 ⇒ 折叠时 Appbar 高度跳变,正是业主所见「动画不对」
       的另一半。本件是**业务件**但该过渡是官方 demo 配套语义(高度只随 icon 档变化,
       offcanvas 档恒 --header-height 无动画),故按官方形态恢复;TI-01d 的 forbid
       模式只钉 width/left/right/margin,height 不在其列(基线官方 demo 即如此)。 -->
  <header class="sticky top-0 z-20 flex h-(--header-height) shrink-0 items-center gap-2 border-b bg-background/95 backdrop-blur supports-[backdrop-filter]:bg-background/80 transition-[width,height] ease-linear group-has-data-[collapsible=icon]/sidebar-wrapper:h-(--header-height)">
    <!-- OBSIDIAN D2(要求⑨「贯穿」的一半):内层原无确定高度 ⇒ Separator 的
         `self-stretch` 只能撑到最高兄弟(36px),而非栏高。补 `h-full` 后
         交叉轴基准 = 头部内容盒(48 − 1px 底边)⇒ 分割线真正贯穿整栏。 -->
    <div class="flex h-full w-full items-center gap-1 px-4 lg:gap-2 lg:px-6">
      <!-- UNTRINILIUM_V1 D1(令①)→ 134① 续用:标准侧边栏两档常驻(SidebarTrigger =
           侧栏自身开关,非导航入口钮);面包屑 = 定位面,非侧栏同款入口。 -->
      <SidebarTrigger class="-ml-1" />
      <!-- OBSIDIAN D2(业主要求⑨):原带 `data-[orientation=vertical]:h-4`。
           官方 Separator base 已含 `self-stretch`(= 通高),而 h-4 与 self-stretch
           属不同 twMerge 组 ⇒ 两条同时生效,交叉轴有定值时 stretch 退化,
           实测线高 16px 且线心比栏心偏上 10.33px(既不贯穿也不居中)。
           删该覆写即回到官方语义:撑满栏高、天然居中。 -->
      <Separator orientation="vertical" class="mx-2" />
      <Breadcrumbs />
      <!-- UNTRIHEXIUM_V1 D1(令①):两档动作区同构 = 更多(公共导航+群组收纳窗) →
           通知 → 头像;NEXUS_V1 D10:Appbar 搜索与 ⌘K 入口退役(业主要求⑩)。 -->
      <div class="ml-auto flex items-center gap-1.5">
        <AppbarTopMenu shell="console" />
        <AnnouncementCenter />
        <AppbarUser />
      </div>
    </div>
  </header>
</template>
