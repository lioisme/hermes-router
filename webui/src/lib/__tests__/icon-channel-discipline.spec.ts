/**
 * 图标双池使用纪律守卫(UNTRIENNIUM_V1 令⑦⑧,2026-11-20)。
 *
 * 业主令:lobehub/icon-static-svg 仅用于 AI 领域(模型/厂商/驱动);通用功能
 * (第三方平台、群组等)禁用 lobe 池,一律用 dashboard-icons。两池通道标记由
 * 产线 `webui_sprite.mjs` 写入 `brandAssets.gen.ts` 的 `channel` 字段(单一
 * 事实源);本守卫钉死:
 *  1. dashboard 通道闭集(防静默扩面/缩面);
 *  2. 生态图鉴投影零 dashboard 键(令⑦);
 *  3. dashboard 键的字面图标消费只允许白名单文件(群组菜单;令⑧)。
 */
import { describe, expect, it } from 'vitest'
import { BRAND_ASSETS } from '../brandAssets.gen'
import { ecosystemCatalog } from '@/lib/domain/ecosystemCatalog'

const DASHBOARD_KEYS = Object.entries(BRAND_ASSETS)
  .filter(([, a]) => a.channel === 'dashboard')
  .map(([k]) => k)
  .sort()

/** 令⑧白名单:dashboard 键的字面图标消费只允许这些文件(相对 src)。 */
const LITERAL_USE_ALLOWLIST = [
  'components/layout/CommunityGroupsMenu.vue', // 群组图标(qq/telegram/linuxdo;业主钦定 dashboard 池)
]

// 全量 .vue 原文(与 design-doc-refs.spec 同一采集法;零 fs 递归)
const VUE_SOURCES = Object.entries(import.meta.glob<string>('../../**/*.vue', {
  query: '?raw',
  import: 'default',
  eager: true,
})).filter(([file]) => !file.includes('__tests__') && !file.endsWith('.spec.ts'))

describe('icon channel discipline (UNTRIENNIUM_V1 令⑦⑧)', () => {
  it('dashboard 通道闭集冻结(12 键;漂移即改判登记)', () => {
    // UNPENTENNIUM D2(令②):关于页徽标本地化 ⇒ +vue-js/tailwind/rust/sqlite
    // 四品牌(上游 svg/ 原样取回,sha256 入 lock;改判 = 本行,出处住 lock.json notes)
    expect(DASHBOARD_KEYS).toEqual([
      'apple',
      'github',
      'gitlab',
      'google',
      'google-cloud',
      'linuxdo',
      'qq',
      'rust',
      'sqlite',
      'tailwind',
      'telegram',
      'vue-js',
    ])
  })

  it('令⑦:生态图鉴投影零 dashboard 键与零派生字形键(仅 lobehub AI 生态)', () => {
    const keys = ecosystemCatalog().map((e) => e.key)
    for (const k of DASHBOARD_KEYS) {
      expect(keys, `生态图鉴不得含 dashboard 通道键 ${k}`).not.toContain(k)
    }
    expect(keys.filter(k => k.endsWith('-badge')), '派生字形键不得入图鉴').toEqual([])
    expect(keys.length).toBeGreaterThan(0)
  })

  it('令⑧:dashboard 键的字面图标消费仅限白名单文件', () => {
    const offenders: string[] = []
    for (const [file, text] of VUE_SOURCES) {
      const rel = file.split('/src/')[1] ?? file
      if (LITERAL_USE_ALLOWLIST.includes(rel)) continue
      for (const k of DASHBOARD_KEYS) {
        const re = new RegExp(`(?:icon-key|data-vendor-icon|data-vendor-wordmark|data-vendor-emblem)=["':]+${k}["']`)
        if (re.test(text)) offenders.push(`${rel} → ${k}`)
      }
    }
    expect(offenders, `dashboard 池键禁用于通用功能之外: ${offenders.join(', ')}`).toEqual([])
  })
})
