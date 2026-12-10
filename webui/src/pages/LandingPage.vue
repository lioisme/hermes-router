<script setup lang="ts">
import { ArrowRight, CreditCard, KeyRound, LogIn, Network, PieChart } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed } from 'vue'
import AuthShell from '@/components/layout/AuthShell.vue'
import { CopyableValue } from '@/lib/components'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { useBrandStore } from '@/stores/brand'
import { usePublicConfigStore } from '@/stores/public-config'
import { useSessionStore } from '@/stores/session'
import { t } from '@/locales'
import { protocolLabel } from '@/lib/domain/protocolLabels'
import { APP_LOGO_URL } from '@/lib/brandIcons'

// OPAL_V1 D4(第四十三次业主后令④):公开门户首页 —— `/` 直渲,独立壳
// (复用 AuthShell 骨架,无侧栏)。内容 = 品牌段 + 功能亮点卡 + 推理入口面
// 自证 + CTA + 页脚(关于页链接 + 版权)。品牌段零字面量(V22):
// brand_name/brand_color 只来自 store,取不到不渲染品牌段。
const brand = useBrandStore()
const config = usePublicConfigStore()
const session = useSessionStore()

/** 已登录访问 `/`:恒门户,CTA 换成「进入控制台」(→ /usage) */
const authed = computed(() => session.isAuthed)
/** 推理入口面自证清单 = `/api/v1/public/config.ingress[]`(后端 INGRESS_LEGS 单源) */
const ingressLegs = computed(() => config.ingressLegs)
/** 站内(密码)注册开关 —— 关态 CTA 只留登录(与登录页同口径) */
const registrationOpen = computed(() => config.registrationEnabled)
/** 品牌就绪判据:名非空才渲染品牌段(零字面量兜底;名可能为 null = 未就绪) */
const brandReady = computed(() => (brand.brandName ?? '').length > 0)

// 功能亮点卡:用户价值语言,零机制旁白(禁 JWT/AES/信号量等实现词)。
// 键名进 i18n 五语;图标为 lucide 具名 + MorphIcon 渲染(全站图标范式)。
const FEATURES = [
  { icon: Network, titleKey: 'landing.featureGatewayTitle' },
  { icon: PieChart, titleKey: 'landing.featureAnalyticsTitle' },
  { icon: KeyRound, titleKey: 'landing.featureKeysTitle' },
  { icon: CreditCard, titleKey: 'landing.featureBillingTitle' },
] as const
</script>

<template>
  <AuthShell
    wide
    brand-to="/"
  >
    <div class="flex flex-col gap-12 py-4">
      <!-- ── 品牌段(hero):brand_name / brand_color 零字面量(V22) ────────── -->
      <section
        v-if="brandReady"
        class="flex flex-col items-center gap-4 text-center"
      >
        <img
          :src="APP_LOGO_URL"
          alt=""
          data-app-logo
          class="size-14"
        >
        <!-- IRIDIUM D5:强调色 = 品牌覆写位(bg-primary 即 var(--brand),CSS 出厂色兜底) -->
        <h1 class="text-4xl font-bold tracking-tight text-foreground">
          {{ brand.brandName }}
        </h1>
        <p class="max-w-xl text-muted-foreground">
          {{ t('landing.heroTagline') }}
        </p>
        <div class="flex items-center gap-3 pt-2">
          <template v-if="!authed">
            <RouterLink :to="{ path: '/login', query: { next: '/usage' } }">
              <Button>
                <MorphIcon :icon="LogIn" reducedMotion="user" class="size-4" />
                {{ t('landing.ctaLogin') }}
              </Button>
            </RouterLink>
            <RouterLink
              v-if="registrationOpen"
              :to="{ path: '/register' }"
            >
              <Button variant="outline">
                {{ t('landing.ctaRegister') }}
              </Button>
            </RouterLink>
          </template>
          <template v-else>
            <!-- 已登录:恒门户 + 「进入控制台」(判据 e2e j31 第三态) -->
            <RouterLink :to="{ path: '/usage' }">
              <Button>
                {{ t('landing.ctaConsole') }}
                <MorphIcon :icon="ArrowRight" reducedMotion="user" class="size-4" />
              </Button>
            </RouterLink>
          </template>
        </div>
      </section>

      <!-- ── 功能亮点卡(i18n 五语,零机制旁白) ──────────────────────────── -->
      <section
        v-if="brandReady"
        data-testid="landing-features"
        :aria-label="t('a11y.landingFeatures')"
        class="grid grid-cols-1 gap-4 sm:grid-cols-2"
      >
        <Card
          v-for="f in FEATURES"
          :key="f.titleKey"
          class="border-border/60 bg-card"
        >
          <CardHeader class="flex-row items-center gap-3">
            <MorphIcon
              :icon="f.icon"
              reducedMotion="user"
              class="size-5 text-muted-foreground"
            />
            <CardTitle>
              {{ t(f.titleKey) }}
            </CardTitle>
          </CardHeader>
        </Card>
      </section>

      <!-- ── 推理入口面自证(`/api/v1/public/config.ingress[]`;空 = 后端未升级 ⇒ 缺位) ── -->
      <section
        v-if="brandReady && ingressLegs.length > 0"
        data-testid="landing-ingress"
        :aria-label="t('a11y.landingIngress')"
        class="flex flex-col gap-3"
      >
        <h2 class="text-lg font-semibold text-foreground">
          {{ t('landing.ingressTitle') }}
        </h2>
        <Card class="border-border/60 bg-card">
          <CardContent class="flex flex-col gap-2 py-4">
            <!-- STRONTIUM_V1 D14(业主令⑪):接入地址板块改**代码块组件**呈现 ——
                 每条 leg = 协议名(键名)+ 路径值进 CopyableValue(stacked:键名抬上、
                 值轨代码块 + 组内复制钮,V106/V107 单复制点;V124 CodeText 正形由
                 CopyableValue 值轨承担)。纯文本 span 呈现退役。 -->
            <CopyableValue
              v-for="leg in ingressLegs"
              :key="leg.path"
              layout="stacked"
              :value="leg.path"
              :label="leg.protocol ? protocolLabel(leg.protocol) : t('landing.ingressImage')"
              :copy-label-key="'landing.ingressCopy'"
              data-testid="landing-ingress-leg"
            />
          </CardContent>
        </Card>
      </section>
    </div>

    <!-- PROMETHIUM_V1 D6(业主第五十五次令⑩):番外入口唯一位 = Appbar 按钮
         (AppTopBar 单源);门户页脚内链退役。 -->
  </AuthShell>
</template>
