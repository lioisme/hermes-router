<script setup lang="ts">
import ConfirmHost from '@/components/app/ConfirmHost.vue'
import AnnouncementPopupHost from '@/components/layout/AnnouncementPopupHost.vue'
import { TooltipProvider } from '@/components/ui/tooltip'
import { Toaster } from '@/components/ui/sonner'
import { applyFavicon } from '@/lib/favicon'
import { TOOLTIP_DELAY_MS, TOOLTIP_SKIP_DELAY_MS } from '@/lib/float'
import { usePublicConfigStore } from '@/stores/public-config'
import { LoadingOverlay } from '@/lib/components'
import { useRouter } from 'vue-router'
import { ref, watchEffect } from 'vue'
import { notifyError } from '@/lib/notify'

// MOSCOVIUM_V1 D10(令⑤):应用壳骨架 —— 冷启动首跳(守卫等待会话/公共配置单飞)
// 期间 RouterView 为空 ⇒ 旧形是**空白帧**;骨架浮层消灭它(isReady 即撤,零布局位移)。
const booted = ref(false)
useRouter().isReady().then(() => {
  booted.value = true
}).catch((error: unknown) => {
  booted.value = true
  notifyError(error)
})

// STRONTIUM_V1 D14(V372):网站图标运行时覆写 —— 快照迟到即随动;
// 空串/未升级后端 = 出厂图标(applyFavicon 内回落 /favicon.ico)。
const publicConfig = usePublicConfigStore()
watchEffect(() => applyFavicon(publicConfig.siteAvatarUrl))
</script>

<template>
  <!-- OBSIDIAN_V2 D9(要求⑪):全站唯一浮层宿主。此前 7 个 Provider 分散在侧栏与各
       单元格件里、延迟值 0/80/150 并存 ⇒ skipDelay 逐格失效 = 「一闪而过」的成因。
       业务面一律经 AppTooltip,不再自带 Provider(断言 OV2-01)。 -->
  <TooltipProvider
    :delay-duration="TOOLTIP_DELAY_MS"
    :skip-delay-duration="TOOLTIP_SKIP_DELAY_MS"
  >
    <RouterView />
    <LoadingOverlay :active="!booted" />
    <Toaster position="top-center" />
    <ConfirmHost />
    <!-- 令②(第一百一十九次):公告主动弹窗唯一宿主(展示不置已读) -->
    <AnnouncementPopupHost />
  </TooltipProvider>
  <!-- NEXUS_V1 D10:CommandPalette / Appbar 搜索整链退役(业主要求⑩) -->
</template>
