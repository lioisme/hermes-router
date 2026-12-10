<script setup lang="ts">
/**
 * 关于页(NICKEL_V1 D6 / 不变量 V339;业主第四十八次后令⑥:
 * 「关于界面是**项目**的关于界面,不是网站的关于界面」)。
 *
 * **UNTRISEPTIUM_V1 令⑫改判**(署名 MIT 单源/署名链接/正文满幅)继续成立;
 * **UNHEXTRIUM_V1 W1(令①)再改判**:回归标准 shields 静态徽标(<img>,品牌色底 +
 * 白/黑 logo),URL 单源 `lib/domain/badges.ts`;逐枚探活门禁 `badges_live.mjs`。
 * 静态徽标不依赖 GitHub API —— 当前仓库匿名 404,动态 stars/actions 必坏。
 *
 * 项目段事实(名 / 版本 / 仓库 / 许可)出自 `lib/project.ts` 单源(版本 = 构建期
 * 从仓根 `Cargo.toml` 注入;`project_version.mjs --check` 三方对账)。
 */
import AuthShell from '@/components/layout/AuthShell.vue'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { t } from '@/locales'
import { buildBadges, shieldUrl } from '@/lib/domain/badges'
import { APP_LOGO_URL } from '@/lib/brandIcons'
import { CREDITS } from '@/lib/domain/credits'
import { PROJECT_HOMEPAGE, PROJECT_LICENSE, PROJECT_NAME, PROJECT_REPO_URL, PROJECT_VERSION } from '@/lib/project'

/** 业主 GitHub 主页(令⑫ 署名链接;主机自豁免单源派生,N5 零字面量) */
const AUTHOR_GITHUB_URL = `${new URL(PROJECT_REPO_URL).origin}/lioisme`

const badges = buildBadges({
  version: PROJECT_VERSION,
  license: PROJECT_LICENSE,
  repoUrl: PROJECT_REPO_URL,
})
const creditBadge = new Map(badges.credits.map(b => [b.id, b]))

/**
 * 能力概览(项目级事实;文案五语,零机制旁白)。
 * 键**逐字写全**(禁模板拼接式的「前缀 + 变量」拼键):动态拼键既是拼键域门禁的登记面,
 * 又会让词典零孤儿键判据(V82)看不到消费方 —— 两枚门禁都会红(本批实踩)。
 */
const CAPABILITIES = [
  { titleKey: 'about.cap1Title', bodyKey: 'about.cap1Body' },
  { titleKey: 'about.cap2Title', bodyKey: 'about.cap2Body' },
  { titleKey: 'about.cap3Title', bodyKey: 'about.cap3Body' },
  { titleKey: 'about.cap4Title', bodyKey: 'about.cap4Body' },
] as const
</script>

<template>
  <AuthShell
    wide
    brand-to="/"
  >
    <div class="flex flex-col gap-10 py-4">
      <!-- ── 项目段:名 + 一句话定位 + 版本/仓库/许可三件事实(shields.io 官方徽标) ── -->
      <section class="flex flex-col items-center gap-3 text-center">
        <img
          :src="APP_LOGO_URL"
          alt=""
          data-app-logo
          class="size-12"
        >
        <h1 class="text-3xl font-bold tracking-tight text-foreground">
          {{ PROJECT_NAME }}
        </h1>
        <p class="text-muted-foreground">
          {{ t('about.tagline') }}
        </p>
        <div class="flex flex-wrap items-center justify-center gap-2 text-sm">
          <!-- UNHEXTRIUM W1(令①):标准 shields 静态徽标(URL 单源 lib/domain/badges.ts) -->
          <template
            v-for="b in badges.project"
            :key="b.id"
          >
            <a
              v-if="b.href"
              :href="b.href"
              target="_blank"
              rel="noopener"
            >
              <img
                :src="shieldUrl(b)"
                :alt="`${b.label}: ${b.message}`"
                :data-testid="b.testid"
                class="h-5 w-auto"
                loading="lazy"
              >
            </a>
            <img
              v-else
              :src="shieldUrl(b)"
              :alt="`${b.label}: ${b.message}`"
              :data-testid="b.testid"
              class="h-5 w-auto"
              loading="lazy"
            >
          </template>
        </div>
      </section>

      <!-- ── 项目简介(URANIUM D1 令①入卡;正文满幅 = 令⑫ 去右侧空白) ────────────────────────── -->
      <Card :aria-label="t('a11y.aboutIntro')">
        <CardContent class="flex flex-col gap-2">
          <h2 class="text-lg font-semibold text-foreground">
            {{ t('about.introTitle') }}
          </h2>
          <p class="leading-relaxed text-muted-foreground">
            {{ t('about.intro', { name: PROJECT_NAME }) }}
          </p>
        </CardContent>
      </Card>

      <!-- ── 能力概览(项目级;标题 + 一句话) ───────────────────────── -->
      <section
        :aria-label="t('a11y.aboutCapabilities')"
        class="flex flex-col gap-3"
      >
        <h2 class="text-lg font-semibold text-foreground">
          {{ t('about.capabilityTitle') }}
        </h2>
        <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
          <Card
            v-for="c in CAPABILITIES"
            :key="c.titleKey"
            class="border-border/60 bg-card"
          >
            <CardHeader>
              <CardTitle>
                {{ t(c.titleKey) }}
              </CardTitle>
            </CardHeader>
            <CardContent>
              <CardDescription class="leading-relaxed">
                {{ t(c.bodyKey) }}
              </CardDescription>
            </CardContent>
          </Card>
        </div>
      </section>

      <!-- ── 技术栈巡礼(一行一枚生态位;shields.io 徽标;URANIUM D1 令①入卡) ── -->
      <Card :aria-label="t('a11y.aboutStack')">
        <CardContent class="flex flex-col gap-3">
          <h2 class="text-lg font-semibold text-foreground">
            {{ t('about.techTitle') }}
          </h2>
          <div class="flex flex-wrap gap-2">
            <img
              v-for="b in badges.tech"
              :key="b.id"
              :src="shieldUrl(b)"
              :alt="`${b.label}: ${b.message}`"
              class="h-5 w-auto"
              loading="lazy"
            >
          </div>
        </CardContent>
      </Card>

      <!-- ── 开源致谢(事实单源 = lib/credits.ts;AC-12 对账臂;URANIUM D12 testid 锚) ── -->
      <section
        data-testid="about-credits"
        :aria-label="t('a11y.aboutCredits')"
        class="flex flex-col gap-3"
      >
        <h2 class="text-lg font-semibold text-foreground">
          {{ t('about.creditsTitle') }}
        </h2>
        <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
          <Card
            v-for="c in CREDITS"
            :key="c.id"
            class="border-border/60 bg-card"
          >
            <CardHeader class="flex-row items-center gap-3">
              <CardTitle>
                <a
                  :href="c.homepage"
                  target="_blank"
                  rel="noopener"
                  class="hover:underline"
                >
                  {{ c.name }}
                </a>
              </CardTitle>
              <img
                v-if="creditBadge.get(c.id)"
                :src="shieldUrl(creditBadge.get(c.id)!)"
                :alt="`license: ${c.license}`"
                class="h-5 w-auto"
                loading="lazy"
              >
            </CardHeader>
            <CardContent>
              <CardDescription class="text-sm leading-relaxed">
                {{ t(c.purposeKey) }}
              </CardDescription>
            </CardContent>
          </Card>
        </div>
      </section>

      <!-- ── 许可与商标(项目叙事;中性、无隶属声明;URANIUM D1 令①入卡) ── -->
      <Card :aria-label="t('a11y.aboutLegal')">
        <CardContent class="flex flex-col gap-2">
          <h2 class="text-lg font-semibold text-foreground">
            {{ t('about.licenseTitle') }}
          </h2>
          <p class="leading-relaxed text-muted-foreground">
            {{ t('about.licenseBody', { name: PROJECT_NAME, license: PROJECT_LICENSE }) }}
          </p>
          <!-- AGPL-3.0 §13:网络交互用户可获取对应源码 -->
          <p class="leading-relaxed text-muted-foreground">
            <a :href="PROJECT_REPO_URL" target="_blank" rel="noopener" class="font-medium text-foreground hover:underline">
              {{ t('about.sourceOffer') }}
            </a>
          </p>
          <p class="leading-relaxed text-muted-foreground">
            <a :href="PROJECT_HOMEPAGE" target="_blank" rel="noopener" class="font-medium text-foreground hover:underline">
              {{ PROJECT_HOMEPAGE }}
            </a>
          </p>
          <h2 class="mt-2 text-lg font-semibold text-foreground">
            {{ t('about.trademarkTitle') }}
          </h2>
          <p class="leading-relaxed text-muted-foreground">
            {{ t('about.trademarkBody', { name: PROJECT_NAME }) }}
          </p>
          <!-- 署名(令⑩:一句话并入许可卡尾行,不占独立板块/裸块) -->
          <p class="mt-2 border-t pt-3 text-center text-sm text-muted-foreground">
            {{ t('about.madeWith', { heart: '❤️' }) }}
            <a
              :href="AUTHOR_GITHUB_URL"
              target="_blank"
              rel="noopener"
              class="font-medium text-foreground hover:underline"
            >lioisme</a>
          </p>
        </CardContent>
      </Card>
    </div>
  </AuthShell>
</template>
