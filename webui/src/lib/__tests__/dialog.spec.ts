import { describe, expect, it } from 'vitest'
import { DIALOG_WIDTH } from '../dialog'

/**
 * OBSIDIAN_V2 D10(要求⑪):弹层宽度档位单源门禁。
 *
 * 判据 = 业主可见结果(窄屏弹层永不越视口)+ 结构唯一实现:
 *  - 档位一律 `sm:` 前缀 ⇒ 移动端满宽减边距的兜底(`ui/dialog` 基座)不被覆盖;
 *  - 业务面 `<DialogContent>` 不得再写裸 `max-w-*`(实测曾以 `max-w-xl` 覆盖
 *    基座 `max-w-[calc(100%-2rem)]`,375px 视口弹层宽度失控)。
 */

const sources = import.meta.glob('../../**/*.vue', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>

describe('Dialog 宽度档位(D10)', () => {
  it('档位全部为 sm: 断点档,零任意值', () => {
    const entries = Object.entries(DIALOG_WIDTH)
    expect(entries.length).toBeGreaterThanOrEqual(4)
    for (const [tier, cls] of entries) {
      expect(cls, tier).toMatch(/^sm:max-w-(sm|md|lg|xl|2xl|3xl)$/)
    }
  })

  it('业务面 DialogContent 宽度只出自档位表(零裸 max-w 字面量)', () => {
    const offenders: string[] = []
    const usedTiers = new Set<string>()
    for (const [path, text] of Object.entries(sources)) {
      if (path.includes('/components/ui/') || path.includes('__tests__')) continue
      text.split('\n').forEach((line, i) => {
        if (!line.includes('<DialogContent')) return
        if (/max-w-/.test(line)) offenders.push(`${path}:${i + 1} ${line.trim()}`)
        for (const m of line.matchAll(/DIALOG_WIDTH(?:\.(\w+)|\['([^']+)'\])/g)) {
          const tier = m[1] ?? m[2]
          if (tier) usedTiers.add(tier)
        }
      })
    }
    expect(offenders, `裸 max-w 会覆盖移动端满宽兜底:\n${offenders.join('\n')}`).toEqual([])
    for (const tier of usedTiers) {
      expect(DIALOG_WIDTH, `未登记档位 ${tier}`).toHaveProperty(tier)
    }
    expect(usedTiers.size, '档位表必须真被消费(零孤儿常量表)').toBeGreaterThan(0)
  })
})
