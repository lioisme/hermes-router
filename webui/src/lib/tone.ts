/**
 * 方向语义单源(FRANCIUM_V1 D1;第八十六次业主令③「全局红涨绿跌、绿快红慢」)。
 *
 * 只表达**方向**:收入红 / 支出绿、上涨红 / 下跌绿、快绿 / 慢红。
 * 健康状态、破坏性动作、表单校验仍走状态语义(success/warning/destructive),
 * 不得经本模块 —— 两类语义混用会让「红」既是好又是坏。
 *
 * 颜色恒带第二通道(符号 `+/-`、文字标签或箭头),不单靠色相传达。
 */
export type ToneKind = 'income' | 'expense' | 'rise' | 'fall' | 'fast' | 'slow' | 'neutral'

const TONE_CLASS: Record<ToneKind, string> = {
  income: 'text-market-up',
  expense: 'text-market-down',
  rise: 'text-market-up',
  fall: 'text-market-down',
  fast: 'text-market-down',
  slow: 'text-market-up',
  neutral: 'text-muted-foreground',
}

/** 方向 → 前景类;唯一出口,页面禁自写 `text-market-*`。 */
export function toneOf(kind: ToneKind): string {
  return TONE_CLASS[kind]
}

/** 钱包/账单金额着色 = **性质方向**(URANIUM D6 令⑦改判;旧按金额正负,
 * 零元调用扣费落中性且前缀显「+」):支出族(usage/withdraw)恒 expense
 * (零元也是支出);收入族恒 income;adjust 随符号方向(零 = 中性)。
 * kind 闭集 = WalletTransactionDto['kind'](与 walletKind.amountPrefix 同律)。 */
export function amountToneOf(
  kind: 'topup' | 'adjust' | 'usage' | 'producer_income' | 'withdraw' | 'redeem',
  amount: number,
): string {
  if (kind === 'usage' || kind === 'withdraw') return toneOf('expense')
  if (kind === 'topup' || kind === 'redeem' || kind === 'producer_income') return toneOf('income')
  return toneOf(amount > 0 ? 'income' : amount < 0 ? 'expense' : 'neutral')
}
