import { describe, expect, it } from 'vitest'
import { beforeAll } from 'vitest'
import { DRIVER_TAG_ORDER, driverTagBadge, driverTagBadges } from '../driverTags'
import { setLang } from '../../../locales'

beforeAll(() => setLang('zh'))

// COPERNICIUM_V1 S02(G1-T1,WO-111 令⑥):驱动标签徽标单源矩阵
// (TERMS §27 闭集;Badge 档不上品牌色;词面 = 后端 DriverTag::as_str 同源)
describe('驱动标签徽标映射（纯函数，无新建组件）', () => {
  it('闭集 = 四值且呈现序固定(开放→私有→匿名→公益)', () => {
    expect(DRIVER_TAG_ORDER).toEqual(['open', 'private', 'anonymous', 'public_welfare'])
  })

  it('五语词条矩阵钉版(zh 基准词面)', () => {
    expect(driverTagBadge('open')).toMatchObject({ key: 'open', label: '开放', variant: 'secondary' })
    expect(driverTagBadge('private')).toMatchObject({ key: 'private', label: '私有', variant: 'outline' })
    expect(driverTagBadge('anonymous')).toMatchObject({ key: 'anonymous', label: '匿名', variant: 'outline' })
    expect(driverTagBadge('public_welfare')).toMatchObject({ key: 'public_welfare', label: '公益', variant: 'outline' })
  })

  it('多标签判例:AMD = 开放+公益(按呈现序展开,禁声明序乱序)', () => {
    const badges = driverTagBadges(['public_welfare', 'open'])
    expect(badges.map(b => b.key)).toEqual(['open', 'public_welfare'])
  })

  it('空集/缺失 = 零徽标(可选数组容错)', () => {
    expect(driverTagBadges([])).toEqual([])
    expect(driverTagBadges(null)).toEqual([])
    expect(driverTagBadges(undefined)).toEqual([])
  })

  it('越出闭集的值容错过滤(禁运行时崩;机判面在 Rust 侧单测钉死)', () => {
    const badges = driverTagBadges(['open', 'bogus' as never])
    expect(badges.map(b => b.key)).toEqual(['open'])
  })

  it('BARIUM 同判:五语值级抽检(en/ja/ko/pt 非照抄 zh)', () => {
    setLang('en')
    expect(driverTagBadge('public_welfare').label).toBe('Public welfare')
    setLang('ja')
    expect(driverTagBadge('anonymous').label).toBe('匿名') // 日汉同形(i18n.spec 白名单在册)
    setLang('ko')
    expect(driverTagBadge('private').label).toBe('비공개')
    setLang('pt')
    expect(driverTagBadge('open').label).toBe('Aberto')
    setLang('zh')
  })
})
