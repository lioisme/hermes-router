import { describe, expect, it } from 'vitest'

/**
 * OSMIUM_V1 D4（业主要求④）：模板内组件标签必须有导入 —— 「组件工厂」的**交付面**判据。
 *
 * 为什么必须有这条：`vue-tsc` 对模板内组件解析**零覆盖**（AGENTS.md 已在册两次）——
 * `<CardDescription>` 漏导入（LUMEN D4 照出）与 `<MessageContent>` 漏导入（本令 OS-10）
 * 都能过类型检查与构建，运行时才由 Vue 退化成「未解析组件」：DOM 里留下一个没有样式壳的
 * 自定义标签，界面少一块而**全部门禁仍绿**。这类缺陷唯一可行判据 = 静态扫描 + 真挂载断言，
 * 本文件负责前者（覆盖面），`api-keys-ingress.spec.ts` 那类真挂载用例负责后者。
 *
 * 通道选择：判据打在**编译期文本**层（导入说明符 + 模板标签），所以走 `?raw` 读原文
 * 并按字符位置切 `<script>` / `<template>` 区段（见 gate-failure-modes F15）。
 */
const SOURCES = import.meta.glob('../../**/*.vue', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>

const files = Object.entries(SOURCES).filter(([p]) => !p.includes('__tests__'))

/** Vue / vue-router 内置件（无需 import 即可在模板出现）。
 *  ⚠ 这里**只准**放框架自带名:把 `Select`/`Button` 之类注册表件混进来,
 *  判据就对「用了工厂件却没导入」这一整类失效 —— 正是本条要抓的形态。 */
const GLOBALS = new Set([
  'RouterLink',
  'RouterView',
  'Transition',
  'TransitionGroup',
  'KeepAlive',
  'Teleport',
  'Suspense',
  'BaseTransition',
  'Component',
  'Fragment',
  'Slot',
])

/** 注释必须先摘:整行 `//` 与块注释里都可能写着 `import X from '…'` 这样的示例文本,
 *  不摘就会把**真导入语句**吞进假子句(首跑即在 `ApiKeysPage.vue` 上把 SecretReveal 判成漏导入
 *  —— 一条 `// …(vue-tsc 零覆盖…)…` 注释吃掉整段,教训入 §9-D)。
 *  只摘整行与块注释,不碰行尾注释:行尾注释里不可能夹在 `import` 与 `from` 之间。 */
function stripComments(code: string): string {
  return code.replace(/^[ \t]*\/\/.*$/gm, '').replace(/\/\*[\s\S]*?\*\//g, '')
}

/** 取 script/template 两段原文（模板 = 最后一个顶层 `<template>` 块；SFC 只有一段） */
function splitSfc(code: string): { script: string, template: string } {
  const src = stripComments(code)
  const script = [...src.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/g)].map(m => m[1] ?? '').join('\n')
  // 模板内的 HTML 注释同样不得参与标签扫描(`<!-- <Foo> -->` 不是使用点)
  const template = [...src.matchAll(/<template\b[^>]*>([\s\S]*)<\/template>/g)]
    .map(m => (m[1] ?? '').replace(/<!--[\s\S]*?-->/g, ''))
    .join('\n')
  return { script, template }
}

/** script 内绑定的组件名：具名导入、默认导入（含 `import Def, { named } from` 合写形）、
 *  命名空间导入、`const PascalCase = …`，以及 `const [A, B] = createX()` 解构形
 *  （`ui/calendar` 的 DefineMonthTemplate 即此形 —— 少这一形就把上游注册表副本整片误判成孤儿）。 */
function boundNames(script: string): Set<string> {
  const names = new Set<string>()
  const add = (raw: string) => {
    const seg = raw.trim().replace(/^type\s+/, '')
    const as = seg.split(/\s+as\s+/)
    const name = (as[1] ?? as[0] ?? '').trim()
    // 形状闸:非标识符(含被吞进来的引号/换行残片)一律不入集合,
    // 否则「垃圾名恰好等于某标签」的假阴性会悄悄吃掉判据
    if (name && /^[A-Za-z_$][\w$]*$/.test(name)) names.add(name)
  }
  for (const m of script.matchAll(/import\s+([\s\S]*?)\s+from\s*['"]/g)) {
    const clause = m[1] ?? ''
    const braces = clause.match(/\{([\s\S]*)\}/)
    const head = clause.replace(/\{[\s\S]*\}/, '').replace(/,/g, '').trim()
    if (head && !head.startsWith('*')) add(head)
    for (const part of (braces?.[1] ?? '').split(',')) add(part)
  }
  for (const m of script.matchAll(/^\s*(?:const|let)\s+([A-Z][A-Za-z0-9_]*)/gm)) add(m[1] ?? '')
  for (const m of script.matchAll(/^\s*(?:const|let)\s*\[([^\]]*)\]\s*=/gm)) {
    for (const part of (m[1] ?? '').split(',')) add(part)
  }
  return names
}

/** 模板里出现的 PascalCase 标签（`<Foo>` / `<Foo attr>` / `<Foo/>`；kebab 形不计） */
function usedTags(template: string): Set<string> {
  const tags = new Set<string>()
  for (const m of template.matchAll(/<([A-Z][A-Za-z0-9_]*)[\s/>]/g)) tags.add(m[1] ?? '')
  return tags
}

function unresolvedOf(code: string): string[] {
  const { script, template } = splitSfc(code)
  const bound = boundNames(script)
  return [...usedTags(template)].filter(t => !bound.has(t) && !GLOBALS.has(t)).sort()
}

describe('模板组件导入判据 (OSMIUM D4 / OS-10)', () => {
  it('detector-self-check: 漏导入判得出、已导入与全局件不误判', () => {
    // 被禁形态:用了 <MessageContent> 却没导入(LUMEN 的 CardDescription 与本令的 OS-10 同型)
    expect(unresolvedOf('<script setup>\nimport { Message } from \'@/ui/message\'\n</script>\n<template><Message><MessageContent>x</MessageContent></Message></template>'))
      .toEqual(['MessageContent'])
    // 合法:导入齐了 / 全局注册的 RouterLink / 同文件 const 定义的局部件 / 小写原生标签
    expect(unresolvedOf('<script setup>\nimport { Message, MessageContent } from \'@/ui/message\'\nconst Card2 = null\n</script>\n<template><RouterLink><Message/><Card2/><MessageContent/><div/></RouterLink></template>'))
      .toEqual([])
    // 合法:默认导入与具名合写(`import NavSection, { type NavItem } from`),
    // 以及数组解构出的可复用模板件(`const [DefineMonth, ReuseMonth] = createReusableTemplate()`)
    expect(unresolvedOf('<script setup>\nimport NavSection, { type NavItem } from \'@/layout/NavSection.vue\'\nconst [DefineMonth, ReuseMonth] = []\n</script>\n<template><NavSection/><DefineMonth/><ReuseMonth/></template>'))
      .toEqual([])
    // 别名导入必须以**模板里的名字**为准(`import { A as B }` ⇒ 模板写 B 合法、写 A 违规)
    expect(unresolvedOf('<script setup>\nimport { Foo as Bar } from \'@/x\'\n</script>\n<template><Bar/><Foo/></template>'))
      .toEqual(['Foo'])
  })

  it('scan-domain-is-not-empty: .vue 扫描面达量级(glob 失配即红)', () => {
    expect(files.length).toBeGreaterThanOrEqual(60)
  })

  it('no-unresolved-template-components: 全仓 .vue 模板零未导入组件', () => {
    const bad = files
      .map(([p, code]) => [p.replace(/^.*\/src\//, ''), unresolvedOf(code)] as const)
      .filter(([, list]) => list.length > 0)
      .map(([p, list]) => `${p} → ${list.join(', ')}`)
    expect(bad, `模板里出现但 script 未导入/未注册的组件标签(运行时静默退化为无样式自定义元素):\n${bad.join('\n')}`).toEqual([])
  })
})
