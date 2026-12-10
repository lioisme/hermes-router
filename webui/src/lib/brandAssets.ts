/**
 * 品牌色消费入口(THALLIUM_V1 D4.3/V246;NEODYMIUM_V1 N-02 正名:文件退役,
 * 访问器并入 brandAssets 消费面 = `brandAssetColor(key)` —— 禁与站点主题色
 * `brandColor` 混名;键域 = 模型厂商闭集键 = lobe 池基名)。
 *
 * 权威数据 = `brandAssets.gen.ts`(构建期由 lobe React 包 `COLOR_PRIMARY` 提取,
 * 门禁 --check 钉死);本模块是**色轨唯一消费入口** —— 图表段色(排行榜厂商维)、
 * 恒显胶囊色块、流动徽标墙色底全部经 `brandAssetColor(key)`,禁第二处直读 gen 表
 * (TH-03 forbid;两处直读 = 「图例色 ≠ 柱色」成因族复辟,MOLYBDENUM D16 教训)。
 *
 * 语义(V246):
 *  * `null` 返回值 = 「该键没有可信品牌色」—— 调用方必须回落自身色轨
 *    (图表 = `chartSeriesColor(i)` 按行固定;胶囊/墙 = 中性档);
 *  * `#000`/`#FFFFFF`(mono 标志色)在产线即标 null —— 黑柱与墨字同色、
 *    白柱与卡底同色,把它们当「品牌色」画出来是伪事实(约 140 品牌为本值);
 *  * 哨兵键(`other`/`unknown`)恒 null —— 「其它/未知」不是品牌。
 */
import { BRAND_ASSETS } from './brandAssets.gen'

/** 呈现哨兵键(未收录 / 无锚两态;禁吃品牌色 —— 榜面自 NICKEL D2 起不再单列哨兵段) */
const SENTINEL_KEYS = new Set(['other', 'unknown'])

/**
 * 模型厂商键 → 品牌色(#RRGGBB);null = 无可信色(调用方按自身色轨回落)。
 * 键即 lobe 池基名(= `ModelVendor` 闭集键 = 榜行 wire 键),零第二映射。
 */
export function brandAssetColor(key: string | null | undefined): string | null {
  const k = key?.trim() ?? ''
  if (!k || SENTINEL_KEYS.has(k)) return null
  return BRAND_ASSETS[k]?.color ?? null
}
