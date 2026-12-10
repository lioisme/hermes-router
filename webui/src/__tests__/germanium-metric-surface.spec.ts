/**
 * GERMANIUM_V1 呈现面门禁(业主令① 与令②;不变量 V158 / V159 / V160)。
 *
 * 三条可机判事实:
 *  ① **一成功率一尺**:门户 KPI 不得自己再算一遍比率(V21 的同屏双尺形态),
 *     且责任划分参数(键 + 文案)不得出现在用户面;
 *  ② **详情面按类型成组**:组题序必须是 `DETAIL_GROUP_ORDER` 的子序列,
 *     且每个取值行都坐在某一组里(无「组前孤儿行」);
 *  ③ **退役面零回潮**:尝试轨迹与上游自报模型两枚指标不得以任何形态回来。
 *
 * 判据形态 = 扫源码 + 命中下限自证(否则「零违规」与「什么都没扫到」输出一样)。
 */
import { describe, expect, it } from 'vitest'
import { DETAIL_GROUP_LABEL, DETAIL_GROUP_ORDER, firstDetailGroupViolation } from '@/lib/domain/metrics'

// import.meta.glob 的模式必须是字面量(插件在编译期展开)⇒ 每集各写一条。
const asEntries = (m: Record<string, string>): [string, string][] => Object.entries(m)
const PORTAL = asEntries(import.meta.glob<string>('../pages/UsagePortalPage.vue', { eager: true, query: '?raw', import: 'default' }))
const ADMIN_DETAIL = asEntries(import.meta.glob<string>('../pages/console/UsageAdminPage.vue', { eager: true, query: '?raw', import: 'default' }))
const BILLING = asEntries(import.meta.glob<string>('../pages/BillingPage.vue', { eager: true, query: '?raw', import: 'default' }))
const TYPES = asEntries(import.meta.glob<string>('../api/types.ts', { eager: true, query: '?raw', import: 'default' }))
// 五语词典文件(index.ts 是装载器,不含文案键 ⇒ 必须排除)
const LOCALES = asEntries(
  import.meta.glob<string>('../locales/{zh,en,ja,ko,pt}.ts', { eager: true, query: '?raw', import: 'default' })
)
const ALL_FRONT = [
  ...asEntries(import.meta.glob<string>('../pages/**/*.vue', { eager: true, query: '?raw', import: 'default' })),
  ...asEntries(import.meta.glob<string>('../components/**/*.vue', { eager: true, query: '?raw', import: 'default' })),
  ...asEntries(import.meta.glob<string>('../lib/*.ts', { eager: true, query: '?raw', import: 'default' })),
]

/** 取扫描集里唯一那份源码(空集即红 —— 判据不得在空集上恒真)。 */
function sole(files: [string, string][], what: string): string {
  const first = files[0]
  if (!first) throw new Error(`扫描集为空: ${what}`)
  return first[1]
}

/** 扫到内容才算数:任何一条判据在空集上都是恒真。 */
function assertScanned(files: [string, string][], min: number, what: string) {
  const chars = files.reduce((n, [, src]) => n + src.length, 0)
  expect(chars, `扫描集为空: ${what}`).toBeGreaterThan(min)
}

describe('① 一成功率一尺(V159 / AC-10)', () => {
  it('门户 KPI 直取后端 success_rate,不再自算分子分母', () => {
    assertScanned(PORTAL, 2000, 'UsagePortalPage')
    const src = sole(PORTAL, 'UsagePortalPage')
    expect(src).toContain('formatPercent(s.success_rate)')
    // 旧形态:`formatPercent(s.calls > 0 ? s.success_count / s.calls : 0)`
    expect(src).not.toMatch(/success_count\s*\//)
  })

  it('责任划分参数不出用户面:用户面页面零引用 + 文案键归零(V160 / AC-12)', () => {
    // UNTRITRIUM 批4(令⑪)改判:三枚扣除量(client/protection/billing)随率并列
    // 出参 = **管理面**合法呈现(KPI 副行/分诊卡),共享 TS 类型须声明字段 ⇒
    // 「types.ts 零字面」旧判据与共享类型载体冲突(载体搬家,非放宽)。真实
    // 不变量不变:用户面(/v1)服务端递归剥离(Rust contract 钉)+ 用户面呈现
    // 零引用(本门禁)+ 管理面有载体(下行正向断言,防载体漂移后判据空转)。
    assertScanned(TYPES, 2000, 'api/types.ts')
    assertScanned(ADMIN_DETAIL, 4000, 'UsageAdminPage')
    // WO-141 令⑧改判:KPI 扣除量副行随八卡清单撤下,扣除量可见性由**失败分诊卡**
    // 承载(sources 三行:unattributed/protection_rejected/provider_billing)
    // —— 载体搬家,非放宽;用户面零引用不变量不变。
    expect(sole(ADMIN_DETAIL, 'UsageAdminPage')).toContain('protection_rejected')
    expect(sole(ADMIN_DETAIL, 'UsageAdminPage')).toContain('provider_billing')
    expect(sole(PORTAL, 'UsagePortalPage')).not.toMatch(/client_failure_count|protection_rejected_calls|billing_error_calls/)
    for (const [, src] of LOCALES) {
      expect(src).not.toContain('kpiSuccessRateHint')
    }
    // 用户面白名单里出现二值责任位 = 令② 被回退
    assertScanned(BILLING, 2000, 'BillingPage')
    expect(sole(BILLING, 'BillingPage')).not.toMatch(/failure_domain|client_failure_count/)
  })
})

describe('② 详情面按类型分类排序(V158 / AC-05)', () => {
  it('组题唯一声明位存在,且每组都有文案键(禁页面各写一份标题)', () => {
    expect(DETAIL_GROUP_ORDER).toHaveLength(7)
    for (const g of DETAIL_GROUP_ORDER) {
      expect(DETAIL_GROUP_LABEL[g], `组 ${g} 缺文案键`).toMatch(/^metrics\.group/)
    }
    // 键必须真的在五语词典里(孤儿键判据由 i18n.spec 把守,这里判「引用得对」)
    assertScanned(LOCALES, 100000, 'locales')
    for (const [name, src] of LOCALES) {
      for (const g of DETAIL_GROUP_ORDER) {
        const key = DETAIL_GROUP_LABEL[g].split('.')[1]
        expect(src, `${name} 缺组题 ${key}`).toContain(key)
      }
    }
  })

  it('管理端详情弹窗:组序 = 注册表子序列,且取值行有下限', () => {
    assertScanned(ADMIN_DETAIL, 4000, 'UsageAdminPage')
    const src = sole(ADMIN_DETAIL, 'UsageAdminPage')
    const seen: string[] = [...src.matchAll(/<KvGroup :label="t\(DETAIL_GROUP_LABEL\.(\w+)\)"/g)]
      .map(m => m[1] ?? '')
    expect(seen.length, '详情面必须有组题').toBeGreaterThanOrEqual(7)
    expect(firstDetailGroupViolation(seen)).toBeNull()
    // 每个组题都必须真的带上了文案键引用(单源),而非硬写字符串
    expect(src).toContain('import { DETAIL_GROUP_LABEL }')
    expect((src.match(/<KvRow/g) ?? []).length).toBeGreaterThanOrEqual(16)
  })

  it('用户面账单详情同组同序(同一根轴不得只修一面)', () => {
    assertScanned(BILLING, 4000, 'BillingPage')
    const src = sole(BILLING, 'BillingPage')
    const seen: string[] = [...src.matchAll(/<KvGroup :label="t\(DETAIL_GROUP_LABEL\.(\w+)\)"/g)]
      .map(m => m[1] ?? '')
    expect(seen.length).toBeGreaterThanOrEqual(6)
    expect(firstDetailGroupViolation(seen)).toBeNull()
    expect(src).toContain('detail.user_agent')
    // 令⑨(第一百一十九次):上游单号属上游状态信息 ⇒ 用户面详情零呈现;
    // 管理面(全局用量)仍在册(见下一条)。
    expect(src).not.toContain('detail.upstream_request_id')
  })

  it('未登记组名 = 当场红(判据可失败性)', () => {
    expect(firstDetailGroupViolation(['identity', 'nope'])).toBe('unregistered-group:nope')
    expect(firstDetailGroupViolation(['cost', 'identity'])).toContain('out-of-order')
    expect(firstDetailGroupViolation(['identity', 'identity'])).toContain('duplicate-group')
    expect(firstDetailGroupViolation(['identity', 'context'])).toBeNull()
  })
})

describe('③ 退役指标零回潮(V157 / AC-07)', () => {
  it('两枚列名与两枚文案键在前端全域命中 0', () => {
    assertScanned(ALL_FRONT, 200000, '前端全域')
    for (const [name, src] of ALL_FRONT) {
      for (const banned of ['attempted_legs', 'upstream_response_model', 'detailTriedLegs', 'detailUpstreamModel']) {
        expect(src, `${name} 仍引用 ${banned}`).not.toContain(banned)
      }
    }
  })

  it('新落账事实有载体:UA / 上游单号在管理面成行,且可复制(AC-06)', () => {
    const src = sole(ADMIN_DETAIL, 'UsageAdminPage')
    expect(src).toContain('detail.user_agent')
    expect(src).toContain('detail.upstream_request_id')
    expect(src).toContain('test-id="copy-request-id"')
    expect(src).toContain('test-id="copy-upstream-request-id"')
  })
})
