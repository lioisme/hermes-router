<script setup lang="ts">
import { EMPTY_VALUE } from '@/lib/format'
import { LogOut } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { USER_NAV, userProfilePath } from '@/lib/userNav'
import { computed, type CSSProperties } from 'vue'
import { useRouter } from 'vue-router'
import { t } from '@/locales'
import { useSessionStore } from '@/stores/session'
import { roleBadge } from '@/lib/status'
import { firstGrapheme } from '@/lib/initials'
import { deriveColorOf } from '@/lib/deriveColor'
import {
  Avatar,
  AvatarFallback,
} from '@/components/ui/avatar'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { useConfirm } from '@/composables/useConfirm'
import { notifySuccess } from '@/lib/notify'
import { authApi } from '@/api'

/**
 * Appbar 右上角用户区(PORTAL_V3 D11:自侧栏脚部迁入;菜单 side=bottom)。
 * **UNTRIENNIUM_V1 令⑥(2026-11-20)改判**:菜单保留**钱包界面入口**(`wallet`,
 * 与侧栏同款注册表条目);个人信息页优先 `/id/{username}`(用户名轨,双轨腿
 * WO-111 G9-T1;无用户名回退 `/user/:id`)/ `settings` / 登出。
 */
const session = useSessionStore()
const router = useRouter()
const { ask } = useConfirm()

/** Appbar 菜单 = USER_NAV 注册表子集(顺序/路由/图标单源)。令⑥:钱包入口保留。 */
const APPBAR_KEYS = ['profile', 'wallet', 'settings', 'sessions'] as const
/** 令⑥:个人信息页优先用户名轨 `/id/{username}`(空用户名回退 uuid 轨)。 */
const profileTo = computed(() => userProfilePath(session.me?.user))
const appbarItems = computed(() =>
  APPBAR_KEYS
    .map(key => USER_NAV.find(e => e.key === key))
    .filter((e): e is NonNullable<typeof e> => Boolean(e))
    .map(e => ({
      ...e,
      to: e.key === 'profile' ? profileTo.value : e.to,
    })),
)

const role = computed(() => roleBadge(session.isAdmin))

// RUTHENIUM_V1 D8/V93:头像恒单字素(admin → "A"),单源 lib/initials.ts。
const initials = computed(() => firstGrapheme(session.displayName))

// OPAL_V1 D8(第四十三次业主后令⑧):头像底色 = 显示名稳定派生色 —— 同一个人
// 每次看到同一个底色;哨兵/空名(deriveColorOf → null)回落官方默认 muted 底。
const avatarStyle = computed<CSSProperties | undefined>(() => {
  const c = deriveColorOf(session.displayName)
  if (!c) return undefined
  return {
    '--av-bg': c.light,
    '--av-fg': c.onLight,
    '--av-bg-dark': c.dark,
    '--av-fg-dark': c.onDark,
  }
})

async function logout() {
  const ok = await ask({
    title: t('auth.logoutConfirmTitle'),
    body: t('auth.logoutConfirmBody'),
    confirmText: t('nav.logout'),
    destructive: true,
  })
  if (!ok) return
  await authApi.logout()
  session.reset()
  // HORIZON_V1 D7(文案规范化):成功吐司 = {动作}{结果},success 变体
  notifySuccess('auth.logoutSuccess')
  void router.push({ path: '/login' })
}
</script>

<template>
  <DropdownMenu>
    <DropdownMenuTrigger as-child>
      <Button
        variant="ghost"
        size="icon"
        class="rounded-full"
        data-testid="appbar-user"
        :aria-label="session.displayName || t('nav.profile')"
      >
        <!-- OBSIDIAN D2(业主要求⑦):原为 `class="size-8 rounded-lg"` +
             Fallback `rounded-lg`。官方 Avatar 的 cva base 含
             `after:rounded-full`(圆形发丝描边伪元素,见 ui/avatar/index.ts),
             而 `after:` 属另一 twMerge 组 ⇒ `rounded-lg` 只能改方框、改不掉描边环,
             实测计算值 box=10px / after 环=全圆 → 「光晕不是圆的」根因。
             回到官方圆形即自洽。 -->
        <Avatar class="size-8">
          <AvatarFallback
            class="font-medium"
            :class="{ 'avatar-tone': !!avatarStyle }"
            :style="avatarStyle"
          >
            {{ initials }}
          </AvatarFallback>
        </Avatar>
      </Button>
    </DropdownMenuTrigger>
    <DropdownMenuContent
      class="min-w-56"
      side="bottom"
      align="end"
      :side-offset="8"
    >
      <DropdownMenuLabel class="p-0 font-normal">
        <div class="flex items-center gap-2 px-1 py-1.5 text-left text-sm">
          <!-- CLARITY D7(要求⑥/D-01):弹层内头像同触发器口径 —— 官方 Avatar cva 的
               `after:rounded-full` 属独立 twMerge 组,`rounded-lg` 只改方框改不掉发丝环,
               实测「光晕不是圆的」即此错配;回到官方圆形即自洽。 -->
          <Avatar class="size-8">
            <AvatarFallback
              class="font-medium"
              :class="{ 'avatar-tone': !!avatarStyle }"
              :style="avatarStyle"
            >
              {{ initials }}
            </AvatarFallback>
          </Avatar>
          <div class="grid flex-1 text-left text-sm leading-tight">
            <span class="truncate font-medium">{{ session.displayName || EMPTY_VALUE }}</span>
            <span class="text-muted-foreground truncate text-xs">{{ session.email }}</span>
          </div>
          <Badge :variant="role.variant" :class="role.class">
            {{ role.label }}
          </Badge>
        </div>
      </DropdownMenuLabel>
      <DropdownMenuSeparator />
      <!-- 15D D10:菜单项来自 USER_NAV 注册表(顺序/路由/图标单源) -->
      <DropdownMenuGroup>
        <DropdownMenuItem
          v-for="item in appbarItems"
          :key="item.key"
          as-child
        >
          <RouterLink :to="item.to">
            <MorphIcon :icon="item.icon" reducedMotion="user" />
            {{ t(item.labelKey) }}
          </RouterLink>
        </DropdownMenuItem>
      </DropdownMenuGroup>
      <DropdownMenuSeparator />
      <DropdownMenuItem
        variant="destructive"
        @click="logout"
      >
        <MorphIcon :icon="LogOut" reducedMotion="user" />
        {{ t('nav.logout') }}
      </DropdownMenuItem>
    </DropdownMenuContent>
  </DropdownMenu>
</template>

<style scoped>
/* OPAL_V1 D8:头像底色双档 —— 行内 CSS 变量驱动,类只在不空名时挂上;
 * 空名/哨兵无 avatarStyle ⇒ 无此类 ⇒ 回官方 `bg-muted text-muted-foreground` 默认。
 * `:global(.dark)` 逃逸作用域:暗档变量同文件内联设置,亮/暗同像(dark===light)。 */
.avatar-tone {
  background-color: var(--av-bg);
  color: var(--av-fg);
}
:global(.dark) .avatar-tone {
  background-color: var(--av-bg-dark);
  color: var(--av-fg-dark);
}
</style>
