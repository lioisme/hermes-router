import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import KvRow from '@/components/app/KvRow.vue'

/**
 * LUMEN_V1 D8(要求⑦ = 不变量 V28)与 D10(要求⑨ = 不变量 V29)的结构侧门禁。
 *
 * D8:「标签 + 值」行唯一载体 = `KvRow`。手写行(flex 子项缺省 `min-width:auto` 且可收缩)
 *     在长值下把键名挤成竖排 = 业主点名形态。
 * D10:两个独立指标不得被分隔符串进同一枚**无命名**取值位;复合标识(host:port)合法。
 *
 * 像素侧真值(标签 16×96 → 64×24;堆叠档值右贴误差 0px)= e2e `m01` 与本仓
 * `scripts/validation/lumen_geometry_probe.mjs`。
 * 扫描面自带下限断言:glob 空命中会让「零违规」变成假绿(两轮在册教训)。
 */

/** 取源码集合的 glob 形态与 `metrics.spec.ts` 同源(裸双星在本仓会逃逸到 fs-deny);
 *  本件比 metrics.spec 深一层目录,故相对锚点为 `../../../`。 */
const SOURCES = Object.entries(
  import.meta.glob<string>(['../../../{pages,components,oauth}/**/*.vue', '!**/__tests__/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)

/** 业务面 = 基元层与 KvRow 本体之外。glob 在 brace 展开下会给出丢了 `components/` 段
 *  的键(如 `../../ui/sidebar/X.vue`),故两种形态都过滤。 */
const BUSINESS = SOURCES.filter(
  ([file]) => !/(components\/)?ui\//.test(file) && !file.endsWith('/KvRow.vue'),
)

const codeOf = (suffix: string) => {
  const base = suffix.split('/').pop()!
  return BUSINESS.find(([file]) => file.endsWith(base))?.[1]
}

describe('KvRow 标签/值单源 (LUMEN D8 / V28)', () => {
  it('scan-surface-non-empty: 扫描面自身非空(空命中 = 门禁假绿)', () => {
    expect(BUSINESS.length).toBeGreaterThanOrEqual(60)
  })

  it('label-track-never-squeezes: 标签轨不可收缩不换行,值轨独占剩余宽且可省略', () => {
    const wrapper = mount(KvRow, {
      props: { label: '最近登录' },
      slots: { default: '2026-09-22 14:30:05' },
    })
    const [label, value] = wrapper.findAll('[data-slot="kv-row"] > span')
    expect(label!.classes()).toContain('kv-label')
    expect(label!.classes()).toContain('shrink-0')
    expect(label!.classes()).toContain('whitespace-nowrap')
    expect(value!.classes()).toContain('min-w-0')
    expect(value!.classes()).toContain('flex-1')
    expect(value!.classes()).toContain('justify-end')
    wrapper.unmount()
  })

  it('no-handwritten-label-rows: 业务面零手写「标签 + 值」行', () => {
    const RE = /<span class="text-muted-foreground">\{\{/
    // 扫描器自证(metrics.spec 同法):判据必须能命中被禁形态,否则零命中毫无意义。
    expect(RE.test('<span class="text-muted-foreground">{{ t(\'wallet.balance\') }}</span>')).toBe(true)
    const bad = BUSINESS
      .filter(([, code]) => RE.test(code))
      .map(([file]) => file.replace('../../../', ''))
    expect(bad, `手写标签行(值一长即把键名挤成竖排):\n${bad.join('\n')}`).toEqual([])
  })

  it('no-justify-between-kv-rows: justify-between + 双裸插值 span 同样禁(BERKELIUM D3 补盲区)', () => {
    // 旧扫描器只认 `<span class="text-muted-foreground">{{` 一种形状;`justify-between`
    // + 两枚裸插值 span 的名值行(WalletIntegrityCard 漂移用户行)在盲区里 ⇒ 补第二禁形。
    const RE2 = /<(\w+)[^>]*class="[^"]*justify-between[^"]*"[^>]*>\s*<span[^>]*>[^<]*\{\{[^}]*\}\}[^<]*<\/span>\s*<span[^>]*>[^<]*\{\{[^}]*\}\}/s
    expect(RE2.test('<div class="flex items-center justify-between"><span>{{ a }}</span><span>{{ b }}</span></div>')).toBe(true)
    const bad = BUSINESS
      .filter(([, code]) => RE2.test(code))
      .map(([file]) => file.replace('../../../', ''))
    expect(bad, `justify-between 名值行(须走 KvRow;V28):\n${bad.join('\n')}`).toEqual([])
  })

  it('kv-row-is-the-only-carrier-in-named-page: 业主要求⑦点名面已收编', () => {
    const profile = codeOf('pages/UserProfilePage.vue')
    expect(profile, 'UserProfilePage 必须在扫描面内').toBeTruthy()
    expect(profile).toContain('<KvRow')
    // 「最近登录」值轨内联 `(IP)` 的旧融合形态禁回潮(要求⑦⑨同一处:两指标两行两名)
    expect(profile).not.toMatch(/\(\{\{ detail\.user\.last_login_ip\s*\}\)/)
  })
})

/**
 * 无命名融合(V29):两个**数据字段**被分隔符串成一串 ⇒ 两者同时失去其名。
 *
 * 两条形态各自可判:① 模板串里以 `·` 连接、且两侧都是裸数据插值;② `join(' · ')`。
 * 合法豁免 = 任一侧带其名标签(`t(…)`,如下拉项「基底主题 · minimal」= 一个可选项的
 * 复合名)或本就是一个复合标识(`${host}:${port}` = 缺一不可的一个指标)。
 */
function hasUnnamedFusion(code: string): boolean {
  if (/\.join\(\s*' · '\s*\)/.test(code)) return true
  return [...code.matchAll(/`([^`\n]*)`/g)].some((m) => {
    const parts = (m[1] ?? '').split('·').map(s => s.trim())
    return parts.length > 1
      && parts.every(p => /\$\{[^}]+\}$/.test(p) && !/\bt\(/.test(p))
  })
}

describe('指标独立化 (LUMEN D10 / V29)', () => {
  it('fusion-detector-self-check: 判据命中被禁形态,且不冤枉合法形态', () => {
    // 被禁:三字段串一格无其名(业主点名的台账形态)/ 四字段串一格
    expect(hasUnnamedFusion("x = [a, b, c].join(' · ')")).toBe(true)
    expect(hasUnnamedFusion(':text="`${s.host}:${s.port} · ${s.tls}`"')).toBe(true)
    // 合法 1:复合标识(host + port 缺一不可 = 一个指标)
    expect(hasUnnamedFusion(':text="`${s.host}:${s.port}`"')).toBe(false)
    // 合法 2:一侧自带名标签(可选项的复合显示名,非两指标串接)
    expect(hasUnnamedFusion('label = `${t(\'mailTemplates.setKind\')} · ${s.name}`')).toBe(false)
  })

  it('no-unnamed-fused-cells: 业务面零「无命名多字段」单元格', () => {
    const bad = BUSINESS
      .filter(([, code]) => hasUnnamedFusion(code))
      .map(([file]) => file.replace(/^.*\/src\//, '').replace(/^\.\.\//, ''))
    expect(bad, `多字段串成一格且无其名:\n${bad.join('\n')}`).toEqual([])
  })

  it('named-metric-rows-in-cell: 多指标单元格每行自带其名', () => {
    const targets: Array<[string, string[]]> = [
      // IRIDIUM_V1 令⑬：订阅列指标随订阅删除 ⇒ 该单元格只余身份指标（每行仍自带其名）。
      ['components/console/UsersPanel.vue', ['users.columnUsername', 'users.columnEmail']],
      ['components/console/MailSendersCard.vue', ['consoleSettings.mailFrom']],
      ['pages/UserProfilePage.vue', ['userProfile.eventDetail']],
    ]
    for (const [suffix, keys] of targets) {
      const code = codeOf(suffix)
      expect(code, `${suffix} 必须在扫描面内`).toBeTruthy()
      expect(code!, `${suffix} 未使用 KvRow`).toContain('<KvRow')
      for (const key of keys) expect(code!, `${suffix} 缺 ${key} 之名`).toContain(key)
    }
  })

  it('ledger-columns-are-independent-metrics: 台账融合列已拆名,旧融合名退役', () => {
    const ledger = codeOf('pages/console/UsageAdminPage.vue')
    expect(ledger).toBeTruthy()
    expect(ledger).toContain('adminUsage.columnModel')
    expect(ledger).toContain('adminUsage.columnUser')
    expect(ledger).toContain('keys.title')
    expect(ledger).toContain('adminUsage.columnClientIp')
    expect(ledger, '「模型与调用方」融合列名禁回潮').not.toContain('columnModelCaller')
  })
})
