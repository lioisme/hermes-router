import { describe, expect, it } from 'vitest'
import { ALL_LANGS } from '@/locales/langs'
import zh from '@/locales/zh'
import en from '@/locales/en'
import ja from '@/locales/ja'
import ko from '@/locales/ko'
import pt from '@/locales/pt'

const DICTS = { zh, en, ja, ko, pt }
const KEYS = ['usage', 'withdraw', 'producer_income', 'topup'] as const
const EXPECTED = {
  zh: { usage: '消费支出', withdraw: '提现', producer_income: '生产收入', topup: '充值' },
  en: { usage: 'Consumption expense', withdraw: 'Withdrawal', producer_income: 'Producer income', topup: 'Top-up' },
  ja: { usage: '消費支出', withdraw: '出金', producer_income: '生産収入', topup: 'チャージ' },
  ko: { usage: '소비 지출', withdraw: '출금', producer_income: '생산 수익', topup: '충전' },
  pt: { usage: 'Despesa de consumo', withdraw: 'Saque', producer_income: 'Receita do produtor', topup: 'Carregamento' },
}

function dictValues(value: unknown): string[] {
  if (typeof value === 'string') return [value]
  if (value && typeof value === 'object') return Object.values(value).flatMap(dictValues)
  return []
}

const ZH_VALUES = dictValues(zh)

describe('COPERNICIUM 钱包词条（锁五语当前有效值，不经翻译回退）', () => {
  it('五语原字典全部在场', () => {
    expect(ALL_LANGS.length).toBe(5)
    expect(Object.keys(DICTS).sort()).toEqual([...ALL_LANGS].sort())
  })

  for (const locale of ALL_LANGS) {
    it(`${locale} wallet.kind 四键原值`, () => {
      for (const key of KEYS) {
        expect(DICTS[locale].wallet.kind[key], key).toBe(EXPECTED[locale][key])
      }
    })
  }

  // UNBIHEXIUM_V1 D5(业主令⑥):旧 `aurum.wallet.kind` 第二份同值词典已退役 ——
  // 管理面与用户面同吃 `wallet.kind.*` 单源(日/韩充值词随单源统一)。

  it(`遍历 zh 全部 ${ZH_VALUES.length} 个字典值，禁旧词`, () => {
    expect(ZH_VALUES.length).toBeGreaterThan(100)
    expect(ZH_VALUES.filter(value => value.includes('调用扣费'))).toEqual([])
  })
})
