import { describe, expect, it } from 'vitest'
import { ALL_LANGS, hasMsg, i18n, type Lang, type MessageKey } from '@/locales'

/**
 * STACK_V1 AU-04:「稳定码 → 文案」两轨的**共存不变式**。
 *
 * 台账原判 = 手工表 `ERROR_CODE_KEYS`(79 条)与 `errCodes.<码>` 直查并存 ⇒ 表内一条
 * 错映射会压掉正确词典键。实测两轨**码集不相交**(79 枚表内码在词典里全部无同名键),
 * 所以「压掉」当前不可达 ⇒ 真正的缺陷是组织性的(同一概念两个地址)。
 *
 * 全量并轨 = 把 79 枚键从 `common.errXxx` 改名进 `errCodes.<码>`(五语 395 行**搬运**,
 * 净文案零变化)。那是纯改名大批次,收益 = 少一层查表;本批因此把它登记为后续项
 * (见任务书 §10.14),而在场的判据把**会让两轨变成真缺陷的三种漂移**钉死:
 *  ① 同一码两轨都有(压掉);
 *  ② 表指向的键在某语缺项(直吐键名字符串);
 *  ③ 表指向的键与词典同名键文案不一致(两轨开始漂移)。
 */
// 取不到源码 = 空串 ⇒ 下方「扫描面非空 ≥60」当场红(静默放行不可达)
const HTTP = (import.meta.glob('../http.ts', { eager: true, query: '?raw', import: 'default' }) as Record<string, string>)['../http.ts'] ?? ''

function table(): Array<[string, string]> {
  const block = /const ERROR_CODE_KEYS[^=]*=\s*\{([\s\S]*?)\n\}/.exec(HTTP)
  if (!block?.[1]) return []
  // 两枚捕获组都是必需量词 ⇒ 命中即非空(洞只在类型层)
  return [...block[1].matchAll(/^\s*([a-z0-9_]+):\s*'([^']+)'/gm)].map(m => [m[1], m[2]] as [string, string])
}

const withLocale = <T>(lang: Lang, fn: () => T): T => {
  const prev = i18n.global.locale.value
  i18n.global.locale.value = lang
  try {
    return fn()
  }
  finally {
    i18n.global.locale.value = prev
  }
}

describe('稳定码两轨不变式 (STACK_V1 AU-04)', () => {
  const rows = table()

  it('扫描面非空', () => {
    expect(rows.length).toBeGreaterThanOrEqual(60)
  })

  it('no-overlap: 表内码不得同时存在于 errCodes.<码>(否则表会压掉词典键)', () => {
    const both = rows.filter(([code]) => hasMsg(`errCodes.${code}` as MessageKey)).map(([code]) => code)
    expect(both, `两轨同码:${both.join(' ')}`).toEqual([])
  })

  it('keys-resolve-in-all-langs: 表指向的键五语齐备且不吐键名', () => {
    const bad: string[] = []
    for (const [code, key] of rows) {
      for (const lang of ALL_LANGS as readonly Lang[]) {
        const text = withLocale(lang, () => i18n.global.t(key as MessageKey))
        if (!text || text === key || text.includes('{')) bad.push(`${code}→${key}@${lang}`)
      }
    }
    expect(bad, `键缺项/未插值:${bad.join(' ')}`).toEqual([])
  })

  it('table-target-is-not-a-code-key: 表不得指向 errCodes.* 自己(那是绕圈而非并轨)', () => {
    const self = rows.filter(([, key]) => key.startsWith('errCodes.')).map(([code]) => code)
    expect(self).toEqual([])
  })
})
