#!/usr/bin/env node
/**
 * seo_contract.mjs — 公开面检索元数据契约。
 *
 * 判据(任一命中 = 红):
 *   SC-01 `lib/seo.ts` 路由表非空且每条 path 在 router 源码中出现(不登记 = 404 壳)。
 *   SC-02 服务端文档腿包含 description/canonical/OG/twitter/JSON-LD 全部注入位。
 *   SC-03 服务端声明 `Vary: Accept-Language` 与 `Content-Language`。
 *   SC-04 文档壳保留 `<!--first-frame-->` 注入锚、viewport 与 color-scheme。
 *   SC-05 robots/sitemap 运行期端点仍存在。
 *
 * 用法: node scripts/validation/seo_contract.mjs [repoRoot]
 * 负控: node scripts/validation/seo_contract.mjs --self-test
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const arg = process.argv[2]
const ROOT = arg && !arg.startsWith('--')
  ? path.resolve(arg)
  : path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const read = rel => fs.readFileSync(path.join(ROOT, rel), 'utf8')

const REQUIRED_HEAD = [
  'name=\\"description\\"',
  'rel=\\"canonical\\"',
  'property=\\"og:title\\"',
  'property=\\"og:image\\"',
  'property=\\"og:locale\\"',
  'name=\\"twitter:image\\"',
  'application/ld+json',
  'rel=\\"manifest\\"',
]

export function check(sources) {
  const failures = []
  const routes = [...sources.seo.matchAll(/path:\s*'([^']+)'/g)].map(m => m[1])
  if (routes.length < 13) failures.push(`SC-01 SEO 路由表过小(${routes.length})`)
  for (const p of routes) {
    if (p.includes(':')) continue
    const registered = sources.router.includes(`'${p}'`)
      || sources.router.includes(`"${p}"`)
      || sources.surfaces.includes(`route: '${p}'`)
    if (!registered) failures.push(`SC-01 路由未在 router/publicSurfaces 登记: ${p}`)
  }
  for (const marker of REQUIRED_HEAD) {
    if (!sources.web.includes(marker)) failures.push(`SC-02 文档腿缺注入位: ${marker}`)
  }
  if (!sources.web.includes('VARY') || !sources.web.includes('Accept-Language')) {
    failures.push('SC-03 缺 Vary: Accept-Language')
  }
  if (!sources.web.includes('CONTENT_LANGUAGE')) failures.push('SC-03 缺 Content-Language')
  for (const marker of ['<!--first-frame-->', 'name="viewport"', 'name="color-scheme"']) {
    if (!sources.html.includes(marker)) failures.push(`SC-04 文档壳缺: ${marker}`)
  }
  if (!sources.web.includes('fn robots_txt') || !sources.web.includes('fn sitemap_endpoint')) {
    failures.push('SC-05 robots/sitemap 运行期端点缺失')
  }
  return failures
}

function load() {
  return {
    seo: read('webui/src/lib/seo.ts'),
    router: read('webui/src/router/index.ts'),
    surfaces: read('webui/src/lib/publicSurfaces.ts'),
    web: read('rust/interface/platform/src/web.rs'),
    html: read('webui/index.html'),
  }
}

if (process.argv.includes('--self-test')) {
  const base = load()
  const cases = [
    ['缺 og:locale', { ...base, web: base.web.replace(/og:locale/g, 'og:locale-missing') }],
    ['缺 Vary', { ...base, web: base.web.replace(/Accept-Language/g, 'X-Language') }],
    ['缺注入锚', { ...base, html: base.html.replace('<!--first-frame-->', '') }],
    ['路由表缩水', { ...base, seo: "path: '/'" }],
  ]
  let failed = 0
  for (const [name, src] of cases) {
    if (check(src).length === 0) {
      console.error(`self-test FAIL: ${name} 未变红`)
      failed += 1
    }
  }
  if (failed) process.exit(1)
  console.log('seo_contract self-test: PASS')
  process.exit(0)
}

const failures = check(load())
if (failures.length) {
  console.error(failures.join('\n'))
  console.error(`seo_contract: ${failures.length} failure(s)`)
  process.exit(1)
}
console.log('seo_contract: PASS(路由/文档头/Vary/注入锚/robots+sitemap 单源)')
