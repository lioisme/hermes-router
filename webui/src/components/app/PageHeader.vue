<script setup lang="ts">
import { ArrowLeft } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { t } from '@/locales'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'

/**
 * SPECTRUM_V1 D5(V-D5-1):刷新分相一次性闩锁 —— `loading` 曾变 false(首载完成)
 * 后再翻 true 永不再替换标题骨架(标题本就是静态串,翻页/筛选/刷新闪烁全消除)。
 *
 * **UNQUADUNIUM_V1 令⑥(统一标准)**:标题骨架只用于「标题本身来自异步数据的身份页」
 * (用户资料/凭据详情/模型详情与编辑/邮件模板编辑)。静态路由标题(如「账单」「用量」)
 * **一律硬渲染** —— 文案在挂载时已知,骨架只会制造首屏闪烁与版面位移(全站已按此改)。
 * 刷新反馈由内容区 LoadingOverlay 承担(ATLAS D3 分相范式)。
 */
const props = defineProps<{
  title: string
  subtitle?: string
  loading?: boolean
  /**
   * ACTINIUM_V1 D7(第八十八次业主令④「同一个界面只允许有一个返回按钮」):
   * 返回入口**唯一声明位**。两种形态互斥:
   *  * `backTo` = 跨页返回(`RouterLink`);
   *  * `onBack` = 页内状态回退(按钮;如「新建配置态 → 驱动选择态」)。
   * 同时给出即视为调用方违约 —— 开发态直接抛错(结构上禁止同屏两枚返回)。
   */
  backTo?: string
  onBack?: () => void
  /**
   * IRIDIUM D9:返回钮文案可定制(缺省 = 通用「返回」)。
   * 存在理由:调用方曾写 `:back-label="…"` 而本件**从无此 prop** ⇒ 该文案静默丢失
   * (与 LUMEN 期 `CardDescription` 漏 import 同一盲区:模板内 prop 名 vue-tsc 零覆盖)。
   * 与其删掉这枚「返回第三方平台」的语境文案,不如把它接上。
   */
  backLabel?: string
}>()

if (props.backTo && props.onBack) {
  throw new Error('[PageHeader] backTo 与 onBack 互斥:同一界面只允许一个返回入口(ACTINIUM D7)')
}

const everLoaded = ref(!props.loading)
watch(() => props.loading, (v) => {
  if (!v) everLoaded.value = true
})
const showSkeleton = computed(() => props.loading === true && !everLoaded.value)
</script>

<template>
  <div class="flex flex-col gap-1.5">
    <div v-if="backTo || onBack" class="mb-1">
      <Button v-if="onBack" variant="ghost" size="sm" data-testid="page-back" @click="onBack">
        <MorphIcon :icon="ArrowLeft" reducedMotion="user" data-icon="inline-start" />
        {{ backLabel ?? t('common.back') }}
      </Button>
      <Button v-else variant="ghost" size="sm" as-child data-testid="page-back">
        <RouterLink :to="backTo!">
          <MorphIcon :icon="ArrowLeft" reducedMotion="user" data-icon="inline-start" />
          {{ backLabel ?? t('common.back') }}
        </RouterLink>
      </Button>
    </div>
    <template v-if="showSkeleton">
      <Skeleton class="h-8 w-48" />
      <Skeleton class="h-5 w-72" />
    </template>
    <template v-else>
      <!-- XENON_V1 D12/V260:页题位可挂身份图标(「凡呈现厂商身份处必挂 DriverIcon、
           凡呈现模型身份处必挂 ModelIcon」)—— 模型/厂商详情页的题名本身就是身份,
           图标与题名同列即该律的落点。缺省无 slot 内容 = 零像素差(既有页零改动)。 -->
      <h1 class="flex items-center gap-2 text-2xl font-semibold tracking-tight">
        <slot name="icon" />
        <span class="min-w-0 wrap-break-word">{{ title }}</span>
      </h1>
      <p v-if="subtitle" class="wrap-break-word text-sm text-muted-foreground">
        {{ subtitle }}
      </p>
      <!-- COPERNICIUM S02(G1-T1,令⑥):页头元数据位(驱动标签徽标等属性词)。
           缺省无 slot 内容 = 零像素差(沿 #icon 同一扩展范式)。 -->
      <div v-if="$slots.meta" class="flex flex-wrap items-center gap-1">
        <slot name="meta" />
      </div>
    </template>
    <div v-if="$slots.actions" class="mt-2 flex flex-wrap items-center gap-2">
      <slot name="actions" />
    </div>
  </div>
</template>
