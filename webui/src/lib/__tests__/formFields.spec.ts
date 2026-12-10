/**
 * 编辑表单字段序门禁(TERBIUM_V1 D4,第六十三次业主令⑬)。
 *
 * 结果级判据:从编辑页源码抽出 `FieldLabel` 的翻译键出现序,
 * 断言 = `lib/formFields.ts::FORM_FIELD_ORDER` 对应域的**子序列**;
 * 违例即红 ⇒ 「表单字段序各写各的」在门禁上不可能通过。
 * FERRUM_V1 D3:原 `provider` 域随提供商编辑页退役(扫描面收窄到平台模型页)。
 */
import { describe, expect, it } from 'vitest'
import { FORM_FIELD_ORDER, firstFormFieldViolation, MENU_ITEM_ORDER, type FormDomain } from '../formFields'

/** 页面源码(raw;与生产同源,零第二份常量)。 */
const SOURCES = Object.entries(
  import.meta.glob<string>(['../../pages/**/*.vue', '!**/__tests__/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
).map(([file, code]) => ({ file: file.replace(/^.*\/src\//, ''), code }))

/** 目标页面 → 表单域。 */
const TARGETS: Record<string, FormDomain> = {
  'pages/console/PlatformModelEditPage.vue': 'platformModel',
}

/** 抽出一段源码里 `FieldLabel` 的 t() 键(按出现序)。 */
function fieldKeys(code: string): string[] {
  return [...code.matchAll(/<FieldLabel\b[\s\S]*?\bt\(\s*'([\w.]+)'/g)].map(m => m[1]!)
}

describe('TERBIUM D4 编辑表单字段序(令⑬)', () => {
  

  it('单源声明面非空(各域 ≥5 键)', () => {
    for (const domain of Object.keys(FORM_FIELD_ORDER) as FormDomain[]) {
      expect(FORM_FIELD_ORDER[domain].length).toBeGreaterThanOrEqual(5)
    }
  })

  it('编辑页 FieldLabel 出现序 = 单源子序列(不重排、不重复、无未登记键)', () => {
    const bad: string[] = []
    let checked = 0
    for (const [file, domain] of Object.entries(TARGETS)) {
      const src = SOURCES.find(s => s.file.endsWith(file))
      if (src === undefined) { bad.push(`${file}: 源文件不在扫描面内`); continue }
      const keys = fieldKeys(src.code)
      checked += keys.length
      const violation = firstFormFieldViolation(domain, keys)
      if (violation !== null) bad.push(`${file}: ${violation}(实序 ${keys.join(' → ')})`)
    }
    // 下限随扫描面(FERRUM_V1 D3:提供商编辑页退役后余平台模型页 15 枚 FieldLabel)
    expect(checked, '采集到的 FieldLabel 键数(0 = 判据空转)').toBeGreaterThanOrEqual(10)
    expect(bad, `表单字段序违例:\n${bad.join('\n')}`).toEqual([])
  })

  it('菜单条目序约定登记在册(查看 → 复制 → 编辑 → 删除, destructive 殿后)', () => {
    expect(MENU_ITEM_ORDER).toEqual(['view', 'copy', 'edit', 'delete'])
  })
})
