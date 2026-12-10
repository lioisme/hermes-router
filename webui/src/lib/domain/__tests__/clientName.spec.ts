import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { clientLabelOf } from '@/lib/domain/clientName'
import { dictKeys, type Lang } from '@/locales'

/**
 * ZIRCONIUM_V1 D1(升级 INDIUM_V1 D1 / V210):识别规则单源在 Rust
 * (`rust/foundation/shared/src/client.rs` 的 `ClientKey::ALL` 编译期闭集),
 * 前端只剩标签投影 —— 本门禁吃 **Rust 单源**做三向对账:
 * 1. Rust 闭集非空且键唯一(目录本体自证);
 * 2. 每个闭集键在**五语**词典都有 `clients.<key>` 标签(键对等,新增键即红);
 * 3. 词典 `clients.*` 无孤儿键(闭集之外的标签键 = 第二实现回潮)。
 * 另锁投影兜底律:未收录键 → `clients.other`,空键 → `clients.unknown`。
 */

const here = dirname(fileURLToPath(import.meta.url))
// spec 位于 webui/src/lib/__tests__ → 回溯 4 层 = 仓库根
const clientSrc = (() => {
  const p = join(here, '..', '..', '..', '..', '..', '..', 'hermes-core', 'rust', 'foundation', 'ai-lexicon', 'src', 'client.rs')
  return readFileSync(p, 'utf-8')
})()

/** 声明面事实源:`as_str` 臂的自省清单(`Self::Xxx => "key"`) */
function declaredKeys(): string[] {
  return [...clientSrc.matchAll(/Self::\w+ => "([a-z0-9-]+)"/g)].map(m => m[1] ?? '')
}

const ALL_LANGS: Lang[] = ['zh', 'en', 'ja', 'ko', 'pt']

describe('client catalog parity (Rust single source)', () => {
  it('declares a non-empty closed set with unique wire keys', () => {
    const keys = declaredKeys()
    // PLUMBUM_V1 D1:值域改为 lobe「应用」列表(19 枚)+ 两哨兵 = 21;
    // 旧自建键(curl/python/claude-code/…)已物理删除 ⇒ 下界按**现值域**自证。
    expect(keys.length).toBe(21)
    expect(new Set(keys).size).toBe(keys.length)
    for (const k of ['zai', 'claudecode', 'other', 'unknown']) {
      expect(keys).toContain(k)
    }
    // 自建键禁回潮(业主令⑩:客户端识别只认 lobe 应用列表)
    for (const k of ['curl', 'python', 'go-http', 'browser', 'claude-code', 'roo-code']) {
      expect(keys).not.toContain(k)
    }
  })

  it('every declared key has a clients.<key> label in all five locales', () => {
    const keys = declaredKeys()
    for (const lang of ALL_LANGS) {
      const keySet = new Set(dictKeys(lang))
      for (const k of keys) {
        expect(keySet.has(`clients.${k}`)).toBe(true)
      }
    }
  })

  it('locale clients.* has no orphan keys outside the declared closed set', () => {
    const keys = new Set(declaredKeys())
    for (const lang of ALL_LANGS) {
      const orphans = dictKeys(lang)
        .filter((k) => k.startsWith('clients.') && k !== 'clients')
        .filter((k) => !keys.has(k.slice('clients.'.length)))
      expect(orphans, `${lang} 孤儿键`).toEqual([])
    }
  })
})

describe('clientLabelOf', () => {
  it('projects closed-set keys to labels and falls back honestly', () => {
    // 测试环境语种 = 缺省 en(标签本体由五语键对等门禁锁定,此处只锁投影行为)
    expect(clientLabelOf('zai')).toBe('Z.ai')
    expect(clientLabelOf('claudecode')).toBe('Claude Code')
    // 未收录键 → other(禁裸键直穿);空值 → unknown
    expect(clientLabelOf('no-such-client')).toBe('Other client')
    expect(clientLabelOf('')).toBe('Unknown client')
    expect(clientLabelOf(null)).toBe('Unknown client')
    expect(clientLabelOf(undefined)).toBe('Unknown client')
  })
})
