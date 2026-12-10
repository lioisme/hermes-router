import { describe, expect, it } from 'vitest'

/**
 * STACK_V1 PS-03:全仓「失效」原语只剩**一处实现**。
 *
 * 改造前实测有三条同职责腿并存(`useAsyncData` 的在途记账、`stores/catalog.ts` 的
 * 版本号总线、`api/lib/invalidate.ts` 的单监听器总线)—— 台账原文的判据就是这一句,
 * 而"三套缓存/失效机制并存"正是 C-02③⑤ 的违例形态:同一份服务端事实有三种「什么时候重取」。
 *
 * 本件把判据落成可失败的形式:官方原语 `invalidateQueries(` 的**调用位**只准出现在
 * `lib/query.ts`(唯一封装 `invalidateServerState`)。业务/API 层一律经那一个入口 ——
 * 直接呼库 = 绕过前缀映射 (`catalogQueryKey`) 的第二份键拼写,正是 ST-03 空转失效的成因。
 *
 * 负控:在任一页面上补一句 `queryClient.invalidateQueries()` ⇒ 本件当场红。
 */
const SOURCES = import.meta.glob<string>('../../**/*.{ts,vue}', {
  eager: true,
  query: '?raw',
  import: 'default',
})

/** 生产面(排除 spec 与库自身)。glob 键的相对前缀随 spec 位置变化 ⇒ 只做后缀判断,
 *  不拼路径(拼错的表现为「判据扫错了目录」而非「红」,更贵)。 */
const production = new Map(
  Object.entries(SOURCES)
    .filter(([file]) => !file.includes('__tests__') && !file.endsWith('.spec.ts'))
    .map(([file, code]) => [file, code]),
)

/** 非全局:全局正则的 `lastIndex` 会在 `.test()` 循环里隔位漏判(自踩在册) */
const PRIMITIVE = /invalidateQueries\s*\(/

describe('失效原语单源 (PS-03)', () => {
  it('扫描面非空(glob 失配会让本令静默失效)', () => {
    expect(production.size).toBeGreaterThan(200)
  })

  it('唯一实现位 = lib/query.ts,其余站点一律零命中', () => {
    const hits = [...production.entries()]
      .filter(([file, code]) => PRIMITIVE.test(code) && !/(^|[/\\])query\.ts$/.test(file))
      .map(([file]) => file)
    expect(hits, `第二处失效原语:${hits.join(', ')}`).toEqual([])
  })

  it('两条已退役的自研总线不得回潮', () => {
    const backflow = [...production.entries()]
      .filter(([, code]) => /useCatalogBu[s]|dirtyPublicConfi[g]|onPublicConfigDirt[y]/.test(code))
      .map(([file]) => file)
    expect(backflow, `自研失效总线回潮:${backflow.join(', ')}`).toEqual([])
  })
})
