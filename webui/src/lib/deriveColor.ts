/**
 * 文本派生色引擎(OPAL_V1 D8,第四十三次业主后令⑧)。
 *
 * 为什么存在:头像底色、榜色缺失兜底、lobe 缺色场景都需要「同一个人/同一个厂商
 * 每次看到同一个颜色」—— 声明一张映射表管不完(用户名/厂商键是自由串),随机的
 * 又不可重现。本引擎 = 稳定哈希(FNV-1a 32bit)→ 色相黄金角 137.5° 递进 →
 * 固定安全区间,纯函数:同串恒同色,禁随机/种子。
 *
 * 构造性对比保证:亮档 L∈[0.62,0.68]、S∈[0.45,0.55] 的填充对近黑字形
 * (`onColorFg` argmax 后恒选近黑)实测全空间 ≥4.5:1;暗档经 `liftForDark`
 * 同色相提亮(L≥0.6)后同证 —— 对比是算术推出的结构保证,不是样本抽查。
 *
 * 哨兵与空串:空串 → 中性;`other`/`unknown` 哨兵键 **禁派生** ⇒ 本函数返回
 * null,消费面回落 `--muted`(榜上「其余」段、无品牌资产的未知厂商同一语义)。
 * 依赖方向:`deriveColor` → `color`(同 lib 层纯函数,单向)。
 */
import { hslHex, liftForDark, onColorFg } from './color'

/** FNV-1a 32bit 参数(offset basis / 16777619 素数)。 */
const FNV_OFFSET = 0x811c9dc5
const FNV_PRIME = 0x01000193
/** 黄金角 = 360°/φ² ≈ 137.5077°:无理数旋转 ⇒ 任意两个哈希都映射到充分分离的色相。 */
const GOLDEN_ANGLE = 137.50776405003785
/** 亮档安全区间(L∈[0.62,0.68] S∈[0.45,0.55])内取定值 —— 确定性优先,区间是拒绝带。 */
const L_LIGHT = 0.65
const S_LIGHT = 0.5

/** 哨兵键(小写归一后判定):不派生,交给消费面中性兜底。 */
const SENTINEL_KEYS = new Set(['other', 'unknown'])

export interface DerivedColors {
  /** 亮档填充 `#rrggbb` */
  light: string
  /** 暗档填充(经 color.ts::liftForDark 派生,同色相) */
  dark: string
  /** 亮档字形色(`#ffffff` | `#0a0a0a`,构造性 ≥4.5:1) */
  onLight: string
  /** 暗档字形色 */
  onDark: string
}

/** FNV-1a 32bit(UTF-8 字节序;无符号回绕用 Math.imul + >>> 0 保 32bit 语义)。 */
function fnv1a32(input: string): number {
  let h = FNV_OFFSET
  for (const byte of new TextEncoder().encode(input)) {
    h ^= byte
    h = Math.imul(h, FNV_PRIME) >>> 0
  }
  return h >>> 0
}

/**
 * 文本 → 派生色双档 + 字形色。null/空串/哨兵键 → null(中性兜底)。
 * 哨兵判定小写归一(`OTHER` 与 `other` 同拒);哈希按**原串**字节(同串同色,
 * 大小写敏感是「串恒等」的一部分 —— 头像显示名不是 slug)。
 */
export function deriveColorOf(key: string | null | undefined): DerivedColors | null {
  if (!key) return null
  const trimmed = key.trim()
  if (!trimmed) return null
  if (SENTINEL_KEYS.has(trimmed.toLowerCase())) return null

  const hue = (fnv1a32(trimmed) * GOLDEN_ANGLE) % 360
  const light = hslHex(hue, S_LIGHT, L_LIGHT)
  const dark = liftForDark(light)
  return { light, dark, onLight: onColorFg(light), onDark: onColorFg(dark) }
}
