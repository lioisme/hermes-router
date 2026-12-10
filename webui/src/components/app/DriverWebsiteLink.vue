<script setup lang="ts">
/**
 * UNBIQUADIUM_V1 D5(WO-122 令④):一键跳官网创建凭证(用户提交面 /
 * 管理凭证面板同构复用位)。href 单源 = 实例**生效**官网(解析住后端:
 * 实例 config.website > 驱动 manifest 内置,实例 DTO `website` 下发;
 * COPERNICIUM 管理端覆写注册表已随本令退役)。
 * S06(G7-T4,令⑰ Q-S06-1):呈现词面对齐业主引用词「前往获取凭证」。
 */
import { ExternalLink } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed } from 'vue'
import { buttonVariants } from '@/components/ui/button'
import { t } from '@/locales'

const props = defineProps<{ website?: string | null }>()

const url = computed(() => props.website?.trim() ?? '')
</script>

<template>
  <a
    v-if="url"
    :href="url"
    target="_blank"
    rel="noopener noreferrer"
    :class="buttonVariants({ variant: 'outline', size: 'sm' })"
    data-testid="driver-website-link"
  >
    {{ t('provider.visitOfficialSite') }}
    <MorphIcon :icon="ExternalLink" reducedMotion="user" class="size-3.5" />
  </a>
</template>
