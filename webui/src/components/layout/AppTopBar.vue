<script setup lang="ts">
/**
 * 公共壳固定 Appbar(COBALT_V1 D17 / 不变量 V358 · 业主第四十九次后令⑰)。
 *
 * 业主口径:「门户/关于/登录注册等所有界面要求**固定 Appbar**,图标+标题在
 * **Appbar 左上角**,尺寸位置**与控制台一致**」。
 *
 * **UNTRIHEXIUM_V1 D1(128次) → UNTRISEPTIUM_V1 令⑬(135次) → UNHEXBIUM W6(159次令⑥)**:
 * 现行形态 = 桌面平铺导航(`hidden md:flex`) + **移动端「更多」收纳窗 = 官方
 * `HoverCard` 悬停菜单**(触屏点按等价;旧点击式 DropdownMenu 退役);位序 =
 * 导航 → 群组 → 通知 → 账号位;判据 = `appbar_order.mjs` + e2e `j25`。
 */
import { RouterLink } from 'vue-router'
import AnnouncementCenter from '@/components/layout/AnnouncementCenter.vue'
import AppbarTopMenu from '@/components/layout/AppbarTopMenu.vue'
import { APP_LOGO_URL } from '@/lib/brandIcons'
import { useBrandStore } from '@/stores/brand'

const brand = useBrandStore()

withDefaults(defineProps<{
  /** 品牌链接目标(门户 → `/`;认证/错误页 → `/usage`) */
  brandTo?: string
}>(), {
  brandTo: '/usage',
})
</script>

<template>
  <header
    class="sticky top-0 z-20 flex h-[var(--header-height,3rem)] shrink-0 items-center gap-2 border-b border-border bg-background/95 px-4 backdrop-blur lg:px-6"
    data-testid="app-topbar"
  >
    <!-- 窄档让位:品牌轨可收缩(否则长站名 + 导航触发器会把栏挤出行外) -->
    <RouterLink
      :to="brandTo"
      class="flex min-w-0 items-center gap-2 font-semibold"
    >
      <!-- CHROMA D8(业主要求⑧):徽标唯一来源 = `public/icon.svg` 文件(禁内联 path) -->
      <img
        :src="APP_LOGO_URL"
        alt=""
        data-app-logo
        class="size-8 shrink-0"
      >
      <!-- IRIDIUM D4(★b):字标中性 `text-foreground`(浅底 16.8:1 / 暗底 17:1) -->
      <span class="truncate text-foreground">{{ brand.brandName }}</span>
    </RouterLink>
    <!-- UNTRIHEXIUM_V1 D1(令①):两档动作区同构 = 更多 → 通知 → 账号位;
         账号位(POLONIUM Q-7 裁决保留)恒在收纳窗右侧。 -->
    <div class="ml-auto flex items-center gap-2">
      <AppbarTopMenu shell="public" />
      <AnnouncementCenter />
      <slot name="account" />
    </div>
  </header>
</template>
