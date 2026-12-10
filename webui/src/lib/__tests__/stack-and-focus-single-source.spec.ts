import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * CAESIUM_V1 D3 + D7 的**载体位置**判据(结构层)。
 *
 * 两条要求各有一个「修在机制单点、错一个作用域就整类复发」的形状,其缺陷在
 * **行为层**只能靠真机量墨迹(e2e `m01 [x]/[xiv]` 与 `v04-brand` 焦点臂已在位),
 * 故本件只守「规则待在哪个容器档里 / 有没有第二份事实源」:
 *
 *  ① 卡片档(`< 46rem`)值轨生长臂必须自带右贴 —— 生长盒 + 继承格上 `start`
 *     = 值紧贴标签、右半全空(业主要求③点名的形态,27 格同一因);
 *  ② 宽档(`>= 46rem`)的 `.kv-value{flex-start}` 必须**留在宽档块内** ——
 *     它曾落在两个 `@container` 之外 ⇒ 卡片档一并生效(第二次吞掉要求③);
 *  ③ 业务面不得再手写**在用态**品牌环(V51 单源;例外逐枚登记,见 `FOCUS_EXEMPT`);
 *  ④ V51 律动规则必须**留在 CSS 分层之外**(本轮新立:同一份选择器写在 `@layer base`
 *     里时,件上自带的静态 utilities(`border-input`/`shadow-xs`)优先级更高 ⇒
 *     对 Select/Switch/组合件整片空转,只有文本输入因 `:focus-visible` 顺带命中。
 *     「规则在文件里」不等于「规则会生效」—— 作用域是它的一半生命)。
 *
 * 负控在册:② 的整块外移已被实测(还原后 `m01 [x]` 当场红 —— 见任务书 §11);
 * ④ 的还原(把律动块搬回 `@layer base`)同样当场红。
 */
const STACK_SRC = Object.values(
  import.meta.glob<string>('../../components/app/StackTable.vue', {
    eager: true, query: '?raw', import: 'default',
  }),
)[0] ?? ''

/**
 * `index.css` 原文 = **经 node:fs 读**(Vite 的 `import.meta.glob` 采不到 `.css`,
 * LUMEN §8.11 已证;而 `icon-assets.spec.ts` 早已用 `node:fs` 读 Rust 源 ⇒ 同一条合法路)。
 * 位置判据必须有原文,否则「规则被分层压住」这类缺陷结构上不可见。
 */
const CSS_SRC = readFileSync(
  // 路径式样与 `icon-assets.spec.ts` 一致(dirname + join):本仓 vitest 下
  // `new URL(相对串, import.meta.url)` 抛「The URL must be of scheme file」(实测)。
  // 层级 = `src/lib/__tests__` → `../../` → `src/assets/index.css`。
  join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'assets', 'index.css'),
  'utf-8',
)

/** 取 `@layer <name> { … }` 块体(花括号配对);块不存在返回空串。 */
function layerBlock(name: string): string {
  const head = `@layer ${name} {`
  const at = CSS_SRC.indexOf(head)
  if (at < 0) return ''
  const open = CSS_SRC.indexOf('{', at)
  let depth = 0
  for (let i = open; i < CSS_SRC.length; i++) {
    if (CSS_SRC[i] === '{') depth += 1
    else if (CSS_SRC[i] === '}') {
      depth -= 1
      if (depth === 0) return CSS_SRC.slice(open, i + 1)
    }
  }
  throw new Error('@layer 块花括号不配对')
}

const BUSINESS = Object.entries(
  // 业务面 = pages / 自研组件 / oauth 域;**不含 `components/ui/**`**(注册表副本,
  // 上游 `focus-visible:` 类正是它的原生形态 —— 扫进来等于自己判自己)
  import.meta.glob<string>([
    '../../{pages,components/app,components/console,components/account,oauth}/**/*.vue',
    '!**/__tests__/**',
  ], {
    eager: true, query: '?raw', import: 'default',
  }),
).map(([file, code]) => ({ file: file.replace(/^(?:\.\.\/)+/, ''), code }))

/**
 * 焦点环的**具名例外**(登记面,不是「这条不好过」):
 * - `ActivityHeatmap.vue` = 52×7 数据图元(非表单控件),shadcn/reka 无对应原语,
 *   键盘可达的焦点指示只能自写(OBSIDIAN V19 同源例外);
 * - `DatePicker.vue` = 无效态的**破坏性**环(`ring-destructive`),不是在用态品牌环,
 *   与 base 层律动正交。
 */
const FOCUS_EXEMPT: Record<string, string> = {
  'components/app/ActivityHeatmap.vue': '数据图元无官方原语,键盘焦点指示自写',
  'components/app/DatePicker.vue': '无效态破坏性环,与在用环正交',
  'components/app/UptimeBars.vue': '复合图元(逐桶键盘探索)无官方原语,键盘焦点指示自写',
  // ACTINIUM_V1 D7:驱动卡整卡为链接(`<a>`),不属 `[data-slot=*]` 控件族 ⇒
  // V51 的单点规则不覆盖它,焦点指示必须由本件给出(否则键盘用户无焦点反馈)。
  'components/console/DriverCard.vue': '整卡为链接(<a>),非 data-slot 控件族,V51 单点规则不覆盖',
  // UNQUADBIUM_V1 令④:提示/图标钮工厂件 = Button 体系外轻量交互原语,键盘焦点指示自写(逐枚在册)
  'components/app/HintIcon.vue': '提示钮 = 轻量工厂件,非 data-slot 控件族,焦点指示自写',
  'components/app/TooltipIconButton.vue': '图标钮 = 轻量工厂件,非 data-slot 控件族,焦点指示自写',
}

/** 取 `@container stack-table (width <|>= 46rem) { … }` 块体(逐层花括号配对)。 */
function containerBlock(breakpoint: '<' | '>='): string {
  const head = `@container stack-table (width ${breakpoint} 46rem)`
  const at = STACK_SRC.indexOf(head)
  expect(at, `堆叠档缺失:${head}`).toBeGreaterThanOrEqual(0)
  const open = STACK_SRC.indexOf('{', at)
  let depth = 0
  for (let i = open; i < STACK_SRC.length; i++) {
    if (STACK_SRC[i] === '{') depth += 1
    else if (STACK_SRC[i] === '}') {
      depth -= 1
      if (depth === 0) return STACK_SRC.slice(open, i + 1)
    }
  }
  throw new Error('容器块花括号不配对')
}

describe('堆叠档与焦点环的单一事实源 (CAESIUM D3/D7)', () => {
  it('扫描面自证:采集非空', () => {
    expect(STACK_SRC.length, 'StackTable 源码必须采到(0 = 本件空转)').toBeGreaterThan(1000)
    expect(BUSINESS.length, '业务面 .vue 采集数').toBeGreaterThanOrEqual(50)
  })

  // THULIUM_V1 令⑥'(业主 2026-10-13 追加令):卡片档缺省改「键左值右」——
  // ERBIUM D8/D9 的「键右值左」整体作废;生长臂 = 右贴(flex-end + text-align:end),
  // 左贴仅存于 `[data-kv-side='right']` 显式豁免块(零表在役)。
  // **LUTETIUM_V2 D8(令⑫,2026-10-15)**:生长臂的基尺寸改 `flex: 1 1 0`
  // (旧 `1 1 auto` = basis auto ⇒ 收缩/换行决策吃 max-content,矩阵臂不可见 ——
  // 审计 LU-32/LU-36),并补单行 + 省略三件套(令⑫ 的「自动省略」载体);
  // 键值**恒同行**由格的 `flex-wrap: nowrap` 保证(下一个用例)。
  it('卡片档：短度量两列 + 标签在上 + 值左贴（IODINE_V1 D8 令⑧）', () => {
    const card = containerBlock('<')
    expect(card, '短度量两列基宽').toContain('flex: 1 1 calc(50% - 0.5rem)')
    expect(card, '格主轴纵向').toContain('flex-direction: column')
    expect(card, '值左贴').toContain('align-items: flex-start')
    expect(card, '标签在上').toMatch(/::before \{[\s\S]*?order: -1;/)
    expect(card, '身份头列').toContain("[data-col-display='identity']")
    // 右贴只准留在首行操作带；通用指标格与旧 nowrap 形态整体退役。
    expect((card.match(/justify-content: flex-end/g) ?? []).length, '右贴唯一施力点').toBe(1)
    expect(card, '操作带右贴').toMatch(/\[data-col-display='action'\]\)[\s\S]*?justify-content: flex-end;/)
    expect(card, '旧格 flex-wrap nowrap 不得回潮').not.toContain('flex-wrap: nowrap')
  })

  it('卡片档：八型文本策略（multi 换行 / metric·mono 单行省略；ASTATINE_V1 D7）', () => {
    const card = containerBlock('<')
    expect(card, 'mono 启发式退役').not.toContain(':has(.font-mono)')
    expect(card, '删除首列身份猜测').not.toContain('firstDataIndex')
    expect(card, 'multi 完整换行').toMatch(/data-col-display='multi'\][\s\S]*?overflow-wrap: anywhere/)
    expect(card, 'identity 完整换行').toMatch(/data-col-display='identity'\][\s\S]*?overflow-wrap: anywhere/)
    expect(card, 'metric 单行省略').toMatch(/data-col-display='metric'\][\s\S]*?text-overflow: ellipsis/)
    expect(card, 'mono 单行省略').toMatch(/data-col-display='mono'\][\s\S]*?text-overflow: ellipsis/)
  })

  it('宽档:.kv-value 左贴规则只准出现一次且必须在 >=46rem 块内', () => {
    const wide = containerBlock('>=')
    expect(wide, '宽档必须持有 .kv-value 左贴规则').toContain('.kv-value')
    const occurrences = [...STACK_SRC.matchAll(/\.kv-value\s*\{/g)].length
    expect(occurrences, '.kv-value 出现两次 = 第二事实源').toBe(1)
    // 落在容器档之外 ⇒ 两档共用(旧缺陷):把宽档块挖掉后仍能见到它即为违规
    expect(STACK_SRC.replace(wide, ''), '.kv-value 落在容器档之外(两档共用)')
      .not.toMatch(/\.kv-value\s*\{/)
  })

  it('V51 律动块在无层区(写进 @layer base = 被件自带的 utilities 压掉)', () => {
    expect(CSS_SRC.length, 'index.css 原文必须读到(0 = 本例空转)').toBeGreaterThan(4000)
    const RULE = "[data-slot='input']:focus"
    expect(CSS_SRC, '律动块整体缺失').toContain(RULE)
    const base = layerBlock('base')
    expect(base.length, 'base 层块未采到 = 配对逻辑失效').toBeGreaterThan(100)
    expect(base, '律动块落在 @layer base 内 ⇒ utilities(`border-input`/`shadow-xs`)压过它')
      .not.toContain(RULE)
    // 锚点词在册(双审计 `CA-07d` 同指此词);改分层归属时必须连注释一起改
    expect(CSS_SRC, '无层纪律锚点词缺失').toContain('V51-UNLAYERED')
    // 让位面必须显式在册:无层规则优先级最高,不带这道闸就会洗掉校验红边
    expect(CSS_SRC, "缺 :not([aria-invalid='true']) 让位闸").toContain(":not([aria-invalid='true'])")
  })

  it('业务面零自写在用态品牌环(例外必须具名在册)', () => {
    const offenders: string[] = []
    const exemptHits: string[] = []
    for (const { file, code } of BUSINESS) {
      const hits = (code.match(/(?:^|[\s:'"])(?:focus|focus-visible):ring-/g) ?? []).length
      if (hits === 0) continue
      if (FOCUS_EXEMPT[file]) exemptHits.push(file)
      else offenders.push(`${file} → ${hits} 处`)
    }
    expect(offenders, `业务面自写焦点环(第三份事实源):${offenders.join('; ')}`).toEqual([])
    // 自证:登记面确实在被扫到(例外全失效时本件不得静默通过)
    expect(exemptHits.length, '例外登记未被采到 = 扫描面或登记表已漂移')
      .toBe(Object.keys(FOCUS_EXEMPT).length)
  })
})
