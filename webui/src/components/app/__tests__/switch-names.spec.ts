import { describe, expect, it } from 'vitest'

/**
 * STACK_V1 AC-01：行级开关必须有可访问名 —— 否则读屏只念「开关」而不知其归属
 * (WCAG 4.1.2 / 2.4.6;台账原判两枚无名件在 MailSendersCard 与 OAuthAdminPage)。
 *
 * reka 的 Switch **无内建名**,名只能由调用方给 ⇒ 判据必须是全仓扫描而非点测两枚:
 * 下一张新表忘给名要当场红,而不是等下次人翻代码。两条合法途径都认:
 *  ① 控件自带 `aria-label` / `aria-labelledby`(含绑定式 `:` 前缀);
 *  ② 控件有静态 `id`,且**同文件**存在 `for="<该 id>"` 的标签关联。
 *     ② 之所以严格到「静态 id + 静态 for」:shadcn 的 `FieldLabel` **不**自动配对(它就是
 *     一枚裸 `<label>`),兄弟关系不产生名字 —— 只有写出来的 `for` 才算。
 *     计算式配对(`:id="`vc-${key}`"` 那一类)不吃这条,必须由 ① 供给 —— 全仓实测如此。
 *
 * 扫描面自带非空下限与「判据可触达」双向自证(本仓教训:glob 失配会把零违规变成假绿)。
 */
const sources = import.meta.glob<string>('../../../**/*.vue', {
  query: '?raw',
  import: 'default',
  eager: true,
})

/** 业务面 = 基元定义现场与测试面之外(`ui/switch/Switch.vue` 是 primitive 本体,无调用方语义)。 */
const BUSINESS = Object.entries(sources).filter(
  ([file, code]) => !/(components\/)?ui\//.test(file) && !file.includes('__tests__') && code.includes('<Switch'),
)

const SWITCH_TAG = /<Switch\b([^>]*)>/gs
const escRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, String.raw`\$&`)

/** 返回该源码里所有**无可访问名**的 Switch 开标签(带行号)。判据唯一实现,自证与扫描共用。 */
function unnamedSwitches(code: string): string[] {
  const out: string[] = []
  for (const m of code.matchAll(SWITCH_TAG)) {
    const attrs = m[1] ?? ''
    if (/aria-label(?:bedby)?\s*=/.test(attrs)) continue
    const [, tagId] = attrs.match(/\bid="([^"]+)"/) ?? []
    if (tagId && new RegExp(String.raw`\bfor="${escRe(tagId)}"`).test(code)) continue
    out.push(`L${code.slice(0, m.index).split(/\r?\n/).length}`)
  }
  return out
}

describe('行级 Switch 可访问名 (AC-01)', () => {
  it('扫描面非空(glob 失配会让本令静默失效)', () => {
    const total = BUSINESS.reduce((n, [, code]) => n + [...code.matchAll(SWITCH_TAG)].length, 0)
    // 实测 40 枚调用点(其中 23 枚走 aria-label、17 枚走 Label-for),下限取保守值
    expect(BUSINESS.length).toBeGreaterThanOrEqual(10)
    expect(total).toBeGreaterThanOrEqual(30)
  })

  it('判据可触达:无名形态红、两种有名形态绿', () => {
    expect(unnamedSwitches('<TableCell><Switch :model-value="true" /></TableCell>')).toHaveLength(1)
    expect(unnamedSwitches('<TableCell><Switch aria-label="启用" :model-value="true" /></TableCell>')).toHaveLength(0)
    expect(unnamedSwitches('<Switch :aria-label="t(\'x\')" /><Label for="ms-on" />'))
      .toHaveLength(0)
    expect(unnamedSwitches('<Label for="ms-on">启用</Label><Switch id="ms-on" />')).toHaveLength(0)
    // 有 id 而无 for = 依旧无名(不许靠兄弟关系蒙混)
    expect(unnamedSwitches('<FieldLabel>启用</FieldLabel><Switch id="ms-on" />')).toHaveLength(1)
  })

  it('全仓零无名 Switch', () => {
    const bad = BUSINESS
      .flatMap(([file, code]) => unnamedSwitches(code).map(l => `${file.replace(/^.*?src\//, 'src/')} ${l}`))
    expect(bad, `无 accessibility name 的开关:\n${bad.join('\n')}`).toHaveLength(0)
  })
})
