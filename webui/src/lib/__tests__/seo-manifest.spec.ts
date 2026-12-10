/**
 * UNQUADUNIUM_V1 令①:路由清单 ⇄ vue-router 实际路由表对账。
 *
 * 服务端据 `lib/seo.ts` 决定「200 文档壳 / 真 404 / noindex」;清单漏登一条真实路由
 * = 线上把可访问页面判成 404(用户与爬虫同伤)。本门禁用 `router.getRoutes()` 的
 * 展开表反向核对,双向:
 *  * 真实路由 ⊆ 公开清单 ∪ 私有前缀 ∪ 书签跳转(否则服务端会 404 真实页面);
 *  * 公开清单 ⊆ 真实路由(否则 sitemap/文档头指向死链)。
 */
import { describe, expect, it } from 'vitest'
import router from '@/router'
import {
  KNOWN_REDIRECT_PATHS,
  PRIVATE_PREFIXES,
  SEO_ROUTES,
  isKnownDocumentPath,
  isPrivatePath,
  pathMatchesPattern,
} from '@/lib/seo'

/** catch-all 自身不承载页面身份(其子路径由 NotFoundPage 呈现)。 */
const CATCH_ALL = /pathMatch/

describe('seo route manifest', () => {
  const actual = router.getRoutes().map(r => r.path).filter(p => !CATCH_ALL.test(p))

  it('每条真实路由都必须能被服务端放行(200 或 404 语义明确)', () => {
    const missing = actual.filter(p => !isKnownDocumentPath(p) && !KNOWN_REDIRECT_PATHS.some(r => pathMatchesPattern(r, p)))
    expect(missing, `服务端会把这些真实路由判 404:\n${missing.join('\n')}`).toEqual([])
  })

  it('公开清单与不可索引页都必须是真实路由(禁 sitemap 死链)', () => {
    const declared = new Set(actual)
    const dead = SEO_ROUTES.map(r => r.path).filter(p => !declared.has(p))
    expect(dead, `清单声明了不存在的路由:\n${dead.join('\n')}`).toEqual([])
  })

  it('私有前缀不与可索引页重叠(同一路径不得既公开又治理)', () => {
    const leaked = SEO_ROUTES.filter(r => r.indexable && isPrivatePath(r.path)).map(r => r.path)
    expect(leaked).toEqual([])
    expect(PRIVATE_PREFIXES.length).toBeGreaterThan(0)
  })

  it('未知路径不放行(真 404 判据)', () => {
    expect(isKnownDocumentPath('/definitely-not-a-route')).toBe(false)
    expect(isKnownDocumentPath('/models/extra-segment')).toBe(false)
  })
})
