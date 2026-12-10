/**
 * 模型名 → 品牌图标键(OPAL_V1 D1 改接线:归一化函数改吃 v2 镜像)。
 *
 * 为什么派生而不是声明:模型名是管理员/上游给的自由串,给它建列 = 把「厂商归属」
 * 升格成一等公民数据,而 V9(能力无关)与 V16(订阅即目录)都要求网关不感知模型语义
 * —— 图标属呈现层事实,就近在呈现层派生。**但归属口径必须唯一**:旧实现是「前端
 * 四级阶梯(别名表 / 整键命中 / 受约束唯一前缀 / 放弃)」与后端「有序 contains 子串
 * 模式表」两套逻辑同源不同形(XENON_V1 D9 的别名表顶点独立于后端模式表),同一模型
 * 名在统计维与图标维可能归不同厂商 ⇒ 本次(令①)整座阶梯拆除,由镜像接管。
 *
 * **单一引擎(AC-01 三面同归)**:模型图标 / 统计分组(后端归因 `/api/v1/analytics/...`
 * 与排行榜 `vendor_key` 投影)/ 榜色(D9)三面同吃 `lib/modelvendor.ts` 的 `classify` ——
 * 同一个模型 id 在三处永远给同一个厂商。
 *
 * 投影规则:`classify` 输出 **wire 键** → 池键。wire 键与池资产**同名直出**
 * (79 枚真实键全部在池内,spec「wire ⇄ 池」双向对账判红;池资产若日后更名 =
 * spec 判红后此处补投影表,当前恒等投影零表);哨兵 `other`/`unknown` = 无身份
 * ⇒ 禁派生 ⇒ `undefined` ⇒ 渲染层落站点图标兜底(禁首字母方块、禁他牌顶替)。
 *
 * 未命中 ⇒ `undefined` ⇒ 渲染层落站点图标兜底。
 * 判据:`lib/__tests__/modelIcons.spec.ts`(黄金语料全条目「归因 ⇄ 图标」零分歧
 * + wire⇄池双向对账 + 锚定反例 + ModelIcon 真挂载)。
 */
import { classify } from './modelvendor'

/**
 * 家族候选键(单一引擎;返回 **wire 键** —— 池内有无此文件由
 * `lib/brandIcons.ts::poolHit` 裁定,单一住址)。未命中(含哨兵)= `undefined`。
 */
export function modelIconAssetKey(name: string | null | undefined): string | undefined {
  if (!name) return undefined
  const v = classify(name)
  if (v === 'other' || v === 'unknown') return undefined
  return v
}