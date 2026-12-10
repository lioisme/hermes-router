<script setup lang="ts">
/**
 * WO-162 令⑤:非控制台壳公共页脚(唯一消费面 = `AuthShell`)。
 *
 * 内容全部来自公共配置 `footer`(管理台「品牌」分区可配):一句话简介 / 链接组 /
 * 法务行;署名行沿用 TOPAZ_V1 D15 契约(项目标志 + 恒定项目名,与可变 brand_name 解耦)。
 * `footer.enabled = false` ⇒ 整块不渲染(匿名面零空壳)。
 */
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import { t } from '@/locales'
import { APP_LOGO_URL } from '@/lib/brandIcons'
import { PROJECT_NAME } from '@/lib/project'
import { usePublicConfigStore } from '@/stores/public-config'

const config = usePublicConfigStore()
const footer = computed(() => config.footer ?? { enabled: false, tagline: '', links: [], legal: '' })
const brand = computed(() => config.publicConfig.brand_name || PROJECT_NAME)
// WO-164 令⑦:法务页启用才出现入口;未启用 = 零链接(页脚不留死链)
const legalLinks = computed(() => {
  const out: { to: string, label: string }[] = []
  if (config.publicConfig.legal_privacy_enabled)
    out.push({ to: '/privacy', label: t('legal.privacyTitle') })
  if (config.publicConfig.legal_terms_enabled)
    out.push({ to: '/terms', label: t('legal.termsTitle') })
  return out
})
const hasContent = computed(() =>
  footer.value.enabled
  && (footer.value.tagline.trim() !== ''
    || footer.value.legal.trim() !== ''
    || footer.value.links.length > 0
    || legalLinks.value.length > 0),
)
const year = new Date().getFullYear()

function external(url: string): boolean {
  return /^https?:\/\//i.test(url)
}
</script>

<template>
  <footer
    v-if="footer.enabled"
    :class="hasContent
      ? 'relative z-10 border-t border-border/60 pb-[env(safe-area-inset-bottom)]'
      : 'relative z-10 px-6 pt-4 pb-[calc(1rem+env(safe-area-inset-bottom))] text-center text-xs text-muted-foreground'"
    data-testid="public-footer"
  >
    <!-- 出厂/未配置态:与旧内联页脚逐像素一致(视觉基线零漂移) -->
    <div
      v-if="!hasContent"
      class="flex items-center justify-center gap-4"
    >
      <span class="inline-flex items-center gap-1.5">
        <img
          :src="APP_LOGO_URL"
          alt=""
          data-app-logo
          class="size-4"
        >
        {{ t('common.copyright', { year, brand: PROJECT_NAME }) }}
      </span>
    </div>
    <div
      v-else
      class="mx-auto flex w-full max-w-6xl flex-col gap-8 px-6 py-8"
    >
      <div class="grid gap-8 sm:grid-cols-2 lg:grid-cols-[minmax(0,1.6fr)_repeat(auto-fit,minmax(9rem,1fr))]">
        <div class="flex flex-col gap-2">
          <div class="flex items-center gap-2">
            <img
              :src="APP_LOGO_URL"
              alt=""
              data-app-logo
              class="size-5"
            >
            <span class="text-sm font-semibold">{{ brand }}</span>
          </div>
          <p
            v-if="footer.tagline"
            class="max-w-md text-sm leading-relaxed text-muted-foreground"
          >
            {{ footer.tagline }}
          </p>
          <!-- WO-164 令⑦:项目标识/版权/法务并入主区块,不再用分割线切成两段 -->
          <span class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
            <img
              :src="APP_LOGO_URL"
              alt=""
              data-app-logo
              class="size-4"
            >
            {{ t('common.copyright', { year, brand: PROJECT_NAME }) }}
          </span>
          <span
            v-if="footer.legal"
            class="text-xs text-muted-foreground"
          >{{ footer.legal }}</span>
        </div>
        <nav
          v-for="group in footer.links"
          :key="group.title"
          :aria-label="group.title"
          class="flex flex-col gap-2"
        >
          <span class="text-sm font-medium">{{ group.title }}</span>
          <ul class="flex flex-col gap-1.5">
            <li
              v-for="link in group.links"
              :key="`${group.title}-${link.url}`"
            >
              <a
                :href="link.url"
                :target="external(link.url) ? '_blank' : undefined"
                :rel="external(link.url) ? 'noopener noreferrer' : undefined"
                class="text-sm text-muted-foreground transition-colors hover:text-foreground"
              >
                {{ link.label }}
              </a>
            </li>
          </ul>
        </nav>
        <nav
          v-if="legalLinks.length"
          class="flex flex-col gap-2"
          :aria-label="t('legal.pageTitle')"
        >
          <span class="text-sm font-medium">{{ t('legal.pageTitle') }}</span>
          <ul class="flex flex-col gap-1.5">
            <li
              v-for="link in legalLinks"
              :key="link.to"
            >
              <RouterLink
                :to="link.to"
                class="text-sm text-muted-foreground transition-colors hover:text-foreground"
              >
                {{ link.label }}
              </RouterLink>
            </li>
          </ul>
        </nav>
      </div>
    </div>
  </footer>
</template>
