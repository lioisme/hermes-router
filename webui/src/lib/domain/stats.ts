/**
 * 描述统计纯函数单源(HORIZON_V1 D8,REQ-06/V-8):活跃度「账号自身分布分位」
 * 分级唯一依赖。禁第二套分位实现(与 TrendChart 的 log1p 同属跨组件共享数学语汇)。
 */

/**
 * 线性插值分位(Type 7,R/NumPy 缺省定义):`h = (n − 1) · p`,结果在相邻
 * 次序统计量之间线性插值。
 *
 * 契约:
 * - `sorted` 必须为**升序**(调用方保证;本函数不重排,便于调用方 O(n log n)
 *   排序一次后复用多个分位);
 * - `p` 钳制到 [0,1](越界不抛错,语义 = 0/1 端点);
 * - 空数组返回 0(调用方 = 「无样本 → 无分布上下文」回落语义)。
 */
export function quantile(sorted: number[], p: number): number {
  const n = sorted.length
  if (n === 0) return 0
  const clamped = Math.min(1, Math.max(0, p))
  const h = (n - 1) * clamped
  const lo = Math.floor(h)
  const hi = Math.ceil(h)
  const a = sorted[lo]!
  const b = sorted[hi]!
  return a + (h - lo) * (b - a)
}
