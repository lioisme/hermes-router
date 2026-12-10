import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import { h, nextTick } from 'vue'
import AppSidebar from '@/components/layout/AppSidebar.vue'
import { SidebarProvider } from '@/components/ui/sidebar'
import { t } from '@/locales'
import { ADMIN_NAV } from '@/lib/adminNav'
import { useUiStore } from '@/stores/ui'
import { usePublicConfigStore } from '@/stores/public-config'

vi.mock('vue-router', () => ({
  useRoute: () => ({ path: '/usage' }),
  useRouter: () => ({ push: vi.fn() }),
}))

/**
 * CAESIUM_V1 D11 + D14 契约(业主要求⑪⑭)。
 *
 * 取代的旧裁决(如实登记,不留双份):
 * - NEXUS_V1 D9 / APEX_V1 D5「API 与密钥属业务范畴」⇒ 本令按业主原话把 `/keys`
 *   归回**工作台**(本人域自助功能,非 admin 亦须可见可用);
 * - IRIDIUM_V1 D16 / V47「折叠形态唯一 = 图标栏」⇒ 由 V42′ 取代:折叠形态
 *   **由偏好驱动**(关 = 完全隐藏,开 = 图标栏),缺省 = 完全折叠。
 *
 * 分组法则(权威文本 = `docs/DESIGN.md` 侧栏节):
 * 工作台 = 我自己花 token 的地方(频次降序);业务管理 = 装配链序
 * (提供商 → 上游模型 → 平台模型 → 计划 → 全局用量 → 驱动目录 → 兑换码);
 * 通用管理 = 平台自身治理(用户 → 第三方平台 → 邮件素材库 → 系统设置单入口)。
 */

const sessionState = { isAdmin: true }

/** FERMIUM_V1 D1:publicConfig 取数桩(HTTP 面);测试内直写 store 快照定值。 */
const publicConfigState = vi.hoisted(() => ({ role: 'standalone' as string }))
vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    authApi: {
      ...original.authApi,
      publicConfig: () => Promise.resolve({ deployment_role: publicConfigState.role }),
    },
  }
})

vi.mock('@/stores/session', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/stores/session')>()
  const store = original.useSessionStore
  return {
    ...original,
    useSessionStore: () => {
      const s = store()
      // 条目过滤读 `chromeIsAdmin`(首帧角色快照,CAESIUM D8/V50)⇒ 两枚一起定值,
      // 否则本夹具退化为「恒按非 admin 渲染」。
      return { ...s, isAdmin: sessionState.isAdmin, chromeIsAdmin: sessionState.isAdmin }
    },
  }
})

/** `collapsed = true` ⇒ 收起态(库仅在收起时给 `data-collapsible` 出值)。 */
async function mountSidebar(collapsed = true) {
  setActivePinia(createPinia())
  // RouterLink 桩须透传默认槽(NavSection 的条目标题在其 slot 内)
  const RouterLinkStub = {
    name: 'RouterLink',
    props: ['to'],
    setup: (_: unknown, { slots }: { slots: { default?: () => unknown } }) => () => slots.default?.(),
  }
  // Sidebar 组件族依赖 SidebarProvider 注入的上下文(reka-ui createContext)
  const wrapper = mountInHost(() => h(
    SidebarProvider,
    { defaultOpen: !collapsed },
    () => h(AppSidebar),
  ), { global: { stubs: { RouterLink: RouterLinkStub, Transition: true } } })
  await nextTick()
  return wrapper
}

/** 判据 = 标题在渲染流中的偏移(序即契约;不给导航件加测试专用属性)。 */
function indexes(html: string, keys: string[]): number[] {
  return keys.map(k => html.indexOf(k))
}

/**
 * 段内序:取「业务管理」与「通用管理」两个组标签之间的切片再比偏移。
 * 直接对全文 `indexOf` 会被同名词首现位置污染 —— `nav.plans` 与 `nav.adminPlans`
 * 四语同为「计划」,全文判据会把工作台那条算进来(实测假红一次)。
 */
function indexesIn(html: string, fromMark: string, toMark: string | null, keys: string[]): number[] {
  const start = html.indexOf(fromMark)
  expect(start, `组标签缺失:${fromMark}`).toBeGreaterThanOrEqual(0)
  let slice: string
  if (toMark === null) {
    slice = html.slice(start)
  }
  else {
    const end = html.indexOf(toMark)
    expect(end, `组标签缺失:${toMark}`).toBeGreaterThan(start)
    slice = html.slice(start, end)
  }
  return keys.map(k => slice.indexOf(k))
}

function ascending(idx: number[]): boolean {
  return idx.every((v, i) => v >= 0 && (i === 0 || v > idx[i - 1]!))
}

interface SidebarVm {
  workspaceItems: Array<{ icon?: unknown }>
  businessItems: Array<{ icon?: unknown }>
  generalItems: Array<{ icon?: unknown }>
}

describe('AppSidebar 分组与折叠形态 (CAESIUM_V1 D11/D14)', () => {
  it('workspace-owns-keys: API 密钥归工作台,且先于业务管理组', async () => {
    sessionState.isAdmin = true
    const wrapper = await mountSidebar()
    const idx = indexes(wrapper.html(), [
      t('nav.workspace'),
      t('nav.usage'),
      t('nav.keys'),
      t('nav.businessSection'),
      t('nav.generalSection'),
    ])
    expect(ascending(idx), `工作台段序(含 /keys)须递增: ${JSON.stringify(idx)}`).toBe(true)
    wrapper.unmount()
  })

  it('business-assembly-order: 业务管理按装配链序;通用管理按治理域序;设置不平铺分区', async () => {
    sessionState.isAdmin = true
    const wrapper = await mountSidebar()
    const html = wrapper.html()
    // WO-156(156次令⑥):业务管理只留装配链(用量 → 提供商 → 模型 → 路由治理);
    // 兑换码/平台账户/支付治理属通用基础设施,迁通用设置组。
    const business = indexesIn(html, t('nav.businessSection'), t('nav.generalSection'), [
      t('nav.adminUsage'),
      t('nav.providers'),
      t('nav.adminModels'),
      t('nav.routingGovernance'),
    ])
    expect(ascending(business), `业务管理链序破坏: ${JSON.stringify(business)}`).toBe(true)
    const general = indexesIn(html, t('nav.generalSection'), null, [
      t('nav.adminUsers'),
      t('nav.adminRedeemCodes'),
      t('nav.platformAccount'),
      t('nav.payments'),
      t('nav.systemSettings'),
    ])
    expect(ascending(general), `通用管理序破坏: ${JSON.stringify(general)}`).toBe(true)
    // 设置分区**不在侧栏平铺**(NEXUS D9 该半条仍有效);单入口 = 系统设置
    for (const section of ['api', 'inference', 'branding', 'identity']) {
      expect(html, `设置分区不得平铺(${section})`).not.toContain(
        t(`consoleSettings.sections.${section}` as never),
      )
    }
    // 「个人设置」沉底入口已退役(CAESIUM D11)。该文案键随 V82 孤儿键清算删除,而
    // `t('不存在的键')` **返回键名本身** ⇒ 负断言退化成恒真(拿不存在的键做负断言 = 空门禁),
    // 故改断字面串。载体也必须换:`wrapper.html()` 带模板注释(注释里就写着「个人设置」),
    // 会误红;`wrapper.text()` 只含可见文本 —— 业主的判据本就是「看得见的那一枚入口」。
    expect(wrapper.text(), '「个人设置」入口不得回潮').not.toContain('个人设置')
    wrapper.unmount()
  })

  it('icons-unique: 条目图标逐枚唯一(同形两次 = 组内不可辨)', async () => {
    sessionState.isAdmin = true
    const wrapper = await mountSidebar()
    const vm = wrapper.findComponent(AppSidebar).vm as unknown as SidebarVm
    const icons = [
      ...vm.workspaceItems,
      ...vm.businessItems,
      ...vm.generalItems,
    ].map(i => i.icon).filter(Boolean)
    expect(icons.length, '下限自证:条目图标集合不得为空').toBeGreaterThanOrEqual(15)
    expect(new Set(icons).size, '条目图标出现重复').toBe(icons.length)
    wrapper.unmount()
  })

  it('flat-sections-no-subgroup: 组内恒平铺零二级子标签(RHENIUM_V1 V137)', async () => {
    sessionState.isAdmin = true
    const wrapper = await mountSidebar()
    const html = wrapper.html()
    // 历史子标签形态 = `text-2xs` 灰字归并头(TANTALUM D8,已撤销):侧栏渲染树
    // 内零命中 = 平铺终态;条目对象零 group 归属键(双重判据,类名 + 数据面)。
    expect(html, '侧栏渲染树内不得出现二级子标签(text-2xs 归并头)').not.toContain('text-2xs')
    const vm = wrapper.findComponent(AppSidebar).vm as unknown as {
      workspaceItems: Array<Record<string, unknown>>
      businessItems: Array<Record<string, unknown>>
      generalItems: Array<Record<string, unknown>>
    }
    for (const [name, items] of [
      ['workspaceItems', vm.workspaceItems],
      ['businessItems', vm.businessItems],
      ['generalItems', vm.generalItems],
    ] as const) {
      expect(
        items.some(i => 'group' in i),
        `${name} 条目不得携带二级分组归属键(V137)`,
      ).toBe(false)
    }
    wrapper.unmount()
  })

  it('non-admin-hides-admin-groups: 非 admin 仅工作台(含密钥),管理两组整组不渲染', async () => {
    sessionState.isAdmin = false
    const wrapper = await mountSidebar()
    const text = wrapper.text()
    expect(text).toContain(t('nav.workspace'))
    expect(text).toContain(t('nav.keys'))
    expect(text).not.toContain(t('nav.businessSection'))
    expect(text).not.toContain(t('nav.generalSection'))
    expect(text).not.toContain(t('nav.adminModels'))
    wrapper.unmount()
  })

  it('collapsible-follows-pref: 折叠形态由偏好驱动(D6;缺省 = 图标轨道)', async () => {
    sessionState.isAdmin = true
    const wrapper = await mountSidebar()
    const ui = useUiStore()
    // `data-collapsible` 挂在外层 `[data-slot="sidebar"]`(`Sidebar.vue:59`),
    // 且仅在 `state === 'collapsed'` 时出值 —— 内层 container 无此属性(选错即假绿)。
    const collapsible = () =>
      wrapper.find('[data-slot="sidebar"]').attributes('data-collapsible')
    // FRANCIUM_V1 D6:缺省 = 图标轨道(可见可点);显式 false 才是完全折叠。
    expect(ui.sidebarIcons, '缺省应显示图标轨道').toBe(true)
    expect(collapsible()).toBe('icon')
    // 要求⑭的 a11y 半边:完全隐藏 = 整栏平移出屏,若仍可 Tab 到即为焦点幽灵。
    // `inert` 由 `AppSidebar` 经 `$attrs` 落到 container(多根模板不自动透传)。
    expect(wrapper.find('[data-slot="sidebar-container"]').attributes('inert'),
      '图标栏可见 ⇒ 不得 inert').toBeUndefined()
    ui.sidebarIcons = false
    await nextTick()
    expect(collapsible()).toBe('offcanvas')
    expect(wrapper.find('[data-slot="sidebar-container"]').attributes('inert'),
      '完全折叠档必须 inert').toBe('true')
    wrapper.unmount()
  })
})

/**
 * NICKEL_V1 D1(第四十八次业主后令①⑦)· 侧栏 = 管理注册表直出。
 *
 * 旧态(TOPAZ D5/D6)把第三方平台 / 邮件 / 客户端识别三枚**去侧栏位**,入口只住
 * 他页内链;本令否决该执行面(降噪目标保留:台账类四枚仍不上栏)。判据:
 *  * 三枚点名功能条目标题在侧栏可见(admin 态);
 *  * 台账类四枚**不**在侧栏(它们的一级入口 = 管理总览页,由 `admin-nav.spec.ts` 与
 *    `admin_nav_parity.mjs` 双判);
 *  * 侧栏条目集与注册表 `sidebar: true` 集逐条同源(改注册表即改侧栏,零手写)。
 */
describe('AppSidebar 管理注册表直出 (NICKEL_V1 D1)', () => {
  it('registry-driven-entries: 点名功能入栏,台账类不上栏', async () => {
    sessionState.isAdmin = true
    const wrapper = await mountSidebar()
    const text = wrapper.text()
    for (const key of ['nav.adminOauth', 'nav.mail', 'nav.identification'] as const) {
      expect(text, `${key} 必须常驻侧栏(令①:入口不得只住他页内链)`).toContain(t(key))
    }
    // SAMARIUM_V1 D3 改判:payments 升为一级条目(订阅/支付分域,各自独立界面),
    // 不在「不上栏」闭集内;台账类经商业宿主承接。
    // ACTINIUM_V1 D10:原 Tab 级条目 `redeem-codes` 与合并页条目同路径 ⇒ 已退役,
    // 其词典键五语同批删除(死键随载体清除),本判据只留仍在册的台账类。
    for (const key of ['nav.adminInviteRelations'] as const) {
      expect(text, `${key} 不上栏(台账类经宿主页承接)`).not.toContain(t(key))
    }
    expect(text, 'SAMARIUM D3:支付治理一级条目必须上栏').toContain(t('nav.payments'))
    wrapper.unmount()
  })

  it('registry-parity: 侧栏条目集 == 注册表 sidebar:true 集(逐条同源)', async () => {
    sessionState.isAdmin = true
    const wrapper = await mountSidebar()
    const vm = wrapper.findComponent(AppSidebar).vm as unknown as {
      businessItems: Array<{ to: string }>
      generalItems: Array<{ to: string }>
    }
    const rendered = [...vm.businessItems, ...vm.generalItems].map(i => i.to).sort()
    const expected = ADMIN_NAV.filter(e => e.sidebar).map(e => `/${e.path}`).sort()
    expect(rendered, '侧栏条目集必须与注册表 sidebar:true 集逐条相等').toEqual(expected)
    wrapper.unmount()
  })
})

/**
 * FERMIUM_V1 D1(令①)· 测试腿标识降维。
 *
 * EINSTEINIUM EI-05 的整宽「测试环境」横幅按业主令①退役,收编为侧栏品牌名旁
 * `Beta` 徽标(字面量同 `PROJECT_NAME` 先例,品牌阶段标记不入 i18n)。判据:
 *  * `standalone`(生产腿)零渲染 —— 横幅与徽标双双不出现;
 *  * `staging` / `test-replica`(历史角色,仅解析兼容)渲染;
 *  * 折叠(图标栏)态随品牌名隐藏 —— CSS 由 `group-data-[collapsible=icon]:hidden`
 *    承载(jsdom 不算几何,类在位即判据;真机几何归 j25 组)。
 * 后端 `/ready` `/health` `/api/v1/public/config` 三处 `deployment_role` 下发零改动(机器面)。
 */
describe('AppSidebar Beta 徽标 (FERMIUM_V1 D1)', () => {
  async function mountWithRole(role: string) {
    publicConfigState.role = role
    const wrapper = await mountSidebar(false)
    const store = usePublicConfigStore()
    store.publicConfig = { ...store.publicConfig, deployment_role: role }
    await nextTick()
    return wrapper
  }

  it('standalone: 横幅与 Beta 徽标双双零渲染', async () => {
    const wrapper = await mountWithRole('standalone')
    expect(wrapper.find('[data-testid="deployment-role-banner"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="beta-badge"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('staging: Beta 徽标渲染于品牌名旁(中性 secondary variant,非品牌底)', async () => {
    const wrapper = await mountWithRole('staging')
    const badge = wrapper.find('[data-testid="beta-badge"]')
    expect(badge.exists()).toBe(true)
    expect(badge.text()).toBe('Beta')
    expect(badge.classes().join(' ')).not.toMatch(/bg-primary|text-primary/)
    wrapper.unmount()
  })

  it('test-replica: 历史角色仍渲染 Beta 徽标(仅解析兼容,新部署不再使用)', async () => {
    const wrapper = await mountWithRole('test-replica')
    expect(wrapper.find('[data-testid="beta-badge"]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('折叠(图标栏)态:徽标挂 group-data-[collapsible=icon]:hidden,随品牌名隐藏', async () => {
    publicConfigState.role = 'staging'
    const wrapper = await mountSidebar(true)
    const store = usePublicConfigStore()
    store.publicConfig = { ...store.publicConfig, deployment_role: 'staging' }
    await nextTick()
    const badge = wrapper.find('[data-testid="beta-badge"]')
    expect(badge.exists()).toBe(true)
    expect(badge.classes()).toContain('group-data-[collapsible=icon]:hidden')
    wrapper.unmount()
  })
})
