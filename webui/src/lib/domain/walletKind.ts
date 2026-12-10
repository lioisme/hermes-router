/**
 * POLONIUM_V1 D2(令①/审计 NE-03/NE-13):**钱包流水类型的呈现单源**。
 *
 * 为什么单独成模块:同一枚 wire 枚举值要在两个界面呈现(用户面 `WalletPage` 与管理面
 * 钱包对话框 `UsersPanel`),旧形态各写一份 —— 用户面走动态键 `t('wallet.kind.'+kind)`
 * (词典缺键时静默显示原始键串),管理面走三值 `switch` 且**无 default**(遇到 `'usage'`
 * 返回 `undefined`,模板取 `.variant` 抛 TypeError ⇒ 整块对话框渲染失败,并被全局
 * errorHandler 渲染成「网络异常,请稍后重试」)。
 *
 * 本模块把「枚举值 → 词条 + 徽标变体」收敛成 **`Record<kind, …>` 穷尽映射**:后端
 * 放开一枚新枚举值时,这里会**编译失败**(而不是运行期静默),编译器就是第一道门禁;
 * 三向闭集(迁移 CHECK ⇄ TS 联合 ⇄ 五语词典)由 `scripts/validation/enum_closure.mjs` 常驻守。
 *
 * 兜底仍然保留(防御纵深:门禁漏网 / 旧客户端缓存了未来值),但兜底文案是**本地化词条**
 * (`wallet.kind.other`)而非原始键串。
 *
 * UNBIHEXIUM_V1 D5(业主令⑥):**双面词典合并** —— 旧形管理面走 `aurum.wallet.kind.*`
 * 第二份同值词典(同物二名,COPERNICIUM 锁值 spec 佐证),现收归单源 `wallet.kind.*`,
 * 第二词典与 `WalletKindSurface` 分叉一并退役。
 */
import type { MessageKey } from '@/locales'
import type { WalletTransactionDto } from '@/api'
import { formatUsd } from '../money'

export interface WalletKindVisual {
  /** 徽标变体(与 label 同源;两界面共用同一套语义色) */
  variant: 'default' | 'secondary' | 'outline'
  /** 词条键(调用方 `t(...)`;禁在渲染点拼字面量键) */
  labelKey: MessageKey
}

/** 枚举值 → 词条的**穷尽**映射(缺一枚即编译错)。 */
const LABEL_KEYS: Record<WalletTransactionDto['kind'], MessageKey> = {
  topup: 'wallet.kind.topup',
  adjust: 'wallet.kind.adjust',
  usage: 'wallet.kind.usage',
  producer_income: 'wallet.kind.producer_income',
  withdraw: 'wallet.kind.withdraw',
  // WO-153 令③:兑换码核销是**平台发放**入账(与在线充值的真金白银分域)
  redeem: 'wallet.kind.redeem',
}

/** 筛选器选项单源（UNHEXTRIUM W7）：值 + 词条键，顺序即呈现序。 */
export const WALLET_KINDS: ReadonlyArray<{ value: WalletTransactionDto['kind'], labelKey: MessageKey }> =
  (['topup', 'adjust', 'usage', 'producer_income', 'withdraw', 'redeem'] as const)
    .map(value => ({ value, labelKey: LABEL_KEYS[value] }))

/** 变体单源:入账(默认色)/ 调整(次级)/ 订阅与按次(描边语义由调用方决定) */
const VARIANTS: Record<WalletTransactionDto['kind'], WalletKindVisual['variant']> = {
  topup: 'default',
  adjust: 'secondary',
  usage: 'secondary',
  producer_income: 'default',
  withdraw: 'secondary',
  redeem: 'default',
}

const FALLBACK: MessageKey = 'wallet.kind.other'

/**
 * 取呈现(总函数:任何输入都返回可用值)。
 * `kind` 形参放宽为 `string` 是为了容纳**旧服务端/未来服务端**的未知值 —— 类型层
 * 仍以穷尽映射保证「已声明的值都有一行」。
 */
export function walletKindVisual(kind: string): WalletKindVisual {
  const labelKey = LABEL_KEYS[kind as WalletTransactionDto['kind']]
  if (!labelKey) return { variant: 'outline', labelKey: FALLBACK }
  return { variant: VARIANTS[kind as WalletTransactionDto['kind']], labelKey }
}

/** URANIUM_V1 D6(业主第九十一次令⑦):金额前缀 = **性质方向**单源 ——
 * 支出族(usage/withdraw)恒「-」(零元扣费也是支出性质,禁「+」);收入族
 * (topup/redeem/producer_income)恒「+」;adjust 随符号方向(零 = 无前缀中性)。
 * 旧形态按金额正负判前缀(`amount >= 0 ? '+'`)⇒ 零元调用扣费显「+0.00」,
 * 与资金性质相悖 —— 业主令⑦点名面。消费位 = WalletPage 流水 / UsersPanel
 * 钱包弹层(两面同源,禁第三份手拼)。 */
export function amountPrefix(kind: WalletTransactionDto['kind'], amount: number): string {
  if (kind === 'usage' || kind === 'withdraw') return '-'
  if (kind === 'topup' || kind === 'redeem' || kind === 'producer_income') return '+'
  return amount > 0 ? '+' : amount < 0 ? '-' : ''
}

/**
 * AMERICIUM_V1 D2(第九十二次业主令②):**带性质方向的金额**唯一渲染器。
 *
 * 旧形态在渲染点手拼 `amountPrefix(...) + formatUsd(amount)` ⇒ 负数金额
 * `formatUsd` 自带 `-`,前缀又出 `-`,业主所见 `--$0.00322`。本函数把
 * 「方向」与「数值」两个输入收在一处:方向由性质族决定,数值恒取绝对值。
 * 零元 usage = `-$0.00`(性质仍是支出);adjust 零 = `$0.00`(中性)。
 *
 * 消费面只准经本函数;禁在页面/组件里再拼第二份。
 */
export function formatSignedUsd(kind: WalletTransactionDto['kind'], amount: number): string {
  return `${amountPrefix(kind, amount)}${formatUsd(Math.abs(amount))}`
}
