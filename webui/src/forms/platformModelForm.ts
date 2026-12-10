/** STACK_V1 FM-10:值轨已是 `number | undefined`(`app/NumberInput`),
 *  字符串解析轨(`usdValue` / `parseUsdInput`)随之退役 —— 本件只剩「空值语义」。 */
// COBALT_V1 D12(V352):倍率轨(`multiplierPayload`)随计价单轨化物理退役 ——
// 平台模型价格就是三价本身。

/** 价格:空 = 0(免费语义;CALIBER_V1 口径) */
export function pricePayload(input: number | undefined): number {
  return input ?? 0
}

/** LAWRENCIUM_V1 D5(令⑧):倍率:空 = 档位缺省(ROENTGENIUM TG07:normal 1× /
 *  free·test 0× —— 免费/测试由售出倍率实现最终价,不由价格改写;0 不被吞,
 *  `??` 仅收 null/undefined)。 */
export function multiplierPayload(
  input: number | undefined,
  tier: 'normal' | 'test' | 'free' = 'normal',
): number {
  return input ?? (tier === 'normal' ? 1 : 0)
}

/** 档位倍率缺省(ROENTGENIUM TG07):normal 1× / free·test 0×(免费/测试由
 *  售出倍率实现最终价;0 不是「空值」,禁 `||` 形吞零)。 */
export function tierMultiplierDefault(tier: 'normal' | 'test' | 'free' | undefined): number {
  return tier === 'normal' ? 1 : 0
}

/** 切档联动(纯函数,组件用户驱动调用;程序化回填不得触发):
 *  - 切到 free ⇒ 双倍率强制 0(免费档倍率仅 0);
 *  - 切到 test/normal ⇒ 仅当现值等于前档缺省(未手输)才换新款省,手输值保留。
 *  联动只动倍率缺省,不动价格(TG07:指标禁改写价格;倍率是档位策略面)。 */
export function tierMultiplierSwitch(
  prev: 'normal' | 'test' | 'free',
  next: 'normal' | 'test' | 'free',
  sale: number | undefined,
  purchase: number | undefined,
): { sale: number; purchase: number } {
  if (next === 'free') return { sale: 0, purchase: 0 }
  const prevDefault = tierMultiplierDefault(prev)
  const nextDefault = tierMultiplierDefault(next)
  return {
    sale: sale === undefined || sale === prevDefault ? nextDefault : sale,
    purchase: purchase === undefined || purchase === prevDefault ? nextDefault : purchase,
  }
}
