/**
 * 不可预测长值的呈现面门禁(NIOBIUM_V1 D6;不变量 V124)。
 *
 * 与 `lib/__tests__/metrics.spec.ts` 的「V25 对偶」判据分工:那条管**表内**(列档
 * 声明本身就是「这一格吃不可预测值」的自证),本条管**表外** —— Badge / `<code>` /
 * `font-mono` 位与上游错误串落点。两者合起来才是 V124 的全集。
 *
 * 为什么不做「所有裸插值一律要求载体」的全量扫描:实测该形态命中 59/63,其中绝大多数
 * 是 `statusOf(log).label`、`formatUsd(...)` 这类**有界值**(词典串与格式化数值)。
 * 把 50 条误报登记成永久豁免清单 = 判据退化成噪音(本仓在册:判据必须可失败且precision
 * 优先)。现取两臂:
 *  ① `<code>`  blanket —— 该件在本仓只承载机器标识(URL / 码 / 指纹),全量零误报;
 *  ② 词表臂 —— 表达式引用「天然不可预测」的字段名(url/uri/href/origin/domain/email/
 *     ip/username/owned_by/user_code)时必须可断。词表是**种子**而非豁免表:只随
 *     新真缺陷单调扩,不随噪音扩。
 * 三臂各带「合成样本必须被抓到」的扫描器自证 + 采集量下限(0 命中与什么都没扫到,
 * 在本仓的输出必须不同)。
 */
import { describe, expect, it } from 'vitest'

const SOURCES: Array<{ file: string, code: string }> = Object.entries(
  import.meta.glob<string>(['../{pages,components,oauth,lib}/**/*.vue', '!**/__tests__/**', '!**/ui/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
).map(([file, code]) => ({ file: file.replace(/^.*\/src\//, ''), code }))

/** 「可断」的唯一合法形态:省略件、真换行、或按需弹层载体。 */
const PROTECTED = /TruncatedText|CopyableValue|break-all|break-words|whitespace-pre-wrap|overflow-wrap/

/** 天然不可预测的字段名(种子表;理由见文件头)。 */
const UNBOUNDED = /(?:[^A-Za-z]|^)(?:url|uri|href|origin|domain|email|ip|username|owned_by|user_code)(?:[^A-Za-z]|$)/i

/** 表达式是否吃服务端/三方值(`t('…')` 与本地字面量除外)。 */
function dataDriven(expr: string): boolean {
  return !/\bt\(\s*['"`]/.test(expr) && !/^'[^']*'$/.test(expr.trim())
}

/** 抽出 `<tag …> … </tag>` 的 (attrs, 内层) 对。 */
function blocksOf(code: string, tag: string): Array<{ attrs: string, inner: string }> {
  return [...code.matchAll(new RegExp(`<${tag}\\b([^>]*)>([\\s\\S]*?)<\\/${tag}>`, 'g'))]
    .map(m => ({ attrs: m[1] ?? '', inner: m[2] ?? '' }))
}

/** 一个块内的裸插值(含子组件即视为已交呈现件处理)。 */
function bareExpressions(inner: string): string[] {
  if (/<[A-Z]/.test(inner)) return []
  return [...inner.matchAll(/\{\{([\s\S]*?)\}\}/g)].map(m => (m[1] ?? '').trim())
}

function scan(
  pick: (code: string) => Array<{ attrs: string, inner: string, where: string }>,
  filter?: (expr: string) => boolean,
): { bad: string[], examined: number } {
  const bad: string[] = []
  let examined = 0
  for (const { file, code } of SOURCES) {
    for (const b of pick(code)) {
      const exprs = bareExpressions(b.inner).filter(e => dataDriven(e) && (filter ? filter(e) : true))
      if (exprs.length === 0) continue
      examined += 1
      if (!PROTECTED.test(`${b.attrs}${b.inner}`))
        bad.push(`${file}: ${b.where} 裸值不可断 →「${exprs[0]?.slice(0, 46)}」`)
    }
  }
  return { bad, examined }
}

const asBlocks = (tag: string) => (code: string) =>
  blocksOf(code, tag).map(b => ({ ...b, where: `<${tag}>` }))

/** 任意元素:class 含 `font-mono` 的位(标签名回溯,故用整标签扫描)。 */
function monoBlocks(code: string): Array<{ attrs: string, inner: string, where: string }> {
  return [...code.matchAll(/<([a-zA-Z][\w.-]*)\b([^>]*\bclass="[^"]*font-mono[^"]*"[^>]*)>([\s\S]{0,200}?)<\/\1>/g)]
    .map(m => ({ attrs: m[2] ?? '', inner: m[3] ?? '', where: `<${m[1] ?? '?'} class="…font-mono…">` }))
}

describe('不可预测长值的呈现面(V124)', () => {
  it('扫描器自证:三臂的采集式都抓得住标准缺陷形态', () => {
    const sample = '<code class="font-mono">{{ row.upstream_url }}</code>'
    expect(bareExpressions(blocksOf(sample, 'code')[0]?.inner ?? ''), '<code> 臂采集式空转').toHaveLength(1)
    expect(UNBOUNDED.test('row.upstream_url'), '词表臂抓不住 `upstream_url`').toBe(true)
    expect(UNBOUNDED.test('m.owned_by'), '词表臂抓不住 owned_by').toBe(true)
    expect(UNBOUNDED.test('detail.user.register_ip'), '词表臂抓不住 register_ip(下划线相邻)').toBe(true)
    expect(UNBOUNDED.test('row.ipAddress'), '词表臂不得吃 ipAddress(有界形态)').toBe(false)
    expect(dataDriven('t(\'nav.usage\')'), '词典串不算服务端值').toBe(false)
    expect(dataDriven('formatUsd(row.balance)'), '格式化数值不算服务端值(有界)').toBe(true)
    expect(SOURCES.length, '扫描面为空 = 三条判据全部空转').toBeGreaterThanOrEqual(60)
  })

  it('① <code> 位禁裸不可预测值(V124 blanket)', () => {
    const { bad } = scan(asBlocks('code'))
    expect(bad, `<code> 位不可断:\n${bad.join('\n')}`).toEqual([])
    // MOLYBDENUM_V1 D5:两处手搓码芯片(邀请码/设备码)收编进单源 `CodeText`(内含
    // TruncatedText)⇒ 业务面**裸插值**的 `<code>` 位归零,采集数下限随之不可达。
    // 空转防护改**正形锚**:`<code>` 唯一合法落点 = CodeText 本体,且它必须内嵌载体
    // —— 零命中与「什么都没扫到」由此可分,且新长出的第二处 `<code>` 当场红。
    // 注释先剥(本仓在册教训:注释与被扫字面量共词 = 自触发假红)。
    const stripComments = (s: string) => s.replace(/<!--[\s\S]*?-->/g, '')
    const codeSites = SOURCES.filter(s => /<code\b/.test(stripComments(s.code))).map(s => s.file.replace(/^\.\.\//, ''))
    expect(codeSites, '业务面 `<code>` 位单源 = CodeText').toEqual(['components/app/CodeText.vue'])
    const codeText = SOURCES.find(s => s.file.endsWith('CodeText.vue'))?.code ?? ''
    expect(PROTECTED.test(codeText), 'CodeText 必须内嵌 TruncatedText(单源载体)').toBe(true)
  })

  it('② Badge / font-mono 位的词表命中值必须可断(V124 种子表)', () => {
    const hit = (e: string) => UNBOUNDED.test(e)
    const { bad, examined } = scan(code => [...asBlocks('Badge')(code), ...monoBlocks(code)], hit)
    // 下限 4 → 3(MOLYBDENUM_V1 D5):设备码裸 `<code>`(seed 词 `user_code`)收编进
    // CodeText 后,「裸位」减少 1 —— 是形态收敛的结果,不是扫描面退化(CodeText 的
    // 受护性由 ① 臂的正形锚保证)。下限仍防「零命中 = 判据空转」。
    // 3 → 2(THALLIUM_V1 D1/V-B):提供商表单内置接入点「创建态模板预览 div」与编辑态
    // 模板行合并为同一 StackTable 行(两态单实现),预览的裸 `{{ spec.url }}` font-mono
    // 位被 TruncatedText 载体吸收 —— 同为形态收敛(受护性由该行的 TruncatedText 承担),
    // 不是扫描面退化。下限仍防「零命中 = 判据空转」。
    // 2 → 1(FERRUM_V1 D3):提供商表单整链随 provider 页面族退役,仅存
    // ModelCatalogPage 的 font-mono 源 URL 位(已由 TruncatedText 受护)。
    expect(examined, '词表命中位采集数(0 = 判据空转)').toBeGreaterThanOrEqual(1)
    expect(bad, `不可预测值无声裁切:\n${bad.join('\n')}`).toEqual([])
  })

  it('③ 上游错误串走类级闸而非逐页 class(V124 机制位)', () => {
    // `AlertDescription` 是 apiErrorMessage / 上游错误本的公共落点(PlaygroundPage 的
    // sendError 即此),逐页加 class 必然漏下一处 ⇒ 修类不修点(与 PALLADIUM D9′ 的
    // anywhere 白名单同一机制)。白名单本体在 `assets/index.css`,而
    // `import.meta.glob` 采不到 .css 原文(CHROMA D8 在册)⇒ 该条钉在 shell 臂 NB-06c,
    // 这里只钉「公共落点确实存在且只有一处」的用法面。
    const hits = SOURCES
      .filter(s => /<AlertDescription[^>]*>\{\{/.test(s.code))
      .map(s => s.file)
    expect(hits.length, 'AlertDescription 裸插值位数(0 = 本判据空转;每条都由类级闸兜着)').toBeGreaterThanOrEqual(1)
  })
})
