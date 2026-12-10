import { describe, expect, it } from 'vitest'
import { t } from '@/locales'
import { walletKindVisual } from '@/lib/domain/walletKind'

/**
 * POLONIUM_V1 D2(令①/审计 NE-03/NE-13):钱包流水类型呈现单源。
 *
 * 判据成立的充要条件 = ①五枚枚举值**各有词条**(不再有 undefined)∧
 * ②未知值有本地化兜底(不显示原始键串)∧
 * ③**旧形态可被区分** —— 旧 `kindBadge` 是三值 switch 无 default,遇到 `'usage'`
 * 返回 `undefined`,模板取 `.variant` 抛 TypeError ⇒ 钱包对话框整块失败,
 * 被全局 errorHandler 渲染成「网络异常,请稍后重试」(业主实报现象)。
 * UNBIHEXIUM_V1 D5(业主令⑥):两面词典合并为单源 `wallet.kind.*`(旧
 * `aurum.wallet.kind` 第二份退役)⇒ 旧 surface 维度随之退役。
 */
const KINDS = ['topup', 'adjust', 'usage', 'producer_income', 'withdraw', 'redeem'] as const

describe('walletKindVisual 呈现单源', () => {
  it('六枚枚举值:词条与变体齐备,且词条可解析为本地化文案', () => {
    for (const kind of KINDS) {
      const v = walletKindVisual(kind)
      const text = t(v.labelKey)
      expect(text, `${kind} 词条应可解析`).toBeTruthy()
      expect(text, `${kind} 不得回落原始键串`).not.toContain('kind.')
      expect(['default', 'secondary', 'outline']).toContain(v.variant)
    }
  })

  it('usage(按次调用扣费)解析到**专属**词条(非兜底、非 topup)', () => {
    const usage = t(walletKindVisual('usage').labelKey)
    const topup = t(walletKindVisual('topup').labelKey)
    const fallback = t('wallet.kind.other')
    expect(usage, 'usage 不得落到兜底词条').not.toBe(fallback)
    expect(usage, 'usage 与 topup 应有各自词条').not.toBe(topup)
  })

  it('未知值(未来服务端/旧客户端缓存)⇒ 本地化兜底,不抛、不显示原始键串', () => {
    const v = walletKindVisual('__future_kind__')
    expect(v.variant).toBe('outline')
    const text = t(v.labelKey)
    expect(text).toBeTruthy()
    expect(text).not.toContain('__future_kind__')
    expect(text).not.toContain('kind.')
  })

  it('negative-control: 旧三值 switch 形态在 usage 上无返回值(证明本单源修复了真实缺陷)', () => {
    // 旧实现逐字复刻:三值 switch、无 default
    const legacy = (kind: string): { variant: string } | undefined => {
      switch (kind) {
        case 'topup': return { variant: 'default' }
        case 'adjust': return { variant: 'secondary' }
        case 'subscription': return { variant: 'outline' }
      }
      return undefined
    }
    expect(legacy('usage')).toBeUndefined()
    // 旧模板会取 `.variant` ⇒ TypeError(钱包对话框整块渲染失败的机制)
    expect(() => (legacy('usage') as { variant: string }).variant).toThrow(TypeError)
    // 现行单源:总函数,永不 undefined
    expect(walletKindVisual('usage').variant).toBeTruthy()
  })
})
