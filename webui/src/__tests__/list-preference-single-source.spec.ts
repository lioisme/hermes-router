import { describe, expect, it } from 'vitest'

/**
 * NIOBIUM_V1 D2/V119 每页条数单一事实源门禁(第二十二次后令②「所有设置即时生效」)。
 *
 * 禁形:`const pageSize = ref(ui.listPageSize)` —— 把偏好**复制**进本地 ref。
 * 复制的形态在挂载时读对(旧 V53 契约「从偏好初始化」),但已挂载面永不随动,
 * 于是「改设置要刷新/重进页面才生效」= 业主所报症状;而 13 份副本里只有 1 份补过
 * watch(InviteRelationsPage)= 同一事实两种形态,这才是真病灶。
 *
 * 正形:`computed({ get: () => ui.listPageSize, … })` —— 读写同吃 store,
 * 即时生效由构造成立,不需要任何 watch。
 *
 * 扫描器自证沿用 `identity-display.spec.ts` / `field-label-a11y.spec.ts` 在册教训:
 * glob 空命中会让「零违规」变成假绿 ⇒ 禁形有正控样例、正形有命中下限。
 */
const SOURCES = Object.entries(
  import.meta.glob<string>(['../{pages,components,oauth,lib,stores,composables}/**/*.{vue,ts}', '!**/__tests__/**', '!**/ui/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)

/** 禁形:偏好被复制成本地 ref(含 `pmPageSize` 这类改名形态)。 */
const PREF_COPY = /const \w*[Pp]ageSize = ref\(ui\.listPageSize\)/
/** 正形:直连 store 的可写 computed。 */
const PREF_DIRECT = /const \w*[Pp]ageSize = computed\(\{ get: \(\) => ui\.listPageSize/

function hits(re: RegExp): string[] {
  return SOURCES.filter(([, src]) => re.test(src)).map(([p]) => p)
}

describe('每页条数单一事实源 (NIOBIUM D2/V119)', () => {
  it('采集面非空(空 glob 即假绿)', () => {
    expect(SOURCES.length, '业务面源码文件数').toBeGreaterThan(60)
  })

  it('扫描器自证:禁形确实抓得到一份植入样本', () => {
    expect(PREF_COPY.test('const pageSize = ref(ui.listPageSize)')).toBe(true)
    expect(PREF_DIRECT.test('const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v } })')).toBe(true)
  })

  it('零偏好副本(13 处已全量直连)', () => {
    expect(hits(PREF_COPY), '仍把偏好复制进本地 ref 的文件').toEqual([])
  })

  it('正形命中下限自证(防「零违规 = 什么都没扫到」)', () => {
    // FERRUM_V1 D3:提供商页面族(ProvidersPage / ProviderEditPage)退役删除 2 个
    // 直连 store 的主列表;现役 10 枚。下限随现役载体收敛,仍防「零命中 = 假绿」。
    expect(hits(PREF_DIRECT).length, '直连 store 的主列表数').toBeGreaterThanOrEqual(10)
  })

  it('有意的本地态恰三枚且必须显式声明 persist-page-size=false', () => {
    const localTables = hits(/:persist-page-size="false"/)
    // MOLYBDENUM_V1 D6:第三枚 = 订阅历史内嵌表(旧形态未声明 ⇒ 其翻页尺寸写进全局偏好、
    // 自身却从写死的 20 起步 = V119「同一事实两种形态」复发;本波补齐声明)。
    // 枚数语义不变:只在「刻意内嵌表」真实增加时增长,清单本身即审计面。
    // IRIDIUM_V1 令⑬：订阅历史内嵌表随订阅删除 ⇒ 3 → 2（枚数语义不变，
    // 「只在刻意内嵌表真实增加时增长」）。
    // ASTATINE_V1 D1（令①）：无主接入审裁 = 模型管理第三 Tab 内的刻意内嵌表，
    // 分页尺寸不写全局偏好 ⇒ 3。
    // RADON_V1 D10：接入审裁面板随旧 producer 域物理退役 ⇒ 3 → 2（枚数语义不变）。
    // WO-156 令①：钱包页「支付单」内嵌列表（刻意小表，不写全局偏好）⇒ 2 → 3。
    // UNHEXTRIUM W3（令③）：支付单迁收银台并改主列表标准（直连全局页宽偏好）⇒ 3 → 2。
    // 2026-12-13 营销四抽象：兑换码明细/领取记录是 Dialog 内嵌表，刻意不写全局页宽 ⇒ 2 → 3。
    // T7(2026-12-15):数据维护卡的归档文件表是设置页内嵌表，页宽不写全局偏好 ⇒ 3 → 4。
    expect(localTables).toHaveLength(4)
  })
})
