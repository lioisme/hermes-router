import { describe, expect, it } from 'vitest'

/**
 * STACK_V1 W1c 字段可访问性门禁(A11-01 + A11-02)。
 *
 * A11-01「一槽两义」:错误文案写在 `<FieldDescription>` 里 —— 该件是描述行,
 *   不带 `role="alert"`,读屏不会在出错时播报;而它一旦被错误占用,同一位上的
 *   功能提示(单位/规则)就地消失。唯一合法的错误载体 = 官方 `<FieldError>`。
 * A11-02 标签必须关联控件:`<FieldLabel>` 缺 `for`(且 `for` 指向的 `id` 真实存在)
 *   = 点标签无反应、读屏取不到可访问名,后果等同「没有标签」。
 *
 * 判据面 = 源码结构(本件),像素/播报面 = W5 的 axe 全路由(A11-05)。
 * 扫描器自证与下限断言沿用 `kv-row.spec.ts`/`metrics.spec.ts` 两轮的在册教训:
 * glob 空命中会让「零违规」变成假绿。
 */
const SOURCES = Object.entries(
  import.meta.glob<string>(['../{pages,components,oauth}/**/*.vue', '!**/__tests__/**', '!**/ui/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)

/** `<FieldLabel …>` 起始标签(可跨行,到第一个 `>` 为止)。 */
function labelTags(src: string): string[] {
  return [...src.matchAll(/<FieldLabel\b[\s\S]*?>/g)].map(m => m[0])
}

/** `<FieldLabel …>…</FieldLabel>` 整块(非贪婪到首个闭合;D1 判据的扫描对象)。 */
function labelBlocks(src: string): string[] {
  return [...src.matchAll(/<FieldLabel\b[^>]*>[\s\S]*?<\/FieldLabel>/g)].map(m => m[0])
}

/** 禁形:描述行体内出现错误取值。体侧用 `[^<]*` 而非 `[\s\S]{0,N}?` —— 后者会越过闭合
 *  标签把**下一个元素**的 `:data-invalid="!!form.errors.x"` 读进来 ⇒ 合法描述行被判红(实测)。 */
const ERROR_IN_DESCRIPTION = /<FieldDescription[^>]*>[^<]*(?:errorMessage\(|\.errors\.)/

/** 同族的第二种形态:描述行**按有效性变色并改文案**(视觉上就承认了自己是错误位)。
 *  「红字」= `text-destructive` 与 `FieldDescription` 同现,是本页自证的判据。 */
const DESCRIPTION_TURNS_RED = /<FieldDescription[^>]*:class="[^"]*text-destructive/

describe('字段可访问性单源 (STACK_V1 A11-01 / A11-02)', () => {
  it('scan-surface-non-empty: 业务面采集非空', () => {
    expect(SOURCES.length).toBeGreaterThanOrEqual(60)
    expect(SOURCES.some(([f]) => f.endsWith('FieldError.vue'))).toBe(false)
  })

  it('a11-01-error-never-sits-in-description: 错误文案不落 FieldDescription', () => {
    const hits = SOURCES
      .filter(([, src]) => ERROR_IN_DESCRIPTION.test(src) || DESCRIPTION_TURNS_RED.test(src))
      .map(([f]) => f.split('/').pop())
    expect(hits).toEqual([])
  })

  it('a11-01-scanner-self-proof: 上一条判据能命中被禁形态', () => {
    expect(ERROR_IN_DESCRIPTION.test(`<FieldDescription>{{ form.errorMessage('name') }}</FieldDescription>`)).toBe(true)
    expect(ERROR_IN_DESCRIPTION.test(`<FieldDescription>\n  {{ form.errors.name }}\n</FieldDescription>`)).toBe(true)
    expect(ERROR_IN_DESCRIPTION.test(`<FieldDescription>{{ t('virtualModels.priceUnitPer1m') }}</FieldDescription>\n<Field :data-invalid="!!form.errors.x">`)).toBe(false)
    expect(DESCRIPTION_TURNS_RED.test(`<FieldDescription :class="invalid() ? 'text-destructive' : ''">`)).toBe(true)
    expect(DESCRIPTION_TURNS_RED.test(`<FieldDescription class="text-destructive-static">`)).toBe(false)
  })

  it('a11-02-every-label-carries-for: 每枚 FieldLabel 自带 for', () => {
    const bad = SOURCES.flatMap(([f, src]) =>
      labelTags(src).filter(t => !/\bfor=/.test(t)).map(t => `${f.split('/').pop()}: ${t.slice(0, 60)}`),
    )
    expect(bad).toEqual([])
  })

  it('a11-02-for-target-exists: 静态 for 必有同文件静态 id 承接', () => {
    const bad: string[] = []
    for (const [f, src] of SOURCES) {
      const ids = new Set([...src.matchAll(/\bid="([\w$-]+)"/g)].map(m => m[1]))
      for (const m of src.matchAll(/\bfor="([\w$-]+)"/g)) {
        if (!ids.has(m[1]))
          bad.push(`${f.split('/').pop()}: for="${m[1]}"`)
      }
    }
    expect(bad).toEqual([])
  })

  /**
   * GERMANIUM_V1 B6:`for` 悬空的**真实成因**不是「忘写 id」,而是「id 写在了吃不到它的元素上」。
   *
   * 上一条判据只查「同文件里有这枚 id」⇒ 把 `id="orders-status"` 写在 `<Select>` **根**上
   * 照样判绿(B5 实踩,a01 真机 axe `button-name` critical 才照出来)。机制:
   * reka `SelectRoot` 的 render 根是 `PopperRoot`(片段)⇒ Vue 的属性透传**静默丢弃**,
   * 那枚 id 既不在按钮上也不在隐藏 select 上 ⇒ `<Label for>` 指向不存在的元素 = 该标签
   * 对读屏与点击都不存在。唯一合法载体 = `<SelectTrigger id>`(真 `<button>`)。
   *
   * 这是「id 在册 ≠ id 可达」的类判据,与 A11-02 互补;禁形按**起始标签体**判定,
   * 不吃跨元素的内容(与 `ERROR_IN_DESCRIPTION` 同一课:`[\s\S]*?` 会越到下一个元素)。
   */
  const SELECT_ROOT_WITH_ATTRS = /<Select\b[^>]*\b(?:id|aria-label)=/
  /** 正确形态在被扫面内确有消费(空扫面与零违规在两值判据里长得一样)。 */
  const TRIGGER_ID_SITES = /<SelectTrigger\b[^>]*\bid=/

  it('a11-02-select-root-swallows-id: Select 根禁挂 id/aria-label(挂 = 静默丢失)', () => {
    const hits = SOURCES
      .filter(([, src]) => SELECT_ROOT_WITH_ATTRS.test(src))
      .map(([f]) => f.split('/').pop())
    expect(hits, '`id` 必须落 <SelectTrigger>(SelectRoot 是片段根,fallthrough 被丢)').toEqual([])
  })

  it('a11-02-scanner-self-proof: 判据能命中被禁形态且认可正确形态', () => {
    expect(SELECT_ROOT_WITH_ATTRS.test('<Select\n  id="p-kind"\n  :model-value="form.kind"\n>')).toBe(true)
    expect(SELECT_ROOT_WITH_ATTRS.test('<Select :model-value="v" :aria-label="t(\'x\')">')).toBe(true)
    // 反向不变:根上只有绑定、id 落在触发件 ⇒ 不判红
    expect(SELECT_ROOT_WITH_ATTRS.test('<Select :model-value="v">\n  <SelectTrigger id="p-kind">')).toBe(false)
    expect(TRIGGER_ID_SITES.test('<SelectTrigger\n  id="orders-status"\n  class="w-40"\n>')).toBe(true)
    // 正确形态在全仓业务面确有消费(下限 5 枚:低于此值即说明扫描面或形态本身出了问题)
    const consumers = SOURCES.filter(([, src]) => TRIGGER_ID_SITES.test(src)).length
    expect(consumers, '业务面 <SelectTrigger id> 消费位').toBeGreaterThanOrEqual(5)
  })

  /**
   * MOLYBDENUM_V1 D1(业主要求⑥):**FieldLabel 禁包裹交互控件**。
   *
   * 机理:`FieldLabel` 的注册表副本自带 `has-data-[state=checked]:bg-primary/5`
   * (暗档 `/10`)与 `border-primary/30` —— 这是 **choice-card** 语义(整卡选中的底衬);
   * 把 Checkbox/Switch/RadioGroupItem 放进它内部 = `:has` 命中 ⇒ **选中即整行染色**
   * (业主实录「登录界面『记住我』背景被高亮太丑」;产物 CSS 规则实点 + 实机计算值双证)。
   * 正解 = 控件与标签**兄弟关系**(`<Field orientation="horizontal">` + 控件 + `<FieldLabel :for>`),
   * 仓内正范本 `pages/console/UsersPage.vue`;禁回退裸 `Label`(V205/CHR-09b,本判据不替代它)。
   */
  it('d1-controls-never-wrapped-in-field-label: 控件不被 FieldLabel 包裹', () => {
    const bad = SOURCES.flatMap(([f, src]) =>
      labelBlocks(src)
        .filter(b => /<(?:Checkbox|Switch|RadioGroupItem)\b/.test(b))
        .map(b => `${f.split('/').pop()}: ${b.replace(/\s+/g, ' ').slice(0, 70)}`),
    )
    expect(bad).toEqual([])
  })

  it('d1-scanner-self-proof: 判据命中包裹形且认可兄弟形', () => {
    const wrapped = `<FieldLabel for="x" class="flex items-center">\n  <Checkbox id="x" />\n  记住我\n</FieldLabel>`
    const sibling = `<Field orientation="horizontal">\n  <Checkbox id="x" />\n  <FieldLabel for="x">记住我</FieldLabel>\n</Field>`
    const blockHas = (src: string) => labelBlocks(src).some(b => /<(?:Checkbox|Switch|RadioGroupItem)\b/.test(b))
    expect(blockHas(wrapped)).toBe(true)
    expect(blockHas(sibling)).toBe(false)
  })
})
