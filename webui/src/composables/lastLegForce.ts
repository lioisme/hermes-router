import { normalizeError } from '@/api'
import type { ApiError } from '@/api'
import { t } from '@/locales'
import { useConfirm, type ConfirmOptions } from './useConfirm'

export type LegConfirmAsk = (options: ConfirmOptions) => Promise<boolean>

/**
 * CADMIUM_V1 R9 的前端通路(历史任务书 D3,销 O-04):
 *
 * 后端在「这次操作会切断某平台模型的最后一条可服务腿」时回 409 `last_routable_leg`
 * 并附受影响模型清单;此前前端只有五语文案、没有放行路径 ⇒ 管理员唯一绕行 = 直连 API。
 * 本件补齐那半条链:先按原意图尝试 → 收到该稳定码 → 呈现**纯后果**确认框(五语
 * `common.lastLegConfirm`;既有 `errCodes.last_routable_leg` 文案面向 API 消费方、
 * 带 `force=true` 机制叙述,按机制旁白禁令不进对话框) → 确认后**同一次调用**带
 * `force=true` 重试;取消 = 原错误上抛(取消是决策,不静默吞)。
 *
 * `ask` 为可注入判据位:单测注入替身量通路(不依赖 jsdom 开弹层),页面走缺省
 * `useConfirm()`(与删除确认同一宿主,V61 单宿主纪律)。
 *
 * ⚠ **先归一再判码**:api 资源层直抛的是裸 **AxiosError**(`code='ERR_BAD_REQUEST'`),
 * `ApiError` 只在 `normalizeError`/吐司链里产生 —— 实测第一版用 `instanceof` 判 ⇒ 恒 false
 * ⇒ 409 到手却不弹确认框(真机 e2e 现场:`{instanceofApiError:false, code:ERR_BAD_REQUEST}`)。
 * `normalizeError` 是本仓唯一归一点,`recordFailure` 按签名去重 ⇒ 与页面随后的吐司归一
 * 不产生双记录。
 */
export async function withLastLegForce<T>(
  send: (force: boolean) => Promise<T>,
  /** 注入位为**整次调用**而非单个请求:单请求位会在拿到 409 之前就问一次,
   *  于是复用到 PALLADIUM V80 的那条老病 —— 上一页/上一轮残留的 `confirmState`
   *  被下一次交互直接答掉(「迟到的弹层」)。故缺省在真要用时才取。 */
  ask?: LegConfirmAsk,
): Promise<T> {
  try {
    return await send(false)
  }
  catch (raw) {
    const e: ApiError = normalizeError(raw)
    if (e.code !== 'last_routable_leg') throw e
    const confirm = ask ?? useConfirm().ask
    const ok = await confirm({ title: t('common.lastLegConfirm') })
    if (!ok) throw e
    return send(true)
  }
}
