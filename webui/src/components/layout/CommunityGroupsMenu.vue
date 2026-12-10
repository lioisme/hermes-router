<script setup lang="ts">
/**
 * 第一百一十九次业主令①:顶栏社群群组(QQ / Telegram / 其他社群)。
 * WO-123 令⑪改判:**平铺品牌图标钮**(原「群组」文字下拉退役)——
 * 每个群组一枚图标钮,悬停出名称 tooltip,点击新窗外链。
 * UNBIHEXIUM_V1 D1(令⑦)再改判:图标 = **仅群组 Logo**(外链角标退役);
 * `other` 类无品牌键 = lucide 外链图标兜底(唯一兜底位)。
 *
 * 图标来源(WO-123 令⑪):qq / telegram / linuxdo 走 dashboard-icons 品牌通道
 * (`assets/dashboard-icons/`,lobe 池仅限 AI 生态位,泛型顶替退役)。
 * 清单单源 = 公开配置 `community_groups`(空清单 = 不渲染,零空占位)。
 * 外链恒 `rel="noreferrer noopener"` + `target="_blank"`(管理与公共两壳同构)。
 */
import { computed } from 'vue'
import { ExternalLink as ExternalLinkIcon } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
// 直引单件(不经 lib/components 桶 —— 桶含图表件,入口壳静态引桶会把图表块
// 拉进入口 modulepreload = 首页白付图表库字节;chunk_budget XN-16 判据)
import AppTooltip from '@/components/app/AppTooltip.vue'
import BrandIcon from '@/components/app/BrandIcon.vue'
import { Button } from '@/components/ui/button'
import { t } from '@/locales'
import { usePublicConfigStore } from '@/stores/public-config'

const config = usePublicConfigStore()
const groups = computed(() => config.communityGroups ?? [])

/** 品牌 kind → 图标键(闭集 = 服务端 `community_groups` kind 校验同源);null = 泛型兜底 */
function iconKeyOf(kind: string): string | null {
  if (kind === 'qq') return 'qq'
  if (kind === 'telegram') return 'telegram'
  if (kind === 'linuxdo') return 'linuxdo'
  return null
}
</script>

<template>
  <nav
    v-if="groups.length > 0"
    class="app-groups-menu flex items-center gap-1"
    :aria-label="t('nav.groups')"
  >
    <template v-for="g in groups" :key="`${g.kind}:${g.url}`">
      <AppTooltip :label="g.name">
        <Button variant="ghost" size="icon-sm" as-child>
          <a
            :href="g.url"
            target="_blank"
            rel="noreferrer noopener"
            :aria-label="g.name"
            data-testid="nav-group-link"
          >
            <!-- UNBIOCTIUM_V1 批4 U4-1(令④):Logo size-4(16px)过小 = 业主点名
                 「社交群组的 Logo 太小了,尺寸不正常」→ 升 size-5(20px)。 -->
            <BrandIcon
              v-if="iconKeyOf(g.kind)"
              :icon-key="iconKeyOf(g.kind)"
              :label="g.name"
              size="size-5"
            />
            <!-- UNBIHEXIUM_V1 D1(令⑦):群组钮图标 = **仅群组 Logo** ——
                 BrandIcon 在场时不再并列外链角标(业主点名「跳转图标右下角做一个
                 角标」);外链图标仅作 `other` 无品牌键的兜底。 -->
            <MorphIcon v-else :icon="ExternalLinkIcon" reducedMotion="user" class="size-5" aria-hidden="true" />
          </a>
        </Button>
      </AppTooltip>
    </template>
  </nav>
</template>
