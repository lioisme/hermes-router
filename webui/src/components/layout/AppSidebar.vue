<script setup lang="ts">
import { computed } from 'vue'
import { t } from '@/locales'
import { adminNavOf } from '@/lib/adminNav'
import { userNavOf } from '@/lib/userNav'
import { useUiStore } from '@/stores/ui'
import { useBrandStore } from '@/stores/brand'
import { usePublicConfigStore } from '@/stores/public-config'
import { APP_LOGO_URL } from '@/lib/brandIcons'
import { PROJECT_NAME } from '@/lib/project'
import NavSection, { type NavItem } from '@/components/layout/NavSection.vue'
import { Badge } from '@/components/ui/badge'
import {
  Sidebar,
  SidebarContent,
  useSidebar,
  SidebarFooter,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
} from '@/components/ui/sidebar'

const ui = useUiStore()
const brand = useBrandStore()
const { open: sidebarProviderOpen, isMobile } = useSidebar()

/**
 * FERMIUM_V1 D1(令①):测试腿标识降维 —— EINSTEINIUM EI-05 的整宽「测试环境」
 * 横幅按业主令退役,收编为侧栏品牌名旁 `Beta` 徽标(字面量同 `PROJECT_NAME`
 * 先例:品牌阶段标记不入 i18n,免五语同值触值等值门禁)。后端
 * `/ready` `/health` `/api/v1/public/config` 三处 `deployment_role` 下发不变(机器面)。
 */
const publicConfig = usePublicConfigStore()
const showBetaBadge = computed(() => publicConfig.isStaging || publicConfig.isTestReplica)

/**
 * CAESIUM_V1 D11(业主要求⑪)· 分组法则(权威文本 = `docs/DESIGN.md` 侧栏节):
 * - **工作台** = 我自己花 token 的地方,按使用频次降序;API 密钥是用户自助功能
 *   (签发/改名/删除都在本人域)⇒ 归本组(业主要求⑪原话,撤销 APEX_V1 D5 的
 *   「密钥属业务范畴」裁决 —— 该注释曾是反向口径的载体);
 * - **业务管理** = 装配链序:提供商 → 上游模型 → 平台模型 → 计划 → 全局用量
 *   (NICKEL_V1 D1 起条目集改由注册表直出,本注释只述分组法则);
 * - **通用管理** = 平台自身治理:管理总览 → 用户 → 第三方平台 → 邮件 → 客户端识别 → 系统设置。
 * 图标逐条目唯一(`BoxesIcon`/`BarChart3Icon` 曾各用两次 = 同组内不可辨)。
 * 「个人设置」沉底入口维持退役(设置经 AppbarUser 菜单可达,PORTAL_V3 D11)。
 * RHENIUM_V1(第二十五次后令,V137):三分区平铺为终态,组内禁二级分组标签——
 * TANTALUM D8 的领域子组呈现已整体撤销,领域语义收敛于 ARCHITECTURE §8.11
 * 与 TANTALUM §3.5 映射矩阵(账归账,呈现归呈现)。
 * **NICKEL_V1 D1 改判在册**:TOPAZ_V1 D5/D6「子功能下沉二级页」的**降噪目标保留**
 * (台账类四枚仍不常驻侧栏),但「下沉 = 入口只住他页内链」被业主第四十八次后令①⑦
 * 否决 —— 第三方平台 / 邮件 / 客户端识别三枚**恢复一级入口**,台账类四枚的管理面
 * 一级入口 = 管理总览页(注册表同源)。
 */
// NEODYMIUM_V1(第四十一次业主后令⑦;任务书 §7.2):侧栏序 = 任务域聚类,
// 域内权重 W(角色×频率×落点)降序;仅数组序调整,零分组变更零增删(V137 平铺令不破)。
// 计量账务(用量=默认落点 → 账单 → 钱包)→ 目录与商业(平台模型 → 计划)→
// 接入与开发(密钥 → 调试台)→ 生态发现(排行榜)→ 增长(邀请恒尾)。
// OPAL_V1 D6(第四十三次业主后令⑥):模型厂商图鉴**番外化** —— 非主线不进侧栏,
// 入口 = 门户页脚 + 关于页内链 + (公网开放时)排行榜页链接;路由与 redirect 保留。
// **COBALT_V1 D1(V341)**:条目集改由 `lib/userNav.ts` 注册表直出 —— 与管理域
// (`adminNavOf`)同构,用户域不再有手写数组(CT-01a 臂禁回潮)。
const workspaceItems = computed<NavItem[]>(() =>
  userNavOf({ sidebar: true }).map(e => ({
    title: t(e.labelKey),
    to: e.to,
    icon: e.icon,
    exact: e.exact,
    adminOnly: e.adminOnly,
  })),
)


/**
 * 管理两组 = **管理导航注册表直出**(NICKEL_V1 D1 / V329):条目、图标、文案键、
 * 组归属与序全部来自 `lib/adminNav.ts`,本件零手写管理条目(NK-01b 臂禁硬编码数组回潮)。
 * 台账类子功能(`sidebar: false`)不常驻侧栏,但其管理面一级入口 = 管理总览页
 * (`/console`,注册表同源)⇒ 「无功能仅住他页内链」由两条腿共同保证。
 */
const businessItems = computed<NavItem[]>(() => adminItems('business'))
const generalItems = computed<NavItem[]>(() => adminItems('general'))

function adminItems(group: 'business' | 'general'): NavItem[] {
  return adminNavOf(group, { sidebar: true }).map(e => ({
    title: t(e.labelKey),
    to: `/${e.path}`,
    icon: e.icon,
    adminOnly: true,
  }))
}
</script>

<template>
  <!-- CAESIUM_V1 D14(业主要求⑭;不变量 V42′ **取代** IRIDIUM V47「图标栏为唯一折叠形态」):
       折叠态两档可配 —— 「折叠时显示图标」关 = `offcanvas`(收起即整栏移出视口 = 完全隐藏,
       **缺省档**,业主要求「默认是完全折叠」),开 = `icon`(3rem 图标栏)。
       两档全套早已 vendored(`index.ts:8` 三值 union / `Sidebar.vue:68,81` 平移 /
       `:72,86` 图标轨道),旧形态只是被 `collapsible="icon"` 钉死了一档。
       `inert` = 完全隐藏档的可达性收口:`Sidebar.vue:79` 仅把容器**平移**出屏
       (`md:flex` 仍在)⇒ 其中链接此前可被 Tab 聚焦却看不见(焦点幽灵)。
       移动档不受影响:≤768px 恒走 Sheet。 -->
  <Sidebar
    :collapsible="ui.sidebarIcons ? 'icon' : 'offcanvas'"
    :inert="(!isMobile && !ui.sidebarIcons && !sidebarProviderOpen) || undefined"
  >
    <SidebarHeader>
      <SidebarMenu>
        <SidebarMenuItem>
          <!-- VANADIUM_V1 D1(第二十一次后令①,V111):徽标尺寸档 = **官方 lg 档**。
               业主裁定「侧栏网站图标太小,要 shadcn-vue 组件库的正常尺寸」。
               官方 cva 事实(`ui/sidebar/index.ts`):base `[&_svg]:size-4` 只管 `<svg>`,
               品牌徽标按 V22′「徽标即文件」必须是磁盘 `<img>` ⇒ 尺寸档从不由基元供给,
               必须在本仓唯一声明位声明;`size="lg"`(h-12)的折叠档 `p-0!` 与 base 的
               `group-data-[collapsible=icon]:size-8!` 相乘 ⇒ 图标栏态「32px 芯片」与
               「32px 导航按钮盒」同径同中心,**折叠同心由构造成立**,零 padding 补偿。
               历史:VELUM D6/Q1 曾用「等墨」把徽标压到导航图标那一档并被 j25 钉死,
               本令改判该适用范围(等墨律只作用同功能族图标,不作用品牌身份标识)。
               :tooltip 给图标档一个可访问名(品牌名缺省 = 无提示,零兜底纪律 V22)。 -->
          <SidebarMenuButton
            as-child
            size="lg"
            :tooltip="brand.brandName ?? undefined"
          >
            <RouterLink to="/usage" class="flex items-center gap-2">
              <!-- CHROMA D8(业主要求⑧):徽标 = 磁盘文件经 `<img>` 渲染,失败形态必须
                   是「不渲染」而非实心方块(同 HZ-05 品牌图标范式)。alt="" = 装饰性
                   (相邻品牌名已承载可读身份)。 -->
              <span class="size-8 shrink-0 overflow-hidden" data-app-logo-chip>
                <img
                  :src="APP_LOGO_URL"
                  alt=""
                  data-app-logo
                  class="size-full"
                >
              </span>
              <span class="flex min-w-0 flex-col leading-none">
                <span class="flex min-w-0 items-center gap-1.5">
                  <span class="truncate text-base font-semibold">{{ brand.brandName }}</span>
                  <!-- FERMIUM_V1 D1(令①):staging/test-replica 腿 = 品牌名旁 Beta 徽标;
                       折叠(图标栏)态随品牌名隐藏,零溢出(j25 几何组守)。secondary
                       variant = 中性墨,状态位不上品牌色(DESIGN.md Badges 节)。 -->
                  <Badge
                    v-if="showBetaBadge"
                    variant="secondary"
                    class="shrink-0 px-1.5 group-data-[collapsible=icon]:hidden"
                    data-testid="beta-badge"
                  >
                    Beta
                  </Badge>
                </span>
              </span>
            </RouterLink>
          </SidebarMenuButton>
        </SidebarMenuItem>
      </SidebarMenu>
    </SidebarHeader>
    <!-- VELUM_V1 D7(业主要求②):三档(展开 / 图标栏 / 移动抽屉)条目全集必须可达。
         基元在图标栏档自带 `overflow-hidden`(简写,同特异性下盖过长写),消费侧以
         `!` 长写夺回纵向滚道(OSMIUM D9 `h-auto!` 同判据;禁魔改 vendored 基元)。
         `no-scrollbar` 死类(全仓零定义)一并摘除 —— 藏滚动条正是「看不出能滑」的成因。 -->
    <SidebarContent class="overflow-y-auto! overscroll-contain">
      <NavSection :label="t('nav.workspace')" :items="workspaceItems" />
      <!-- NOVA_V1 D2:业务管理组全条目 adminOnly,非 admin 整组隐藏(NavSection 判空) -->
      <NavSection :label="t('nav.businessSection')" :items="businessItems" />
      <NavSection :label="t('nav.generalSection')" :items="generalItems" />
    </SidebarContent>
    <!-- OBSIDIAN_V2 要求⑥(OV2-4a)→ TOPAZ_V1 D15(令⑪):署名 = **项目标志
         + 固定名**(与可变 brand_name 解耦;常量单源 `lib/project.ts`)。
         IRIDIUM D16:图标档 3rem 轨道内版权串必溢出 ⇒ 折叠即不渲染(禁裁切半行文字)。 -->
    <SidebarFooter class="text-xs text-muted-foreground group-data-[collapsible=icon]:hidden">
      <!-- UNTRIHEXIUM_V1 令①(2026-11-19):顶栏按钮禁与侧边栏有关系,群组唯一住址 =
           顶栏「更多」收纳窗(AppbarTopMenu)⇒ 侧栏不再承载群组(133次令② 的
           md:hidden 群组轨随批退役;侧栏只放侧栏项目)。 -->
      <span class="inline-flex items-center gap-1.5">
        <img
          :src="APP_LOGO_URL"
          alt=""
          data-app-logo
          class="size-4"
        >
        {{ t('common.copyright', { year: new Date().getFullYear(), brand: PROJECT_NAME }) }}
      </span>
    </SidebarFooter>
    <!-- PORTAL_V3 D11:用户区迁至 Appbar 右上角(AppbarUser),侧栏脚部移除;
         ORION_V1 D11:「个人设置」沉底入口退役(设置经 AppbarUser 可达) -->
  </Sidebar>
</template>
