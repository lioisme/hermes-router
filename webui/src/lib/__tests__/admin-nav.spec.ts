import { describe, expect, it } from 'vitest'
import router from '@/router'
import { ADMIN_NAV, adminNavOf, uncoveredAdminRoutes, ghostAdminEntries } from '@/lib/adminNav'

/**
 * NICKEL_V1 D1(第四十八次业主后令①⑦)· 管理导航注册表契约。
 *
 * 判据是**双向**的(与 V329/V330 同源):
 *  * 零孤儿:每个 `requiresAdmin` 路由都被注册表覆盖(逐个点名失败对象);
 *  * 零幽灵:每条注册条目都指向真实路由;
 *  * CERIUM_V1 D6(业主令⑥)改判:管理总览页整链退役 —— `sidebar:false` 条目的
 *    一级入口 = 所属合并页侧栏条(商业治理/模型管理/用户管理);`console` 路由
 *    必须是 redirect 书签腿(零 404)且零总览载体;
 *  * 唯一性:id / path 不重复(路由锚都吃它)。
 */
const adminRoutes = router
  .getRoutes()
  .filter(r => r.meta?.requiresAdmin)
  .map(r => r.path.replace(/^\//, ''))

describe('adminNav registry (NICKEL D1)', () => {
  it('采集自证:管理功能路由非空(CERIUM D6:总览页退役,`console` 不再是功能路由)', () => {
    // FERRUM_V1 D3(ADR-FR-03/11;AC-10):提供商页面族 7 条路由(列表/画廊/新建×2/
    // 编辑/模型/用量 redirect)整链退役 ⇒ 采集面 28 → 21;下限随载体改数(非放宽判据)。
    // BROMINE_V1 D8：五个 Tab 路径退役为 redirect ⇒ 管理功能路由载体数随载体改数
    // （非放宽判据：采集仍必须非空，且零孤儿/零幽灵两臂仍逐条判）。
    expect(adminRoutes.length, `管理路由采集为 0 ⇒ 判据空转:${adminRoutes.join(',')}`).toBeGreaterThanOrEqual(16)
    expect(adminRoutes, '总览页已退役:requiresAdmin 功能路由不得含裸 console').not.toContain('console')
  })

  it('零孤儿:每条 requiresAdmin 路由都被注册表覆盖', () => {
    expect(uncoveredAdminRoutes(adminRoutes), '存在无人管的管理路由(业主令①:禁「干脆无入口」)').toEqual([])
  })

  it('零幽灵:每条注册条目都指向真实路由', () => {
    expect(ghostAdminEntries(adminRoutes), '注册表存在幽灵条目(指向不存在的路由)').toEqual([])
  })

  it('id 与 path 全局唯一(总览页 key 与路由锚的唯一性前提)', () => {
    const ids = ADMIN_NAV.map(e => e.id)
    const paths = ADMIN_NAV.map(e => e.path)
    expect(new Set(ids).size).toBe(ids.length)
    expect(new Set(paths).size).toBe(paths.length)
  })

  it('一级入口腿(CERIUM D6):sidebar=false 条目必有同组 sidebar=true 的合并页宿主', () => {
    // 总览页腿退役后,Tab 级条目的一级入口 = 所属合并页侧栏条:
    // 每组内 sidebar:false 条目的 path 必须落在该组某条 sidebar:true 条目的段前缀之下。
    for (const group of ['business', 'general'] as const) {
      const hosts = adminNavOf(group, { sidebar: true })
      expect(hosts.length, `${group} 组侧栏宿主非空`).toBeGreaterThan(0)
      for (const tab of adminNavOf(group, { sidebar: false })) {
        const covered = hosts.some(h => tab.path.startsWith(`${h.path}/`) || tab.path === h.path)
        expect(covered, `${group}/${tab.id} 的 Tab 路径必须落在某合并页宿主之下`).toBe(true)
      }
    }
  })

  it('三枚被点名的功能恢复一级入口(业主令①:客户端识别/第三方平台/邮件)', () => {
    const sidebarIds = ADMIN_NAV.filter(e => e.sidebar).map(e => e.id)
    for (const id of ['identification', 'oauth', 'mail']) {
      expect(sidebarIds, `${id} 必须常驻侧栏(令①点名:入口不得只住他页内链)`).toContain(id)
    }
  })

  it('总览页条目零残留(CERIUM D6:overview id / descKey / exact 字段随页退役)', () => {
    expect(ADMIN_NAV.find(e => e.id === 'overview')).toBeUndefined()
    expect(ADMIN_NAV.some(e => 'descKey' in e), 'descKey 字段必须已删(总览卡独占消费面消失)').toBe(false)
  })
})
