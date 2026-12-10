import { describe, expect, it } from 'vitest'
import router from '@/router'
import { PUBLIC_NAV, publicNavOf } from '@/lib/publicNav'
import zh from '@/locales/zh'

/**
 * LUTETIUM_V2 D6(令⑩)· 公共域导航注册表契约。
 *
 * 判据与 `admin-nav.spec.ts` 同律(禁空转、双向对账):
 *  * 采集自证:令⑩ 点名的四入口逐个在册(否则下面的断言全是空跑);
 *  * 零幽灵:每条目 `to` 必须是路由表里真实存在的路径;
 *  * 唯一性:key / to / testId 三面唯一 —— 「入口唯一」(AC-12)的前置;
 *  * 壳过滤:公共壳 = `public|both`,控制台壳 = `console|both`;
 *    控制台条目(`/usage`)只在公共壳露面(登录用户已在控制台内,自指入口无意义);
 *  * 可见条件:图鉴受 `ecosystemEnabled` 闸(关态缺位、开态在位),闸源 = 调用方上下文;
 *  * 文案域:`nav.*`(五语对等由 `i18n.spec.ts` 另判)。
 *
 * **FERRUM_V1 D2(R-07 · INV-FR-10,第八十次业主令⑭)改判留痕**:宽档平铺浅链接腿退役,
 * 条目恒住 `NavigationMenuContent` ⇒ 「条目可见」的**呈现面**判据改由三件接力:
 *  * 组件面(jsdom,开合两态)= `components/layout/__tests__/app-nav-menu.spec.ts`;
 *  * 结构面(单触发器 + 条目住内容层 / 平铺回潮)= `scripts/validation/appbar_order.mjs`;
 *  * 结果面(真浏览器开菜单 + 可见名/href/几何)= e2e `j25`。
 * 本件(注册表纯数据面)判据不变 —— 单源仍在 `lib/publicNav.ts`。
 */

/** 公开面点名入口(控制台/模型目录/市场观测/生态图鉴/关于;门户已随 135次令⑦ 退役) */
// URANIUM_V1 D7(令⑧)建制 → **UNTRISEPTIUM_V1 令⑦(第一百三十五次业主令)改判**:
// 商业位序 = 控制台 → 模型目录 → 市场观测 → 生态图鉴 → 关于恒尾;
// 「不再显示“门户”」⇒ portal 条目退役(路由 / 与 landing 页保留,导航面禁回潮)。
const REQUIRED_KEYS = ['console', 'models', 'rankings', 'ecosystem', 'about'] as const

/** THORIUM D4/R-1:可见性上下文含会话态 —— 匿名(isAuthed:false)与登录(true)分裁。 */
const SHELL_CTX = { isAuthed: false, landingEnabled: true, ecosystemEnabled: true, rankingsPublic: true, modelsPublic: true }
const OFF_CTX = { isAuthed: false, landingEnabled: false, ecosystemEnabled: false, rankingsPublic: false, modelsPublic: false }
const AUTHED_OFF_CTX = { isAuthed: true, landingEnabled: false, ecosystemEnabled: false, rankingsPublic: false, modelsPublic: false }

describe('publicNav registry (LUTETIUM D6 / 令⑩)', () => {
  const zhNav = (zh as { nav: Record<string, unknown> }).nav

  it('采集自证:令⑩ 四入口在册,且每条目带真机锚', () => {
    expect(PUBLIC_NAV.length, '注册表为空 ⇒ 判据空转').toBeGreaterThanOrEqual(4)
    for (const key of REQUIRED_KEYS) {
      expect(PUBLIC_NAV.map(e => e.key), `令⑩ 点名入口缺失:${key}`).toContain(key)
    }
    for (const e of PUBLIC_NAV) {
      expect(e.testId, `${e.key} 缺真机锚(宪法臂与 e2e 吃它)`).toMatch(/^appbar-/)
    }
  })

  it('零幽灵:每条目 to 指向路由表真实存在的路径', () => {
    for (const e of PUBLIC_NAV) {
      const resolved = router.resolve(e.to)
      expect(resolved.matched.length, `幽灵条目 ${e.key} → ${e.to}`).toBeGreaterThan(0)
    }
  })

  it('key / to / testId 三面唯一(入口唯一的前置)', () => {
    for (const field of ['key', 'to', 'testId'] as const) {
      const values = PUBLIC_NAV.map(e => e[field])
      expect(new Set(values).size, `${field} 重复:${values.join(',')}`).toBe(values.length)
    }
  })

  it('文案键一律 `nav.*` 域且在词典里(禁跨域复用)', () => {
    for (const e of PUBLIC_NAV) {
      expect(e.labelKey.startsWith('nav.'), `${e.key} 文案键越域:${e.labelKey}`).toBe(true)
      expect(typeof zhNav[e.labelKey.slice('nav.'.length)], `词典缺键 ${e.labelKey}`).toBe('string')
    }
  })

  it('壳过滤:两壳全入口(UNTRIENNIUM 令⑤:控制台条目两壳皆在,选中态呈现禁隐藏)', () => {
    const publicKeys = publicNavOf('public', SHELL_CTX).map(e => e.key)
    const consoleKeys = publicNavOf('console', SHELL_CTX).map(e => e.key)
    expect(publicKeys).toEqual([...REQUIRED_KEYS])
    // UNTRIENNIUM_V1 令⑤改判:控制台条目两壳恒在(旧「零自指」判例退役 —— 业主令:
    // 顶栏按钮选中时展示选中态,而不是隐藏按钮)
    expect(consoleKeys).toEqual([...REQUIRED_KEYS])
  })

  it('令⑦:门户不再显示(导航面零 portal;路由 / 保留由 landing 承载)', () => {
    expect(PUBLIC_NAV.map(e => e.key)).not.toContain('portal')
    expect(PUBLIC_NAV.map(e => e.testId)).not.toContain('appbar-portal')
  })

  /**
   * **FRANCIUM_V1 D5(令⑤)改判**:三面是可在设置中启停的公共数据服务 ⇒
   * 关态导航缺位(旧 NEPTUNIUM「恒在」判例退役);开态三面齐备。
   * **THORIUM_V1 D4(R-1,令③)再改判**:「关态缺位」只裁**匿名**(isAuthed:false);
   * 登录用户恒见全部入口(杜绝有页面无入口 —— 出厂闸位 false 下登录态仍可见)。
   */
  it('启停语义:匿名关态公开面缺位,开态齐备', () => {
    expect(publicNavOf('public', SHELL_CTX).map(e => e.key)).toEqual([...REQUIRED_KEYS])
    expect(publicNavOf('public', OFF_CTX).map(e => e.key)).toEqual(['console', 'about'])
    for (const shell of ['public', 'console'] as const) {
      const keys = publicNavOf(shell, SHELL_CTX).map(e => e.key)
      expect(keys, `${shell} 壳开态缺公开面`).toEqual(expect.arrayContaining(['ecosystem', 'rankings', 'models']))
    }
  })

  it('THORIUM R-1:登录态闸全关仍见全入口(零「在册不可见」孤儿)', () => {
    expect(publicNavOf('public', AUTHED_OFF_CTX).map(e => e.key)).toEqual([...REQUIRED_KEYS])
    expect(publicNavOf('console', AUTHED_OFF_CTX).map(e => e.key)).toEqual([...REQUIRED_KEYS])
  })
})
