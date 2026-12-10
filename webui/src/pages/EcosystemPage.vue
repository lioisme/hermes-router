<script setup lang="ts">
/**
 * 生态图鉴(XENON_V1 D8,第四十次业主后令④;SILICON_V1 D6a 正名):
 * 正名理由 = 池含 `Provider`/`Model`/`Application` **三类**(355 个 AI 项目),
 * 名之「模型厂商」以偏概全,且与归因维 `model_vendor` 同词不同指(TERMS §18 一名一义)。
 * 路由 `/ecosystem`(旧 `/model-vendors` 留 redirect)。
 * 「基于 lobehub 素材,全面拉取并利用全部图标、颜色、信息 —— 而不是用到哪些才拉取」。
 *
 * 呈现契约:
 *  * **全池可枚举**(355 个 AI 项目,V255):不加「已归因才显示」之类的裁剪;搜索 + 分类
 *    三档筛选只是视图收窄,数据面恒全量;
 *  * **零二次加工**(V253,业主令⑤;CERIUM_V1 D15/令⑰改判 mono 档):图标/字标/
 *    徽记一律**原素材**直接引用,无底衬、无卡片化包边、无染色覆写 —— color 档素材
 *    自带配色禁再上色,mono 档**恒随主题前景**(currentColor;品牌主色染色退役,
 *    与流动墙同规则);
 *  * **零解释性文本**(V250,业主令⑨):卡面不写「这是什么/怎么读」,只列事实
 *    (权威名 / 分类 / 官网 / 品牌色 / 型号线色);
 *  * **变体素材懒载**:全量变体 sprite(`vendor-variants.gen.svg`,≈1.1 MB)只在本页
 *    经 `?raw` 内联 ⇒ 首帧文档预算(TH-12)与首屏闭包不受影响;符号名空间
 *    `t:` 字标 / `c:` 中文横标 / `b:` 徽记由产线裁定(V261),有则渲染、无则不渲染。
 */
import { computed, ref } from 'vue'
import AuthShell from '@/components/layout/AuthShell.vue'
import { FilterBar, PageHeader, SearchInput } from '@/lib/components'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import {
  Empty,
  EmptyHeader,
  EmptyTitle,
} from '@/components/ui/empty'
import {
  VENDOR_CATEGORIES,
  filterVendorCatalog,
  officialHost,
  ecosystemCatalog,
  type VendorCategory,
} from '@/lib/domain/ecosystemCatalog'
import { lang, t, type MessageKey } from '@/locales'
// 变体全量轨(仅本页消费 ⇒ 路由级 chunk;首帧零成本)
import variantSpriteRaw from '@/assets/vendor-variants.gen.svg?raw'

const all = ecosystemCatalog()
const query = ref('')
const category = ref<VendorCategory | ''>('')

const filtered = computed(() => filterVendorCatalog(all, query.value, category.value))

/** 分类 → 界面词键(上游闭集三值;未登记值原样透传) */
const CATEGORY_KEY: Record<string, MessageKey> = {
  Provider: 'ecosystem.categoryProvider',
  Model: 'ecosystem.categoryModel',
  Application: 'ecosystem.categoryApplication',
}

/** 字标轨:zh 语种优先中文横标(上游 `-text-cn`),其余语种走通用字标 */
function wordmarkOf(e: (typeof all)[number]): string | null {
  return lang.value === 'zh' ? (e.cnWordmark ?? e.wordmark) : e.wordmark
}

/** **YTTERBIUM_V1 D1(业主令①,2026-10-14)改判**:图标轨**彩色优先** ——
 *  上游有彩色素材的键(color 档)直引主干 `#{key}`,保品牌原色;仅单色键
 *  (mono 档)自身即 currentColor(亮档黑 / 暗档白)。旧 THULIUM_V1 D10(令⑥
 *  「徽标统一白色和黑色」)的 mono 平行符号引用链路随令① 整体退役 ——
 *  「本身是彩色的就用彩色,只有单色才随主题」。
 *  「事实色值」行(数据展示,非徽标)保留(裁决 R-67-4 语义不变)。 */
</script>

<template>
  <!-- COBALT_V1 D18:图鉴 = 公共领域界面(与关于页同族)⇒ 自渲公共壳;
       路由已提升为顶层公共域,不再寄居 AppShell(控制台路由树)。 -->
  <AuthShell wide brand-to="/">
    <div class="flex flex-col gap-6">
    <PageHeader :title="t('ecosystem.title')" />

    <!-- 变体全量轨内联(同文档 `<use>` 恒活;根零几何收口由产线写入)。
         `v-html` 在此为**编译期常量**:内容 = `scripts/webui_sprite.mjs` 从 lobe 池
         机械合成的 sprite 文件(`?raw` 静态导入 = 构建产物的一部分),零运行期输入、
         零用户可控串 ⇒ XSS 规则的威胁模型不成立,故显式豁免。
         (在册违规:旧 `VendorMarquee`(现 EcosystemMarquee) 同形用法未豁免,`npm run lint` 自 THALLIUM
         D2.2 起恒红 —— 本页与流动墙这次一并清账。) -->
    <!-- eslint-disable vue/no-v-html -->
    <div
      aria-hidden="true"
      style="position:absolute;width:0;height:0;overflow:hidden"
      v-html="variantSpriteRaw"
    />
    <!-- eslint-enable vue/no-v-html -->

    <Card>
      <CardContent class="py-4">
        <!-- MAGNESIUM_V1 D6:工具行 = FilterBar(搜索走 SearchInput 唯一实现;移动档单列满宽) -->
        <FilterBar class="sm:gap-x-4">
          <SearchInput
            v-model="query"
            :placeholder="t('ecosystem.search')"
            testid="vendor-catalog-search"
          />
          <ToggleGroup
            type="single"
            size="sm"
            class="gap-1"
            :model-value="category"
            @update:model-value="(v) => { category = (v ?? '') as VendorCategory | '' }"
          >
            <ToggleGroupItem
              value=""
              class="px-2.5 py-1 text-xs"
              data-testid="vendor-catalog-cat-all"
            >
              {{ t('ecosystem.categoryAll') }}
            </ToggleGroupItem>
            <ToggleGroupItem
              v-for="c in VENDOR_CATEGORIES"
              :key="c"
              :value="c"
              class="px-2.5 py-1 text-xs"
              :data-testid="`vendor-catalog-cat-${c}`"
            >
              {{ t(CATEGORY_KEY[c]!) }}
            </ToggleGroupItem>
          </ToggleGroup>
          <Badge variant="secondary" class="tabular-nums" data-testid="vendor-catalog-count">
            {{ filtered.length }}
          </Badge>
        </FilterBar>
      </CardContent>
    </Card>

    <!-- URANIUM D1(令①):空态入卡 -->
    <Card v-if="filtered.length === 0" data-testid="vendor-catalog-empty">
      <CardContent class="py-12">
        <Empty>
          <EmptyHeader>
            <EmptyTitle>{{ t('ecosystem.empty') }}</EmptyTitle>
          </EmptyHeader>
        </Empty>
      </CardContent>
    </Card>

    <div
      v-else
      class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
      data-testid="vendor-catalog"
    >
      <Card
        v-for="e in filtered"
        :key="e.key"
        size="sm"
        class="vendor-card gap-3"
        :data-vendor-key="e.key"
      >
        <CardHeader>
          <CardTitle class="flex min-w-0 items-center gap-2 text-sm">
            <!-- THULIUM_V1 D10(令⑥):零 style 染色入口(tintOf 死函数同批删除) -->
            <span
              class="flex size-7 shrink-0 items-center justify-center"
            >
              <svg class="size-full" data-brand-asset :data-vendor-icon="e.key">
                <use :href="`#${e.key}`" />
              </svg>
            </span>
            <span class="min-w-0 flex-1 truncate">{{ e.title }}</span>
            <Badge
              v-if="e.category"
              variant="outline"
              class="shrink-0 font-mono text-2xs"
            >
              {{ e.category in CATEGORY_KEY ? t(CATEGORY_KEY[e.category]!) : e.category }}
            </Badge>
          </CardTitle>
        </CardHeader>
        <CardContent class="flex flex-col gap-2">
          <!-- 字标 / 徽记变体(原素材直出;有则渲染,无则整块不渲染 = 禁占位) -->
          <div
            v-if="wordmarkOf(e) || e.emblem"
            class="flex h-8 items-center gap-3 overflow-hidden"
          >
            <!-- THULIUM_V1 D10(令⑥):字标轨去品牌色 tint —— 变体 symbol 恒 mono
                 currentColor,裸出即随主题(亮=黑/暗=白);旧 `:style` CSS 染色是
                 mono 资产变彩色的二级入口,随本令移除。 -->
            <svg
              v-if="wordmarkOf(e)"
              class="h-5 w-auto max-w-36"
              data-brand-asset
              :data-vendor-wordmark="e.key"
            >
              <use :href="`#${wordmarkOf(e)}`" />
            </svg>
            <svg
              v-if="e.emblem"
              class="size-5 shrink-0"
              data-brand-asset
              :data-vendor-emblem="e.key"
            >
              <use :href="`#${e.emblem}`" />
            </svg>
          </div>
          <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-2xs text-muted-foreground">
            <!-- 品牌主色(事实直出;无 = 不渲染该行) -->
            <span v-if="e.color" class="inline-flex items-center gap-1" data-vendor-color>
              <i class="size-2.5 rounded-full border" :style="{ background: e.color }" aria-hidden="true" />
              <span class="font-mono">{{ e.color }}</span>
            </span>
            <!-- 型号线色(上游纯色值;多数品牌为渐变 ⇒ 已排除,见产线注) -->
            <span
              v-for="lc in e.lineColors"
              :key="lc.name"
              class="inline-flex items-center gap-1"
            >
              <i class="size-2.5 rounded-full border" :style="{ background: lc.color }" aria-hidden="true" />
              <span class="font-mono">{{ lc.name }}</span>
            </span>
            <a
              v-if="officialHost(e.officialUrl)"
              :href="e.officialUrl!"
              target="_blank"
              rel="noopener noreferrer"
              class="truncate underline-offset-2 hover:underline"
              :data-vendor-site="e.key"
            >
              {{ officialHost(e.officialUrl) }}
            </a>
          </div>
        </CardContent>
      </Card>
    </div>
    </div>
  </AuthShell>
</template>

<style scoped>
/*
 * 355 卡同屏:离屏卡跳过渲染/绘制(`content-visibility: auto`),滚入即还原;
 * `contain-intrinsic-size: auto <估高>` 让滚动条长度先有合理估值(渲染后自动记忆
 * 实测尺寸)。零 JS、零虚拟列表 —— 355 规模不值得引依赖。
 */
.vendor-card {
  content-visibility: auto;
  contain-intrinsic-size: auto 168px;
}
</style>
