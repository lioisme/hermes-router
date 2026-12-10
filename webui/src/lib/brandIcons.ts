/**
 * 品牌图标资产解析单源(HORIZON D6 立面 → **YTTRIUM_V1 D4.3 范式迁移**,V238,
 * 第三十八次业主后令④;取代 HORIZON D4③ 的「磁盘 SVG + `<img>`」形态)。
 *
 * 新范式 = 「除站点图标外全站品牌图标一律**内联 SVG**」—— `<use>` 引用构建期
 * 合成的单文件 sprite(`public/brand-sprite.svg`,由 `scripts/webui_sprite.mjs`
 * 从 lobe 全量池产出;`--check` 门禁三侧等值)。业主明令:「除了网站图标外的
 * 所有图标均不应当以图片的形式实现」。由此:
 *  * 旧 `import.meta.glob` 950 枚 URL 表与 `<img>` 渲染链物理删除(JS 包体同步
 *    减重:950 个 URL 字面量出包);
 *  * **未命中判定 = 键不在 `POOL_KEYS` 登记**(构建期从 lock.json 派生)—— 零
 *    网络探测、零 DOM 测量,判定即事实;
 *  * **兜底政策(V238)**:仅**模型厂商**维可回落站点图标(业主令④点名);
 *    渠道厂商 / OAuth 平台 / 客户端未命中 = 不渲染(禁他牌顶替、禁首字母方块,
 *    ICO-01 语义不变);远程 `icon_url` 通道整链退役(业主 Q4 拍板;V70 双集
 *    载体收窄为闭集 `icon_key`,后端声明面同批拆除)。
 *  * mono 档(currentColor)经内联 `<use>` 随主题文字色走 = 比 `<img>` 恒黑墨
 *    更正确;白色底衬(chip)保留给 mono 档(D23 判据:品牌色档零底衬)。
 */

/** 本站徽标与站点图标的唯一 URL(CHROMA_V1 D8;V238 下 = 唯一合法 `<img>` 图标
 *  面:站点图标本身 + 模型厂商维的未命中兜底)。
 *
 * ⚠ 模板里必须写成**绑定值** `:src="APP_LOGO_URL"`:静态 `src="/icon.svg"` 会被
 * @vue/plugin-vue 的 `transformAssetUrls` 当模块资产解析(实测在单测里抛
 * `file:///icon.svg` 且把 URL 改写),绑定值不经该变换 ⇒ DOM 里就是那个文件路径。 */
export const APP_LOGO_URL = '/icon.svg'

import { POOL_KEYS } from './poolKeys.gen'

/** 激进归一(单源):小写 + 剔除字母数字外字符。连字符归一规则(FND-2)靠它把
 *  `cloudflare-ai` 与 `cloudflareai` 认成同一枚键 —— 注意它**不会**把声明键变成
 *  另一枚品牌:上游文件名的品牌主干一律不含连字符,故 `cloudflare-ai` 判「无此资产」
 *  而非「就近认 cloudflare」(猜品牌 = 另一种二次加工)。 */
export function normalizeIconKey(s: string): string {
  return s.toLowerCase().replace(/[^a-z0-9]/g, '')
}

/** 保守 slug:小写但**保留连字符与点**(上游文件名用的正是这两种分隔符) */
function slugOf(s: string): string {
  return s.toLowerCase().replace(/[^a-z0-9.-]/g, '')
}

/** 单枚候选 → 池内命中(键登记表;变体选用已由 sprite 产线钉死 = color 优先) */
function hitOf(stem: string): { key: string, variant: 'color' | 'mono' } | undefined {
  if (!stem) return undefined
  const variant = POOL_KEYS[stem]
  return variant ? { key: stem, variant } : undefined
}

/**
 * 解析序 = `iconKey` → `entityKey`;每枚键各试「保守 slug」与「激进归一」两形。
 * 两形都要:上游确有内嵌连字符的文件名(`ai21-brand`),而声明面常有大小写/
 * 下划线混排(`DeepSeek`、`cloudflare_ai`)—— 只归一会把连字符名整批打失配,
 * 只保守则把驼峰声明打失配(业主所见「有素材却显示通用图标」的成因族)。
 */
export function poolHit(
  iconKey?: string | null,
  entityKey?: string | null,
): { key: string, variant: 'color' | 'mono' } | undefined {
  for (const candidate of [iconKey, entityKey]) {
    if (!candidate) continue
    const hit = hitOf(slugOf(candidate)) ?? hitOf(normalizeIconKey(candidate))
    if (hit) return hit
  }
  return undefined
}

