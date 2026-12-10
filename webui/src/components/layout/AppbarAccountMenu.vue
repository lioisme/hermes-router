<script setup lang="ts">
import { LogIn, UserRound, UserPlus } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { RouterLink } from 'vue-router'
import { t } from '@/locales'
import { usePublicConfigStore } from '@/stores/public-config'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

/**
 * **LANTHANUM_V1 D5(WO-110 TG11,业主令源正例「门户顶栏登录/注册收入菜单」)**:
 * 公共壳**匿名账号位** = 单触发器 + 官方 DropdownMenu(登录/注册)。
 *
 * 改判链留痕:NEPTUNIUM_V1 D8 立「匿名两枚文本入口」→ 本令改判菜单化(与已登录
 * `AppbarUser` 头像菜单**形态对齐**:ghost icon 触发器 + `side=bottom align=end`)。
 * 不新增第二枚 NavigationMenu 根(j25:319 的 MENU 计数=1 判据继续守——菜单是
 * DropdownMenu,不是导航菜单);`appbar_order.mjs` 零裸标签臂守官方 Button 载体。
 *
 * 注册项随 `public-config.registration_enabled` 显隐(关闸给入口 = 死链,ZINC D7 原律);
 * 登录/注册项保留 `appbar-login`/`appbar-register` testid(e2e j25/j39 开菜单后断言)。
 */
const config = usePublicConfigStore()
</script>

<template>
  <DropdownMenu>
    <DropdownMenuTrigger as-child>
      <Button
        variant="ghost"
        size="icon"
        class="rounded-full"
        data-testid="appbar-account"
        :aria-label="t('nav.account')"
      >
        <MorphIcon :icon="UserRound" reducedMotion="user" class="size-5" />
      </Button>
    </DropdownMenuTrigger>
    <DropdownMenuContent
      class="min-w-40"
      side="bottom"
      align="end"
      :side-offset="8"
    >
      <DropdownMenuGroup>
        <DropdownMenuItem as-child>
          <RouterLink to="/login" data-testid="appbar-login">
            <MorphIcon :icon="LogIn" reducedMotion="user" />
            {{ t('nav.login') }}
          </RouterLink>
        </DropdownMenuItem>
        <DropdownMenuItem
          v-if="config.registrationEnabled"
          as-child
        >
          <RouterLink to="/register" data-testid="appbar-register">
            <MorphIcon :icon="UserPlus" reducedMotion="user" />
            {{ t('nav.register') }}
          </RouterLink>
        </DropdownMenuItem>
      </DropdownMenuGroup>
    </DropdownMenuContent>
  </DropdownMenu>
</template>
