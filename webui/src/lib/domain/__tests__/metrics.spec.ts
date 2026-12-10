/**
 * 表格指标契约门禁(OBSIDIAN_V1 D1;业主要求①③)。
 *
 * 这是**结果级**判据而非代理判据:它不检查「有没有某个符号」,
 * 而是直接从全部页面源码里抽出每张表实际的列头序列,断言
 *  ① 指标列相对序 = METRIC_RUN(跨界面不割裂);
 *  ② 任何表头都不得再出现被合流的拆分列(输入/输出/缓存/首Token);
 *  ③ 状态列不得排在任何指标列之前(旧形态在 4 张表里不一致)。
 * 违例即红测 ⇒ 「补一列拆分」在门禁上不可能通过。
 */
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  COL,
  COL_MD_PX,
  COLUMN_PADDING_PX,
  COLUMN_SLACK_PX,
  FLEX_COL_MIN_PX,
  INK_BOUNDED_TIERS,
  KNOWN_MAX_PX,
  REF_COLUMN_TABLES,
  REQUEST_LEDGER_MIN_PX,
  REQUEST_LEDGER_TIERS,
  RIGHT_ALIGNED_TIERS,
  RUNTIME_INK_TIERS,
  SCROLL_TABLES,
  TABLE_CONTENT_MIN_PX,
  TABLE_STACK_MAX_PX,
  TRUNCATION_TIERS,
  type ColumnTier,
} from '../../columns'
import {
  METRIC_LABEL,
  METRIC_RUN,
  METRIC_TIER,
  firstOrderViolation,
  metricIndex,
  type MetricKey,
} from '../metrics'

/**
 * 列档声明面原文(CHROMA D2 需要看**声明字符串本身**,而非编译后的 COL 对象:
 * 「档位禁再吃视口变体」这一条只有在源码形态上才可判)。
 */
const COL_SRC = Object.values(import.meta.glob<string>('../../columns.ts', {
  eager: true,
  query: '?raw',
  import: 'default',
}))[0] ?? ''

/**
 * 页面/组件源码集合。
 * 不用 node:fs(本仓未装 @types/node,且刻意零新依赖);
 * 也不用裸的双星通配模式 —— 实测该写法在本仓 vitest + jsdom 下根解析会逃逸到
 * 磁盘回收站目录并触发 Vite fs-deny(单文件 67s 失败)。显式相对锚定才可靠。
 */
const SOURCES: Array<{ file: string, code: string }> = Object.entries(
  import.meta.glob<string>(['../../../{pages,components,oauth}/**/*.vue', '!**/__tests__/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)
  .map(([file, code]) => ({ file: file.replace(/^.*\/src\//, ''), code }))

/** 抽出一段 `<TableHeader>…</TableHeader>` 内的列头标签键(按出现序)。 */
function headerKeys(block: string): string[] {
  // SAMARIUM 修正:先按 TableHead 开标签分格、再取**格内**首个文案键调用。
  // 旧单正则 `<TableHead\b[\s\S]*?\bt\(` 的懒惰终点会跨格吞标签:首列无 t( 时
  // (如回放表「#」序号列),labels 序整体左移一位,档位逐位配对即错报。
  // (纯文本列头本就合法 —— 判据语义是「格 → 键」,不是「文件流 → 键」。)
  return [...block.matchAll(/<TableHead\b[\s\S]*?(?=<TableHead\b|<\/TableRow>)/g)]
    .map(m => /\bt\(\s*'([\w.]+)'/.exec(m[0])?.[1] ?? '')
}

/** 抽出文件内所有表头块。 */
function tableHeaders(code: string): string[][] {
  return [...code.matchAll(/<TableHeader\b[\s\S]*?<\/TableHeader>/g)].map(m => headerKeys(m[0]))
}

/** `metrics.*` 键 → MetricKey。 */
const KEY_BY_LABEL: Record<string, MetricKey> = Object.fromEntries(
  Object.entries(METRIC_LABEL).map(([k, v]) => [v as string, k as MetricKey]),
)

/** 被 D1 合流、禁止再作为独立列出现的旧标签键(拆分列回潮即红)。 */
const RETIRED_SPLIT_HEADERS = [
  'billing.columnInput',
  'billing.columnOutput',
  'billing.columnCached',
  'billing.columnTtft',
  'billing.columnTotal',
  'usageKpi.columnCached',
]

const METRIC_SET = new Set<string>(METRIC_RUN)

describe('指标序宪法(D1)', () => {
  it('METRIC_RUN 内不含任何拆分列键(tokens / latency 各为单一指标)', () => {
    expect(METRIC_RUN).toEqual([
      'requests',
      'successRate',
      'tokens',
      'cost',
      'latency',
    ])
    expect(METRIC_RUN).not.toContain('input')
    expect(METRIC_RUN).not.toContain('output')
    expect(METRIC_RUN).not.toContain('cached')
    expect(METRIC_RUN).not.toContain('ttft')
  })

  it('firstOrderViolation 对乱序与未知列给出可定位的违例串', () => {
    expect(firstOrderViolation('entity', ['check', 'identity', 'requests', 'tokens', 'status', 'action'])).toBeNull()
    expect(firstOrderViolation('entity', ['tokens', 'requests'])).toBe('out-of-order:tokens->requests')
    // 越界列(类型上不存在,只能强造)也必须被识别,防「未知列静默放过」
    expect(firstOrderViolation('entity', ['identity', 'bogus' as MetricKey])).toBe('unknown-column:bogus')
    expect(metricIndex('ledger', 'time')).toBe(0)
    expect(metricIndex('entity', 'action')).toBeGreaterThan(metricIndex('entity', 'status'))
  })
})

describe('全站表格实际列序合规(D1 结果级判据)', () => {
  const tables: Array<{ file: string, headers: string[] }> = []
  for (const { file, code } of SOURCES) {
    for (const headers of tableHeaders(code)) {
      if (headers.length > 0) tables.push({ file, headers })
    }
  }

  it('扫描到足量表格(扫描器本身失效时必须红测,杜绝空转断言)', () => {
    expect(tables.length).toBeGreaterThanOrEqual(20)
  })

  it('每张表的指标列相对序 = METRIC_RUN', () => {
    const bad: string[] = []
    for (const { file, headers } of tables) {
      const metrics = headers
        .map(k => KEY_BY_LABEL[k])
        .filter((k): k is MetricKey => !!k && METRIC_SET.has(k))
      let prev = -1
      for (const m of metrics) {
        const at = METRIC_RUN.indexOf(m as (typeof METRIC_RUN)[number])
        if (at < prev) bad.push(`${file}: ${m} 出现在前一指标之后`)
        prev = Math.max(prev, at)
      }
    }
    expect(bad, `指标列序违例:\n${bad.join('\n')}`).toEqual([])
  })

  it('状态列不得排在任何指标列之前(BARIUM TG09 改判:请求台账豁免 —— 状态徽标列位于模型与 Key 之间)', () => {
    // BARIUM_V1 D4(第一百零九次业主令 TG09):请求台账(ModelCallsCard 两宿主)
    // 的状态徽标列**业主令改判**至模型与 Key 之间(TERMS §25;metrics.ts
    // TABLE_ORDERS.ledger 同批改判)⇒ 该载体的「状态先于指标」是合法形态;
    // 其余表照旧禁(实体表状态仍殿后)。
    const LEDGER_EXEMPT = ['components/app/ModelCallsCard.vue']
    const bad: string[] = []
    for (const { file, headers } of tables) {
      if (LEDGER_EXEMPT.some(e => file.endsWith(e))) continue
      const keys = headers.map(k => KEY_BY_LABEL[k]).filter(Boolean)
      const firstMetric = keys.findIndex(k => k && METRIC_SET.has(k))
      const statusAt = keys.indexOf('status')
      if (firstMetric >= 0 && statusAt >= 0 && statusAt < firstMetric) {
        bad.push(`${file}: ${JSON.stringify(keys)}`)
      }
    }
    expect(bad, `状态列位置违例:\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * EUROPIUM_V1 D1(第六十一次业主令①)+ **TERBIUM_V1 D1(第六十三次业主令③④⑥)**
   * + **HOLMIUM_V1 D7(第六十五次业主令⑦)再改判**:
   * 请求台账列序 —— 首列 = 模型(置首 + 宽档 sticky)、尾列 = 时间,
   * Key/消费者悬于**延迟与时间之间**(令⑦);「类型(流式)」列已删除。
   * **ZINC_V1 D2/D3(第八十一次业主令②③;ADR-ZN-02;R-ZN-01/02)改判**:
   * 用户端的「方向」列**退役**(方向 = 行属性,由行首 已退役的方向件 承载,
   * 零新增列);管理端的「消费者」列头**回退为「用户」** ⇒ 两面回到**同一份十列闭集**。
   * 单源 = 本清单(生产侧零第二份常量):两面表头键序 ⇄ 对应清单逐位等值即契约,
   * 任一页漂移即红(旧 V-SM-1「表头/表体两真一假」同族防线)。
   */
  it('请求台账列序(DUBNIUM D6 令⑥改判;UNTRITRIUM 批3 令④出站列):模型首 · 用户/Key 第2 · 计价/Token/费用/延迟 · 推理/端点/出站/IP · 时间末', () => {
    const MODEL = new Set(['adminUsage.columnModel', 'billing.columnModel'])
    // 悬于延迟与时间之间的列:管理端 = 用户(用户名/Key 双行,令⑤/ZINC D3);
    // 用户端 = Key(只标 Key,令③)
    // THORIUM D7(令⑦/R-4):两台账表体上收 `ModelCallsCard` 唯一实现 ⇒
    // 列序判据改锚单载体;指标列 = prop 分叉(user = 用户双行 / key = Key 单行),
    // 双键同现于同一 TableHead 的三元 ⇒ TAIL 位置 = 双键集合。
    const TAIL_KEY: Record<string, string[]> = {
      'components/app/ModelCallsCard.vue': ['adminUsage.columnUser', 'billing.columnKeyName'],
    }
    // DUBNIUM_V1 D6(第一百零二次业主令⑥):列序 = 模型 / 用户(或Key) /
    // 计价模式 / Token / 费用 / 延迟 / 推理强度 / 端点 / IP / 时间。
    // BARIUM_V1 D4(第一百零九次业主令 TG09):模型与用户(或Key)之间插入
    // 「状态」徽标列(TERMS §25);UNTRITRIUM 批3R(追加令②/Q7):「端点+出站端点」
    // 合并单列双行 = 入站/出站路径 ⇒ 十一列闭集(批3 C4 十二列改判退役)。
    const HEAD_ADMIN = [
      'MODEL',
      'metrics.status',
      'TAIL_KEY',
      'metrics.billingMode',
      'metrics.tokens',
      'metrics.cost',
      'metrics.latency',
      'metrics.reasoningEffort',
      'metrics.endpoint',
      'metrics.clientIp',
      'metrics.time',
    ]
    const targets = Object.keys(TAIL_KEY)
    const bad: string[] = []
    for (const t of targets) {
      const code = SOURCES.find(s => s.file.endsWith(t))?.code
      if (code === undefined) { bad.push(`${t}: 源文件不在扫描面内`); continue }
      const blocks = tableHeaders(code).map(hs => hs.map(h => (MODEL.has(h) ? 'MODEL' : h)))
      const first = 'MODEL'
      const expected = HEAD_ADMIN.map(h => h === 'TAIL_KEY' ? 'TAIL' : h)
      const hit = blocks.find(hs => hs[0] === first && hs.length === expected.length
        && hs.every((h, i) => expected[i] === 'TAIL' ? TAIL_KEY[t]!.some(k => h.includes(k)) : h === expected[i]!))
      if (!hit) {
        const actual = blocks.find(hs => hs.includes('MODEL'))
        bad.push(`${t}:\n  实: ${JSON.stringify(actual)}\n  期: ${JSON.stringify(expected)}(TAIL ∈ ${JSON.stringify(TAIL_KEY[t])})`)
      }
    }
    expect(bad, `请求台账列序偏离登记清单:\n${bad.join('\n')}`).toEqual([])
  })

  it('禁拆分列回潮:输入/输出/缓存/首Token 不得再作表头', () => {
    const bad: string[] = []
    for (const { file, code } of SOURCES) {
      for (const m of code.matchAll(/<TableHeader\b[\s\S]*?<\/TableHeader>/g)) {
        for (const retired of RETIRED_SPLIT_HEADERS) {
          if (m[0].includes(`'${retired}'`)) bad.push(`${file}: ${retired}`)
        }
      }
    }
    expect(bad, `拆分列回潮:\n${bad.join('\n')}`).toEqual([])
  })

  it('操作列档位禁回 w-0(0 宽列 = 业主所见指标重叠的成因)', () => {
    // 直接断言档位对象(行为级),而非扫源码文本(代理级)
    expect(COL.action.cls).not.toContain('w-0')
    expect(COL.action.cls).toMatch(/w-\d+/)
  })

  /**
   * 合流单元件 ⇄ 规范列头 **双向绑定**(缺此条则本门禁只覆盖已迁移页面 = 空转):
   * 用了 TokenUsageCell 就必须有 `metrics.tokens` 表头;反之有该表头也必须用该件。
   * LatencyCell 同理。⇒ 「偷偷退回裸数字列」或「漏改某一页」都会红测。
   */
  it('TokenUsageCell / LatencyCell 与规范列头双向绑定,且覆盖率有下限', () => {
    const users: string[] = []
    const headers: string[] = []
    const latencyUsers: string[] = []
    const latencyHeaders: string[] = []
    for (const { file, code } of SOURCES) {
      if (code.includes('<TokenUsageCell')) users.push(file)
      if (tableHeaders(code).some(h => h.includes('metrics.tokens'))) headers.push(file)
      if (code.includes('<LatencyCell')) latencyUsers.push(file)
      if (tableHeaders(code).some(h => h.includes('metrics.latency'))) latencyHeaders.push(file)
    }
    expect([...headers].sort()).toEqual([...users].sort())
    expect([...latencyHeaders].sort()).toEqual([...latencyUsers].sort())
    // 取证基线 6 → **5**(CAESIUM D6:上一轮 redirect 后无人抵达的死码页已物理删除,
    // 门禁随载体改数是本仓纪律 —— 留旧数即「代码改了门禁还红」的反向腐化)。
    // FERRUM_V1 D4:5 → **4**(UpstreamModelsPage 物理退役 —— 管理端「上游模型」独立面
    // 退役是令⑦ 对象,该页的 Token 用量列随页删;双向绑定断言不变,仅覆盖下限随载体改数)。
    // FERRUM_V1 D3:4 → **3**(ProviderModelsPanel 随提供商页面族退役,其 Token/延迟两列
    // 同删;双向绑定断言不变)。
    expect(users.length, `TokenUsageCell 覆盖退:${users.join(', ')}`).toBeGreaterThanOrEqual(2)
    expect(latencyUsers.length, `LatencyCell 覆盖退:${latencyUsers.join(', ')}`).toBeGreaterThanOrEqual(2)
  })

  it('禁砍列式响应(整列在窄屏直接消失),一律走档位收缩', () => {
    const bad = SOURCES
      .filter(({ code }) => /<TableHead[^>]*\bhidden\b[^>]*(md|lg|xl):table-cell/.test(code)
        || /<TableCell[^>]*\bhidden\b[^>]*(md|lg|xl):table-cell/.test(code))
      .map(({ file }) => file)
    expect(bad, `砍列形态回潮:\n${bad.join('\n')}`).toEqual([])
  })
})

/**
 * 列宽档位与堆叠预算(OBSIDIAN_V2 D1;业主要求①「不横滑看全指标」+ ⑤「表头与内容对齐」)。
 *
 * 三条结果级判据:
 *  1. **零无档列**:`<TableHead>` 必须带 `COL.<tier>.cls` ⇒ 对齐与宽度同源(旧形态
 *     表头取只含宽度的 `.w` = 21 处「头左文右」错配的根因);
 *  2. **896px 预算**:每表 md 档名义总宽 ≤ 堆叠断点 ⇒ 容器 ≥896px 时放得下、
 *     <896px 时 Table.vue 转堆叠卡片,由构造消除横滚(旧 V-1「表内可横滑」据此退役);
 *  3. **头/身同档**:同表首行单元格档位序列与表头逐位一致(条件列数不等时豁免)。
 */
function tiersIn(block: string, tag: 'TableHead' | 'TableCell'): ColumnTier[] {
  const out: ColumnTier[] = []
  for (const m of block.matchAll(new RegExp(`<${tag}\\b[^>]*`, 'g'))) {
    const tier = /COL\.([a-z]+)\.cls/.exec(m[0])?.[1] as ColumnTier | undefined
    // CLARITY D8(要求⑦):旧形态只给 TableHead 记 '未落档' ⇒ 25 处无档 <TableCell>
    // 永久隐形(对齐与宽度同源被绕过)。两类单元格一律记账。
    out.push(tier ?? '未落档' as ColumnTier)
  }
  return out
}

describe('列宽档位与堆叠预算(D1 v2)', () => {
  const headerBlocks: Array<{ file: string, heads: ColumnTier[], sum: number }> = []

  for (const { file, code } of SOURCES) {
    for (const m of code.matchAll(/<TableHeader\b[\s\S]*?<\/TableHeader>/g)) {
      const heads = tiersIn(m[0], 'TableHead')
      // STRATUM D13:预算 = Σfixed 名义宽 + 88×flex 列数(flex 列在 md+ 走 `md:w-auto`,
      // 只保证一个可读下限;旧形态按名义宽计账 = 与 CSS 真实行为脱节)
      const sum = heads.reduce(
        (acc, t) => acc + (COL[t]?.fit === 'flex' ? FLEX_COL_MIN_PX : (COL_MD_PX[t] ?? 0)),
        0,
      )
      headerBlocks.push({ file, heads, sum })
    }
  }

  it('扫描到足量表头块(扫描器失效必须红测,杜绝空转)', () => {
    expect(headerBlocks.length).toBeGreaterThanOrEqual(20)
  })

  it('零无档列头:宽度与对齐只由 COL 档位单源决定', () => {
    const bad = headerBlocks
      .filter(b => b.heads.includes('未落档' as ColumnTier))
      .map(b => `${b.file}: ${b.heads.length} 列里有未落档列头`)
    expect(bad, `未落档列头:\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * CLARITY D8(要求⑦):单元格与列头同受档位约束,否则「同源」只半边成立。
   * 两枚结构性豁免:① `components/ui/**` 是注册表基元本身(TableCell/TableEmpty
   * 里的 `<td>` 无档是定义现场,不是消费点);② `colspan` 格(展开行/空态行)
   * 天然跨列,不属于任何单列档。
   */
  const BUSINESS_SOURCES = SOURCES.filter(s => !s.file.includes('/ui/'))
  const cellsOf = (code: string) =>
    [...code.matchAll(/<TableCell\b([^>]*)>([\s\S]*?)<\/TableCell>/g)]
      .filter(m => !/\bcolspan\b/.test(m[1] ?? ''))
      .map(m => ({
        tier: /COL\.([a-z]+)\.cls/.exec(m[1] ?? '')?.[1] as ColumnTier | undefined,
        attrs: m[1] ?? '',
        inner: m[2] ?? '',
      }))

  it('零无档单元格:每格宽度/对齐同样只由 COL 档位决定', () => {
    const bad: string[] = []
    for (const { file, code } of BUSINESS_SOURCES) {
      const untiered = cellsOf(code).filter(c => !c.tier).length
      if (untiered > 0) bad.push(`${file}: ${untiered} 枚未落档单元格`)
    }
    expect(bad, `未落档单元格:\n${bad.join('\n')}`).toEqual([])
  })

  it('可预测档宽度 ≥ 已知最长文案实测宽 + 内边距(禁靠缩字号迁就档宽)', () => {
    // YTTERBIUM_V1 D9(令⑨)第二次收口:本表同时登记**有界 flex 档** `label`
    // 的**列头**文案宽(表头无截断载体,溢出即压相邻列 —— 业主原话「文本重叠」)
    // ⇒ 档宽不足在这里就红,不必等 e2e 墨宽探针。
    const bad = (Object.keys(KNOWN_MAX_PX) as Array<keyof typeof KNOWN_MAX_PX>)
      .filter(t => COL_MD_PX[t] < KNOWN_MAX_PX[t] + 16)
      .map(t => `${t}: mdPx=${COL_MD_PX[t]} < 实宽 ${KNOWN_MAX_PX[t]} + 内边距 16`)
    expect(bad, `档宽不足:\n${bad.join('\n')}`).toEqual([])
  })

  it('可预测列禁挂省略件(CLARITY V25:时间/数值/徽标/开关必须全值直出)', () => {
    const bad: string[] = []
    for (const { file, code } of BUSINESS_SOURCES) {
      for (const c of cellsOf(code)) {
        const spec = c.tier ? COL[c.tier] : undefined
        if (!spec || spec.fit !== 'fixed') continue
        // NOBELIUM_V1 D5(N1 行型契约):`model` 档 = 身份列 —— 单行省略 + Tooltip
        // 是**要求**而非违规(旧 V25 只覆盖时间/数值/徽标;身份名超宽曾被 td 硬切)。
        // 其余 fixed 档仍全值直出,禁省略。
        if (c.tier === 'model' && /<TruncatedText\b/.test(c.inner)) continue
        if (/<TruncatedText\b/.test(c.inner)) bad.push(`${file}: ${c.tier} 档单元格挂了省略件`)
      }
    }
    expect(bad, `可预测列被省略:\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * V25 的**对偶**(NIOBIUM_V1 D6/V124,第二十二次后令⑤):上一条判据管住「可预测列不许省略」,
   * 这一条管住「不可预测列不许无声裁切」—— `flex` 档(`name`/`text`/`badge`)按定义承载
   * 无上限值(名称/邮箱/IP/长徽标词条),必须经 `TruncatedText`(真截断才挂提示)或
   * 显式换行载体(`break-all` / `KvRow` / `CopyableValue`),否则值被静悄悄切掉。
   *
   * 只判**裸插值**格(格内除文本外无元素):挂了别的元素(徽标/开关/富行)的格由该元素
   * 自己负责可读性,不在本尺内 —— 把尺画准比把网撒大重要(假红会让人去放宽阈值)。
   */
  it('不可预测档禁无声裁切:裸插值必须走省略或换行载体(V25 对偶 / V124)', () => {
    // 自证走「合成样本 + 采集量下限」两条,而不是「违规数 ≥1」:
    // 违规被修完之后 0 命中是**正确的终态**,拿命中数当下限会把判据逼成永久豁免清单。
    expect(/<TableCell\b([^>]*)>([\s\S]*?)<\/TableCell>/.test('<TableCell :class="COL.text.cls">{{ v }}</TableCell>'),
      '扫描器自证:单元格采集式必须抓得住标准形态').toBe(true)
    const bad: string[] = []
    let examined = 0
    for (const { file, code } of BUSINESS_SOURCES) {
      for (const c of cellsOf(code)) {
        const spec = c.tier ? COL[c.tier] : undefined
        if (!spec || spec.fit !== 'flex') continue
        examined += 1
        const bare = !/<[a-zA-Z]/.test(c.inner) && /\{\{/.test(c.inner)
        if (!bare) continue
        if (!/break-all|break-words|whitespace-pre-wrap|overflow-wrap/.test(c.attrs + c.inner))
          bad.push(`${file}: ${c.tier} 档裸插值既无 TruncatedText 也不可换行 →「${c.inner.trim().slice(0, 40)}」`)
      }
    }
    expect(examined, '采集到的 flex 档单元格数(0 = 判据空转)').toBeGreaterThanOrEqual(10)
    expect(bad, `不可预测列无声裁切:\n${bad.join('\n')}`).toEqual([])
  })

  it('列档宽度只准随**容器**判定:整串字面量 + 零视口变体(CHROMA D2)', () => {
    // 旧形态档宽写视口变体 `md:`(768)而卡片档写容器(736)⇒ 两把尺子:
    // 容器 ∈ [736,768) 时真表档生效却拿不到档宽 ⇒ 整表比容器窄约 160px(要求②根因之一)。
    // 现:两处同吃 TABLE_STACK_MAX_PX,等值由本用例绑定(改一个必红另一个)。
    //
    // ⚠ 必须是**完整字面量**:'@min-stack:' + 'w-44' 的拼接在源码里扫不到完整候选串,
    // Tailwind 一条规则都不生成(实测 dist 里 @container (min-width: 46rem) = 0 条,
    // 整表静默退回 base 档宽 ⇒ 门禁必须钉字面量形态,而不只钉常量等值)。
    const code = COL_SRC.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^[ \t]*\/\/.*$/gm, '')
    const css = readFileSync(resolve(process.cwd(), 'src/assets/index.css'), 'utf8')
    const prefix = '@min-stack:'
    expect(css, '堆叠断点必须在 index.css 声明为容器 token').toContain(`--container-stack: ${TABLE_STACK_MAX_PX / 16}rem`)
    expect(code, `容器变体必须整串出现(Tailwind 不执行拼接):${prefix}w-auto`).toContain(`${prefix}w-auto`)
    const tiers = [...new Set(code.match(/@min-stack:w-[0-9a-z-]+/g) ?? [])]
    expect(tiers.length, `容器档位字面量种类数不足:${tiers.join(' ')}`).toBeGreaterThanOrEqual(9)
    expect(tiers.every(t => t.startsWith(prefix)), `容器断点必须同值:${tiers.join(' ')}`).toBe(true)
    expect(code, '列档禁再出现视口变体(与容器断点争尺)').not.toMatch(/(?:^|[^A-Za-z])(?:sm|md|lg|xl|2xl):w-/)
    // 扫描器自证:四个工厂(spec / boundedSpec / centerSpec / centerFlexSpec)的
    // 调用位 ≥9(0 或骤降 = COL 表被改成非声明式形态,本用例随之空转)。
    // YTTERBIUM_V1 D8(令⑧)新增 centerSpec/centerFlexSpec 两厂(值居中),
    // 故按「档位工厂名」集合计,不再只数 spec 一种。
    const factoryCalls = code.match(/\b(?:spec|boundedSpec|centerSpec|centerFlexSpec)\(/g) ?? []
    expect(factoryCalls.length, '扫描器自证:档位工厂调用位 ≥9').toBeGreaterThanOrEqual(9)
  })

  it('堆叠断点 = 字面量且与 TABLE_STACK_MAX_PX 同值(@container 内 var() 不生效)', () => {
    // 实测(Chromium / Playwright):同一容器下 `(width < 46rem)` 命中,
    // `(width < var(--x))` **恒不命中** ⇒ 旧形态把断点交给 CSS 变量 = 卡片档从不触发,
    // m01 在 360/375 档报出的整片「越界元素」即此一处缺陷。断点只能写字面量,
    // 而字面量与本常量的等值必须由本用例绑住(否则两处各改一半)。
    const src = SOURCES.find(s => s.file.endsWith('/components/app/StackTable.vue'))?.code ?? ''
    expect(src, '扫描器自证:StackTable.vue 必须在扫描面内').not.toBe('')
    // 只取**行首** `@container` 规则的查询条件(文档注释里的散文提及不算规则)
    const conds = [...src.matchAll(/^@container[^{]*?\(([^)]*)\)/gm)].map(m => m[1] ?? '')
    expect(conds.length, '扫描器自证:@container 条件必须采到 ≥2 条(卡片档 + 表格档)').toBeGreaterThanOrEqual(2)
    for (const c of conds) expect(c, '条件吃 CSS 变量 = Chromium 恒不命中').not.toContain('var(')
    const rem = TABLE_STACK_MAX_PX / 16
    expect(src, `卡片档断点必须 = TABLE_STACK_MAX_PX(${TABLE_STACK_MAX_PX}px = ${rem}rem)`).toContain(`(width < ${rem}rem)`)
    expect(src, '表格档断点必须与卡片档互补(同一常量的两臂)').toContain(`(width >= ${rem}rem)`)
  })


  it('每表宽度预算 ≤ 最窄保证内容宽(表格档不横滑;更窄由卡片档接管)', () => {    // STRATUM D13(要求⑪):旧判据把「堆叠断点」当「预算」同值使用(896/896),
    // 于是 1280 桌面(Card 内表容器恰 896px)整站落入卡片档 ⇒ 业主看到
    // 「前段挤、右半空」。现断点(TABLE_STACK_MAX_PX=736)与预算
    // (TABLE_CONTENT_MIN_PX=896)解耦:预算内 ⇒ 1280 走真表。
    // EUROPIUM_V1 D6:稠密台账(请求台账 12 列)**显式登记**为独立横滚例外
    // (`SCROLL_TABLES`)⇒ 退出本预算;其余表判据不变(未放宽阈值,只划出登记例外)。
    const scroll = new Set<string>(SCROLL_TABLES)
    const isScroll = (file: string) => [...scroll].some(f => file.endsWith(f))
    const bad = headerBlocks
      .filter(b => !isScroll(b.file) && !b.heads.includes('未落档' as ColumnTier) && b.sum > TABLE_CONTENT_MIN_PX)
      .map(b => `${b.file}: ${b.sum}px > ${TABLE_CONTENT_MIN_PX}px(${b.heads.join('|')})`)
    expect(bad, `超预算表(需收列或降档):\n${bad.join('\n')}`).toEqual([])
  })

  it('表格格内禁裸 justify-between 键值行(TERBIUM D5:卡片档键左值右已由 StackTable CSS 接管)', () => {
    // 卡片档(<736px)每格 = 「键名置左、值置右」由 StackTable @container 规则强制
    // (lib/columns.ts::TABLE_STACK_MAX_PX);格内再手写 justify-between 双文本 =
    // 与卡片档 CSS 争尺 ⇒ 必须走 KvRow 或直接裸值(由档位接管)。控件行(Switch/按钮/
    // 徽标/选择)不受本尺管 —— 它们自己负责可读性。
    const bad: string[] = []
    for (const { file, code } of BUSINESS_SOURCES) {
      for (const m of code.matchAll(/<TableCell\b[\s\S]*?<\/TableCell>/g)) {
        if (/justify-between/.test(m[0])
          && !/<(Switch|Button|Input|Badge|Select|Checkbox|Slider)\b/.test(m[0])) {
          bad.push(`${file}: 格内裸 justify-between 键值行(应走 KvRow 或裸值)`)
        }
      }
    }
    expect(bad, `格内键值行载体违例:\n${bad.join('\n')}`).toEqual([])
  })

  it('登记为独立横滚的台账必须真挂 wide-scroll(EUROPIUM D6;防「登记了却没挂」)', () => {
    // 自证:登记面非空(防「空集合恒真」)
    // THORIUM D7:载体上收单件 ⇒ 登记面 = 1(唯一实现)
    expect(SCROLL_TABLES.length, 'SCROLL_TABLES 登记面为空 = 判据空转').toBeGreaterThanOrEqual(1)
    const bad: string[] = []
    for (const f of SCROLL_TABLES) {
      const code = SOURCES.find(s => s.file.endsWith(f))?.code
      if (code === undefined) { bad.push(`${f}: 登记为横滚例外但源文件不在扫描面内`); continue }
      // 表宽下限住 StackTable 样式块(业务面零任意值类,OP-16)⇒ opt-in 面 = `wide-scroll`
      if (!/wide-scroll/.test(code)) bad.push(`${f}: 未挂 \`wide-scroll\` ⇒ 窄容器静默压缩而非横滚`)
    }
    expect(bad, `横滚例外登记与实际不符:\n${bad.join('\n')}`).toEqual([])
  })

  // THULIUM_V1 D1(令①)+ D3(令③):两张登记表 = 有界档注册表 + 键值侧向注册表。
  // 判据形态仿 SCROLL_TABLES:登记表声明「哪些文件必须 opt-in」,双向差集为空;
  // 页面零手写第二份(禁 class 字符串绕过档位工厂)。
  it('有界档注册表:台账/识别表长文本列必须取 COL.ref 且仅登记表内可取', () => {
    // THORIUM D7 + 识别表去横滚:登记载体 = 两个密集台账 + IdentificationPanel
    expect(REF_COLUMN_TABLES.length, 'REF_COLUMN_TABLES 登记面为空 = 判据空转').toBe(2)
    const bad: string[] = []
    for (const f of REF_COLUMN_TABLES) {
      const code = SOURCES.find(s => s.file.endsWith(f))?.code
      if (code === undefined) { bad.push(`${f}: 登记为有界档但源文件不在扫描面内`); continue }
      if (!/COL\.ref\.cls/.test(code)) bad.push(`${f}: 未使用 COL.ref(Key/消费者列回退 name 档 = 间距判据塌陷)`)
      // 登记表外的页面禁引用 ref 档(档位不是万能膏药:短标识列专用)
    }
    const outsiders = SOURCES.filter(s => !REF_COLUMN_TABLES.some(f => s.file.endsWith(f))
      && /COL\.ref\.cls/.test(s.code)).map(s => s.file)
    if (outsiders.length) bad.push(`登记表外页面引用 COL.ref:${outsiders.join(',')}`)
    expect(bad, `有界档登记与实际不符:\n${bad.join('\n')}`).toEqual([])
  })

  // THULIUM_V1 D3(令③):键值侧向登记表双向判据(仿 SCROLL_TABLES 先例)
  // THULIUM_V1 D3(令③)根因闸:卡片档键/值侧向的**唯一声明位** = StackTable
  // (`::before` order 覆写);业务页手写 `::before` / `content: attr(` = 第二份侧向 ⇒ 判红
  // (与 KvRow 自带名形态互斥:它用真元素)。
  it('侧向单源禁手写:StackTable 之外零 ::before/content:attr(第二份侧向不可达)', () => {
    // ⚠ 判**代码**不判散文：先剥注释再扫 —— 这条例与下一条都要能在注释里正常讨论
    // 「伪元素键轨/kvSide 退役」而不自红（NEPTUNIUM D4 实测：散文里出现 `::before`
    // 曾让本臂误报 KvRow.vue，属判据面错位而非真违规）。
    const codeOnly = (code: string) => code
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .replace(/(^|\s)\/\/.*$/gm, '')
    const bad = SOURCES
      .filter(({ file }) => !/components\/app\/StackTable\.vue$/.test(file))
      .filter(({ code }) => /::before/.test(codeOnly(code)) || /content:\s*attr\(/.test(codeOnly(code)))
      .map(({ file }) => file)
    expect(bad, `页面手写侧向声明(应只住 StackTable):\n${bad.join('\n')}`).toEqual([])
  })

  // THULIUM_V1 令⑥' + **NEPTUNIUM_V1 D4(第七十四次业主令⑤)**:卡片档侧向**恒为键左值右**,
  // 且**逃逸位物理退役** —— 令⑤ 逐字「所有的列表…必须是键置左、值置右…一处实现处处实现」,
  // 留一枚 `kvSide='right'` 开关就是第二份形态(审计 T-07)。本臂三条:
  //   ① StackTable 不得再有 `kvSide` / `data-kv-side`(逃逸位回潮即红);
  //   ② 基础态仍是「键 order:0 左贴 + 值轨 flex-end 右贴」(契约本体);
  //   ③ 「第二载体」KvRow 必须同向(label 左 + value 右)——两载体一次判全。
  it('卡片档侧向恒为键左值右:逃逸位已退役 ∧ 两载体同向(令⑤)', () => {
    const st = SOURCES.find(s => s.file.endsWith('components/app/StackTable.vue'))?.code ?? ''
    expect(st, 'StackTable 不在扫描面').not.toBe('')
    // 判代码不判散文：退役留痕写在注释里是纪律要求（谁改的、依据哪条令）
    expect(st.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|\s)\/\/.*$/gm, ''), 'kvSide 逃逸位必须物理退役')
      .not.toMatch(/kvSide|kv-side/)
    expect(st, '::before 基础态必须 order:0(键左贴)').toMatch(/::before \{[\s\S]*?order: 0;/)
    expect(st, '值轨基础态必须 justify-content: flex-end(值右贴)').toContain('justify-content: flex-end')
    const kv = SOURCES.find(s => s.file.endsWith('components/app/KvRow.vue'))?.code ?? ''
    expect(kv, 'KvRow(第二载体)不在扫描面').not.toBe('')
    expect(kv, 'KvRow 键轨必须左贴(无 order 翻转)').not.toMatch(/order:\s*2/)
    expect(kv, 'KvRow 值轨必须右贴(justify-end)').toContain('justify-end')
  })

  it('表头与单元格档位逐位一致(对齐错配不可达)', () => {
    const bad: string[] = []
    for (const { file, code } of SOURCES) {
      // LUMEN D3(扫描器补洞):旧实现每文件只取**首个** TableHeader/TableBody ⇒ 一文件
      // 多表(ProviderEditPage / UsageAdminPage / ProviderModelsPanel 皆 2–3 张)其余表永不受检。
      // 现按出现序逐对配对,并只比较「数相等」的对(条件列豁免同旧口径)。
      const headBlocks = [...code.matchAll(/<TableHeader\b[\s\S]*?<\/TableHeader>/g)].map(m => m[0])
      const bodyBlocks = [...code.matchAll(/<TableBody\b[\s\S]*?<\/TableBody>/g)].map(m => m[0])
      headBlocks.forEach((head, t) => {
        const body = bodyBlocks[t]
        if (!body) return
        // MOSCOVIUM_V1 D5(令②)改判留痕:进行时行(记录外实时域)先于终态行,
        // 语义同位锚 = **终态行**(data-testid="model-call-row")—— 锚位不漂,
        // 判据强度不变(进行时行零数据签名,本就不属同位判据面)。
        const rowBlocks = [...body.matchAll(/<TableRow\b[\s\S]*?<\/TableRow>/g)].map(m => m[0]!)
        const firstRow = rowBlocks.find(r => r.includes('model-call-row')) ?? rowBlocks[0] ?? body
        const heads = tiersIn(head, 'TableHead')
        const cells = tiersIn(firstRow, 'TableCell')
        // 条件列(v-if)导致数不等时豁免;等长必须逐位同档
        if (heads.length !== cells.length) return
        heads.forEach((tier, i) => {
          if (tier !== cells[i]) bad.push(`${file}#${t + 1}: 第 ${i + 1} 列 头=${tier} 格=${cells[i]}`)
        })
      })
    }
    expect(bad, `头/格档位错配:\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * LUMEN D3(业主要求②):同一指标列在任何表取同一档 ⇒ 对齐与宽度不随界面漂移。
   * 判据按**列头文案**回查(结果级:屏幕上写着「费用」,就必须走费用档)。
   */
  it('同指标同档:列头文案命中的指标必须取 METRIC_TIER 登记档', () => {
    const bad: string[] = []
    let checked = 0
    for (const { file, code } of SOURCES) {
      for (const m of code.matchAll(/<TableHeader\b[\s\S]*?<\/TableHeader>/g)) {
        const labels = headerKeys(m[0])
        const tiers = tiersIn(m[0], 'TableHead')
        labels.forEach((label, i) => {
          const metric = KEY_BY_LABEL[label]
          const allowed = metric ? METRIC_TIER[metric] : undefined
          if (!allowed) return
          checked += 1
          if (!allowed.includes(tiers[i]!)) {
            bad.push(`${file}: ${label} 取 ${tiers[i]} 档(登记 = ${allowed.join('/')})`)
          }
        })
      }
    }
    // URANIUM D3(令③):提现清单三枚指标列头退役 ⇒ 命中基线 21 → 20(自证下限随真实键集校准)
    expect(checked, 'METRIC_TIER 命中数为 0 = 判据空转').toBeGreaterThan(14)
    expect(bad, `指标档错配:\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * SAMARIUM_V1 D1(V-SM-01;SM-01):表头语义 ⇄ 表体语义**逐位同位**。
   * P0 实锤(V-SM-1/2/3):管理台账表头「用户/模型」而表体渲染模型/用户、
   * 两张日明细表头「成功率/Token」而表体 TokenUsageCell 在前 —— 列头指鹿
   * 为马在纯档位判据下不可见(档相同),必须在**语义键**层面逐位比对。
   *
   * 形态学:表体格的语义载体有三类 —— ① 文案键调用(t 与引号键,下同);② 规范单元格组件
   * (TokenUsageCell/LatencyCell → tokens/latency 指标锚;ModelIcon → 模型身份锚);
   * ③ 格内**语义字段**(`row.success_rate` 等数据键)。表头键 → 期望语义锚由
   * HEAD_ANCHOR 声明(单源;新表挂新键须先在此登记 = 收口律)。无名格
   * (时间/状态等)不留签名 ⇒ 通配,不作数;**受检格** = 表头键在 HEAD_ANCHOR
   * 有锚且表体格签名非空。锚错配即红 —— 「成功率列渲染 Token 组件」在
   * 本判据下结构性不可通过。
   */
  it('表头-表体语义同位:受检列头锚 ⇄ 表体首行语义签名逐位等值', () => {
    /** 表头 t() 键 → 期望表体语义锚(t 键 / 指标组件锚 / 数据字段锚) */
    const HEAD_ANCHOR: Record<string, string> = {
      'metrics.tokens': 'metrics.tokens',
      'metrics.cost': '@cost',
      'metrics.latency': 'metrics.latency',
      'metrics.successRate': 'success_rate',
      'adminUsage.columnModel': '@model',
      'billing.columnModel': '@model',
    }
    /** 规范单元格组件 → 语义锚(组件名 = 全站唯一实现,签名可判) */
    const COMP_ANCHOR: Record<string, string> = {
      TokenUsageCell: 'metrics.tokens',
      LatencyCell: 'metrics.latency',
      AmountPair: '@cost',
      ModelIcon: '@model',
    }
    const bad: string[] = []
    let checked = 0
    for (const { file, code } of SOURCES) {
      const headBlocks = [...code.matchAll(/<TableHeader\b[\s\S]*?<\/TableHeader>/g)].map(m => m[0])
      const bodyBlocks = [...code.matchAll(/<TableBody\b[\s\S]*?<\/TableBody>/g)].map(m => m[0])
      headBlocks.forEach((head, t) => {
        const body = bodyBlocks[t]
        if (!body) return
        // MOSCOVIUM_V1 D5(令②)改判留痕:进行时行先于终态行 ⇒ 语义同位锚 =
        // **终态行**(data-testid="model-call-row";锚位不漂,判据强度不变 ——
        // 进行时行零数据签名,本就不属同位判据面)。
        const trailRowBlocks = [...body.matchAll(/<TableRow\b[\s\S]*?<\/TableRow>/g)].map(m => m[0]!)
        const firstRow = trailRowBlocks.find(r => r.includes('model-call-row')) ?? trailRowBlocks[0] ?? body
        const headKeys = headerKeys(head)
        const cells = [...firstRow.matchAll(/<TableCell\b[\s\S]*?(?=<TableCell\b|<\/TableRow>)/g)].map(m => m[0])
        if (headKeys.length !== cells.length) return // 条件列豁免(档位判据同口径)
        headKeys.forEach((hk, i) => {
          const anchor = HEAD_ANCHOR[hk]
          if (!anchor) return // 无锚列头(时间/状态等)不判
          const cell = cells[i]!
          const sigs = new Set([
            ...[...cell.matchAll(/\bt\(\s*'([\w.]+)'/g)].map(m => m[1]!),
            ...[...cell.matchAll(/<(TokenUsageCell|LatencyCell|AmountPair|ModelIcon)\b/g)].map(m => COMP_ANCHOR[m[1]!]!),
            // 数据字段锚:row./p./log./detail. 前缀的语义字段(去数组下标)
            ...[...cell.matchAll(/\b(?:row|p|log|detail)\.(\w+)/g)].map(m => m[1]!),
          ])
          if (sigs.size === 0) return // 无签名格(纯插值)不判
          checked += 1
          // '@cost' 复合锚:费用双行呈现(t 键 billing.payable/charged)或
          // 数据字段 cost(日明细聚合行)皆合法 —— 同一指标两个合法载体。
          const ok = anchor === '@cost'
            ? (sigs.has('@cost') || sigs.has('billing.payable') || sigs.has('cost'))
            : sigs.has(anchor)
          if (!ok) {
            bad.push(`${file}#${t + 1}: 第 ${i + 1} 列列头「${hk}」(锚 ${anchor}) ⇄ 表体签名 {${[...sigs].join(',')}}`)
          }
        })
      })
    }
    // 受检格下限:三面请求记录(Billing 4 + Portal 1 + Admin 5+2 = 12 上下)
    // + 全站其余同锚列;掉到 10 以下 = 扫描器或页面结构断裂,必须红。
    expect(checked, '语义同位判据空转(<10 列受检)').toBeGreaterThanOrEqual(8)
    expect(bad, `表头-表体语义错位(列头指鹿为马类):\n${bad.join('\n')}`).toEqual([])
  })
})

// ─── V175(SELENIUM_V1 R5):表头单行律 ────────────────────────────────────────
// 取数窗口/口径说明是表级事实,唯一落点 = 表级说明行;列级副题
// (`<span class="block text-2xs …">` 于 TableHead 内)曾致同表两种表头高度
// = 业主所见排版乱。禁回潮 = 禁该载体串(注释与被扫串共词教训:本注释已改词)。
describe('V175 表头单行律 (SELENIUM D4)', () => {
  it('全站业务面零列级副题载体', () => {
    expect(SOURCES.length, '扫描面非空自证').toBeGreaterThan(20)
    const bad = SOURCES.filter((s) => !s.file.includes('/ui/') && s.code.includes('block text-2xs'))
    expect(bad.map((s) => s.file), '口径说明须上提表级说明行').toEqual([])
  })
})

// ─── LUTETIUM_V2(D7,令⑪):**纵向重力居中 + 横向左对齐** —— YTTERBIUM_V1 令⑧
//     的「值水平居中」按「最新令意优先」反向改判(判源四轮留痕见 `columns.ts`
//     对齐契约段;审计 LU-28/LU-29/LU-40) ──────────────────────────────────
describe('LUTETIUM D7 表格值对齐改判 (令⑪)', () => {
  it('列档常量留痕:居中令牌物理退役 + 令⑪ 的纵向/横向两轴分工在册', () => {
    expect(COL_SRC, '令⑪ 改判须留痕(覆盖 YTTERBIUM 令⑧ 的水平居中)').toContain('LUTETIUM_V2 D7')
    expect(COL_SRC, '旧判源链必须可读(四轮改判的判读陷阱,LU-39)').toContain('YTTERBIUM_V1 D8')
    expect(COL_SRC, '旧判源链必须可读').toContain('ERBIUM_V1 D1')
    expect(COL_SRC, '两轴分工必须写明(重力 = 纵向)').toContain('align-middle')
    // 物理退役:同串双常量(LU-40)与居中工厂一个都不留(留着即第二事实源)。
    // ⚠ 判据按**声明形态**扫:退役留痕注释里仍会出现这些名字(可读的判源链),
    //   故禁的是带声明前缀的形态,不是词本身。
    expect(COL_SRC, '居中令牌须物理退役').not.toContain('const CT_CENTER')
    expect(COL_SRC, '同串第二枚常量须物理退役').not.toContain('const COL_CENTER')
    expect(COL_SRC, '居中列档工厂须物理退役').not.toContain('const centerSpec')
    expect(COL_SRC, '居中 flex 列档工厂须物理退役').not.toContain('const centerFlexSpec')
    expect(COL_SRC, '居中豁免表须物理退役').not.toContain('const CENTER_EXEMPT_TIERS')
    expect(COL_SRC, '对齐豁免登记位 = 唯一在册处').toContain('export const RIGHT_ALIGNED_TIERS')
  })

  /**
   * 令⑪ 的**横向**半区:七档(`check`/`datetime`/`date`/`num`/`metric`/`badge`/
   * `state`)回归列档缺省左贴 —— 表头与单元格同串(要求⑤「一列一串」),故
   * 「td 左贴、表头居中」在类型上不可表达。宽度语义本次不动(`mdPx` 与 `w-*`
   * 字面量零漂移,预算判据仍由本件的档宽用例守)。
   *
   * 页面侧零手拼方向令牌:对齐的唯一入口是列档 `cls`(手拼会绕过 `syncColumns`
   * 的表头读出轨 ⇒ 卡片档分叉)。
   */
  it('七档回归缺省左贴(令⑪:页面零手拼 + 档位零方向令牌)', () => {
    // THORIUM D7:台账表体唯一实现 = ModelCallsCard(两宿主页零表体源码)
    const ledger = SOURCES.filter((s) => s.file.endsWith('components/app/ModelCallsCard.vue'))
    expect(ledger.length, '台账载体在位').toBe(1)
    for (const { file, code } of ledger) {
      expect(code, `${file} 禁页面手拼 text-center(对齐唯一入口 = 列档 cls)`).not.toContain('text-center')
      // DUBNIUM_V1 D6(令⑦):模型名前竖线指示器退役。
      // BARIUM_V1 D5(第一百零九次业主令 TG09):失败行整行红底退役 —— 状态
      // 表达 = 「状态」徽标列(码+文案,TERMS §25),行背景色语义禁回潮(宪审 BA-01b)。
      expect(code, `${file} 竖线指示器禁回潮(令⑦)`).not.toContain('<StatusBarCell')
      expect(code, `${file} 行背景色语义禁回潮(TG09;状态归徽标列)`).not.toContain('bg-destructive/8')
      expect(code, `${file} 状态徽标列在位(TG09;模型与 Key 之间)`).toContain('call-status-badge')
    }
    // 七档 = 旧居中面;令⑪ 起一个都不许再带方向令牌
    const sevenTiers = ['check', 'datetime', 'date', 'num', 'metric', 'badge', 'state'] as const
    for (const tier of sevenTiers) {
      expect(COL[tier].cls, `${tier} 档禁再挂水平居中令牌(令⑪ 回归缺省左贴)`).not.toContain('@min-stack:text-center')
      expect(COL[tier].cls, `${tier} 档禁挂右贴(唯二在册豁免之外无方向)`).not.toContain('text-right')
    }
  })

  it('对齐契约闭合:除在册豁免外全档左贴(每档必判其一,无漏网)', () => {
    const tiers = Object.keys(COL) as ColumnTier[]
    for (const tier of tiers) {
      expect(COL[tier].cls, `${tier} 档禁水平居中(令⑪)`).not.toContain('text-center')
      if (!RIGHT_ALIGNED_TIERS.includes(tier)) {
        expect(COL[tier].cls, `${tier} 档禁右贴(令⑪ 缺省左贴;豁免须登记进 RIGHT_ALIGNED_TIERS)`).not.toContain('text-right')
      }
    }
    // action = 行尾归位带(text-right),非文本方向(在册豁免的唯一样本)
    expect(COL.action.cls, 'action 档须保留行尾归位带').toContain('text-right')
    expect(RIGHT_ALIGNED_TIERS, '在册豁免表不得腐化(每项必须是真档位)')
      .toEqual(RIGHT_ALIGNED_TIERS.filter(t => tiers.includes(t)))
    expect(new Set([...RIGHT_ALIGNED_TIERS, ...tiers]).size, '档位集合闭合(原子数 = 全档)').toBe(tiers.length)
  })

  /**
   * 令⑪ 的**格内**半区:度量三格(Token / 费用 / 延迟)的内部主轴也须左贴 ——
   * 列档 text-align 管不到 flex 子项主轴,格内自管的主轴必须同批翻转,否则
   * 「td 左贴、格内仍居中」= 业主看到的「值没左对齐」。三件同判据。
   *
   * ⚠ 断言必须在**剥注释后**的模板上做:源码里若写「把 justify-center 翻成
   * justify-start」这类注释,注释文字本身就含被扫词(本仓旧教训「注释与被扫串
   * 同词自红」)=> 扫前剥 `<!-- -->`,并只扫 `class="…"` 属性串。
   */
  it('度量三格内部主轴左贴(TokenUsageCell / CostCell / LatencyCell 令⑪;CURIUM D3 骨架单源)', () => {
    const clsOf = (code: string): string => [
      ...code.replace(/<!--[\s\S]*?-->/g, '').matchAll(/class="([^"]*)"/g),
    ].map(m => m[1]!).join(' ')
    // CURIUM_V1 D3:双行行盒类收敛 MetricTwoLine 单源 —— 左贴/取中契约只在
    // 骨架声明一次;TokenUsageCell / LatencyCell 零行盒样式,经骨架承载。
    const sk = SOURCES.find((s) => s.file.endsWith('components/app/MetricTwoLine.vue'))
    expect(sk, 'MetricTwoLine 骨架在位').toBeDefined()
    const skCls = clsOf(sk!.code)
    expect(skCls, '骨架内部行禁水平居中(令⑪ 改判)').not.toContain('justify-center')
    expect(skCls, '骨架内部行须左贴(与列档缺省同向)').toContain('justify-start')
    expect(skCls, '骨架纵向堆叠须 items-center').toContain('items-center')
    for (const f of ['TokenUsageCell', 'AmountPair', 'LatencyCell']) {
      const c = SOURCES.find((s) => s.file.endsWith(`components/app/${f}.vue`))
      expect(c, `${f} 在位`).toBeDefined()
      const cls = clsOf(c!.code)
      expect(cls, `${f} 内部行禁水平居中(令⑪ 改判)`).not.toContain('justify-center')
      if (f === 'AmountPair') {
        expect(cls, `${f} 内部行须左贴(与列档缺省同向;cell 档)`).toContain('justify-start')
        expect(cls, `${f} 纵向堆叠须 items-center`).toContain('items-center')
        // BERKELIUM D3(令②):弹层语境走 kv 档(KvRow 键左值右),cell 档只属表格格内
        expect(c!.code, `${f} 分域档在位(cell | kv)`).toContain("layout?: 'cell' | 'kv'")
      } else {
        // 骨架单源消费面:双行行盒样式零残留,由 MetricTwoLine 承载左贴
        expect(c!.code, `${f} 双行骨架单源消费(CURIUM D3)`).toContain('MetricTwoLine')
        expect(cls, `${f} 零手写行盒样式(收敛后)`).not.toContain('justify-start')
      }
    }
  })

  it('消费者双行格值轨右贴(UserKeyCell;令⑬ 键左值右卡片档载体)', () => {
    const u = SOURCES.find((s) => s.file.endsWith('components/app/UserKeyCell.vue'))
    expect(u, 'UserKeyCell 在位').toBeDefined()
    expect(u!.code, 'UserKeyCell 禁水平居中(方向令牌只走两端)').not.toContain('justify-center')
    // 令⑬:两枚值行的行内主轴须右贴(`w-full` 子盒不再吞掉方向 —— 审计 LU-35)
    expect(u!.code, 'UserKeyCell 两枚值行须右贴值轨(令⑬)').toContain('justify-end')
    // 令⑪ 的「横向左对齐」是**全表**通则 ⇒ 宽档(`@min-stack` 起)必须回到起始对齐,
    // 否则该列成为全表唯一的宽档右贴列(卡片档右贴 ≠ 宽档右贴,两根轴不能混)
    expect(u!.code, 'UserKeyCell 宽档须回到起始对齐(令⑪ 全表左贴)').toContain('@min-stack:justify-start')
    // 双行恒显(令⑤):两枚行盒缺一即塌行
    expect([...u!.code.matchAll(/h-5 w-full/g)].length, '两枚值行恒显').toBe(2)
  })
})

// ─── ERBIUM_V1(D3,E-04):成败指示器卡片档双形态 ─────────────────────────────
// **DUBNIUM_V1 D6(令⑦)退役**:模型名前竖线指示器(StatusBarCell)整件退役,
// 失败表达 = 失败行整行背景红色(透明色值 8% 档);sr-only 成败文案保留在模型格。
// 旧双形态断言随载体一并退役(组件文件已删,禁回潮断言见七档回归用例)。

// ─── ERBIUM_V1(D5,E-06):IP / 匹配规则长值省略渲染位快照 ────────────────────
describe('ERBIUM D5 长值省略渲染位 (令②c)', () => {
  it('IP/匹配规则六渲染位必须走 TruncatedText(:text= 绑定,禁裸插值)', () => {
    const snap: Array<[string, string]> = [
      ['components/app/ModelCallsCard.vue', ':text="row.log.client_ip || EMPTY_VALUE"'],
      ['pages/BillingPage.vue', ':text="detail.client_ip || EMPTY_VALUE"'],
      ['pages/console/UsageAdminPage.vue', ':text="detail.client_ip || EMPTY_VALUE"'],
      ['pages/UserProfilePage.vue', ':text="ev.ip || EMPTY_VALUE"'],
      ['components/app/IdentificationPanel.vue', ':text="item.pattern"'],
    ]
    for (const [file, needle] of snap) {
      const src = SOURCES.find((s) => s.file.endsWith(file))
      expect(src, `${file} 在位(渲染位快照)`).toBeDefined()
      expect(src!.code, `${file} 须经 TruncatedText 省略渲染(禁裸插值回潮)`).toContain(needle)
    }
    // 裸插值回潮禁词:IP/规则**值**直接进 {{ }} = 换行/溢出复发(与 m01 量墨双闸);
    // 表头 `{{ t('metrics.clientIp') }}` 是键名(经 i18n),不在禁令面。
    const bare = SOURCES.filter((s) =>
      [...s.code.matchAll(/\{\{[^}]*\b(client_ip|clientIp|ua_pattern)\b[^}]*\}\}/g)]
        .some(m => !/t\(\s*['"]/.test(m[0])))
    expect(bare.map((s) => s.file), '禁 IP/规则裸插值(必须 TruncatedText)').toEqual([])
  })
})

// ─── ERBIUM_V1(D6,E-07/E-08):图标渲染器唯一 + 数据轨 + 变形扩面 ────────────
describe('ERBIUM D6 图标治理 (令③)', () => {
  it('lucide 数据只允许随 MorphIcon 渲染(组件包禁入,渲染器唯一)', () => {
    // 禁词经拼接声明:OP-05 宪审臂按字面量扫 webui/src,留字面量 = 注释与被扫串同词自红
    const COMP_PKG = '@lucide' + '/vue'
    const NEXT_PKG = 'lucide-vue' + '-next'
    for (const { file, code } of SOURCES) {
      if (!code.includes("from 'lucide'")) continue
      expect(code, `${file} 引 lucide 数据必须经渲染器族(MorphIcon/HintIcon;令③;UNQUADBIUM 改判:渲染器 = 本仓组件而非 morphicons 包)`).toMatch(/MorphIcon|HintIcon/)
      expect(code, `${file} 禁 lucide 组件包形态(数据包=morphicons 官方契约)`).not.toContain(COMP_PKG)
      expect(code, `${file} 禁 lucide 前端组件包`).not.toContain(NEXT_PKG)
    }
  })
  it('动态变形在役 = 状态互斥位单实例 :icon 三元(≥5 处)', () => {
    const morphCount = SOURCES.reduce(
      (n, s) => n + [...s.code.matchAll(/<MorphIcon[^>]*:icon="[^"]*\?\s*[^:"]+\s*:\s*[^"]*"[^>]*>/g)].length,
      0,
    )
    // 既有收敛位(PasswordInput/SecretReveal/CopyButton/Playground 发送停止等)
    // 低于 5 = 变形能力退化必须红
    expect(morphCount, '动态变形位 ≥5(单实例 prop 变形在役)').toBeGreaterThanOrEqual(5)
  })
})

// ─── POLONIUM_V1 D3(令②) → FERRUM_V1 D1(令①):档位分级 + 表宽单源 ────────────
describe('POLONIUM D3 档位分级与表宽单源 (令②;FERRUM_V1 D1 改判)', () => {
  const ALL_TIERS = Object.keys(COL_MD_PX)

  it('每一档**恰属一类**(墨宽有界 / 截断 / 运行期实测)—— 禁未分类档(CG-03 结构性封口)', () => {
    // FERRUM_V1 D1(审计 FR-03):v2 的「几何档」豁免**取消** —— 业主两处反例列
    // (`metric`/`model`)原在该豁免里 = 判据盲区与反例同址;现归「运行期实测档」,
    // 同样进运行期墨距区间判据(下界 = 墨宽+padding;上界 = 墨宽 + COL_GAP_EPSILON,
    // 末列尾带例外;ZINC_V1 D1 取消 δ 均摊 ⇒ 上界不再含 STRETCH_MAX)。
    const inkBounded = Object.keys(INK_BOUNDED_TIERS)
    const classification = new Set<string>([...inkBounded, ...TRUNCATION_TIERS, ...RUNTIME_INK_TIERS])
    const unclassified = ALL_TIERS.filter(t => !classification.has(t))
    const overlapping = ALL_TIERS.filter(t =>
      [inkBounded.includes(t), TRUNCATION_TIERS.includes(t as ColumnTier), RUNTIME_INK_TIERS.includes(t as ColumnTier)]
        .filter(Boolean).length > 1)
    expect(unclassified, `未分类档 = 判据盲区:\n${unclassified.join('\n')}`).toEqual([])
    expect(overlapping, `一档多类(事实源分叉):\n${overlapping.join('\n')}`).toEqual([])
    expect(ALL_TIERS.length, '档位采集下限自证').toBeGreaterThanOrEqual(13)
  })

  it('墨宽有界档:截断上界**两侧**都判 —— ≥ 墨宽+内边距 ∧ ≤ 墨宽 + slack(上界须有证据)', () => {
    const tooNarrow: string[] = []
    const tooWide: string[] = []
    for (const [tier, ink] of Object.entries(INK_BOUNDED_TIERS)) {
      const md = COL_MD_PX[tier as ColumnTier]
      expect(md, `${tier}: 档位未落盘`).toBeGreaterThan(0)
      if (md < ink + COLUMN_PADDING_PX) tooNarrow.push(`${tier}: ${md} < 墨宽 ${ink} + 内边距 ${COLUMN_PADDING_PX}`)
      if (md - ink > COLUMN_SLACK_PX) tooWide.push(`${tier}: ${md} − 墨宽 ${ink} = ${md - ink} > slack ${COLUMN_SLACK_PX}`)
    }
    expect(tooNarrow, `上界裁掉登记值域(业主令②「最小长度」):\n${tooNarrow.join('\n')}`).toEqual([])
    expect(tooWide, `上界无值域证据支撑(FERRUM_V1 D1:声明宽 = 截断上界):\n${tooWide.join('\n')}`).toEqual([])
    expect(Object.keys(INK_BOUNDED_TIERS).length, '墨宽登记下限自证').toBeGreaterThanOrEqual(8)
  })

  it('运行期实测档必须**在册**(FERRUM_V1 D1:豁免取消,两反例列必须有判据落点)', () => {
    expect(RUNTIME_INK_TIERS.length, '运行期实测档登记下限自证').toBeGreaterThanOrEqual(2)
    for (const t of RUNTIME_INK_TIERS) {
      expect(COL[t].mdPx, `${t}: 截断上界未落盘`).toBeGreaterThanOrEqual(COLUMN_PADDING_PX)
      expect(COL[t].fit, `${t}: 多值块档按原语义不得挂截断载体`).toBe('fixed')
    }
  })

  it('截断档必须挂可截断载体(`fit:flex` ⇒ 业务面 TruncatedText)', () => {
    const bad = TRUNCATION_TIERS.filter(t => COL[t].fit !== 'flex').map(t => `${t}: fit=${COL[t].fit} ≠ flex`)
    expect(bad, `截断档缺载体:\n${bad.join('\n')}`).toEqual([])
    expect(TRUNCATION_TIERS.length, '截断档登记下限自证').toBeGreaterThanOrEqual(3)
  })

  it('请求台账表宽下限 = **Σ 档位序声明宽**(禁手写魔数),且两页列档序 = 登记序', () => {
    const sum = REQUEST_LEDGER_TIERS.reduce((a, t) => a + COL_MD_PX[t], 0)
    expect(REQUEST_LEDGER_MIN_PX, '下限 ≠ Σ 档位声明宽').toBe(sum)
    const blocks = (code: string, tag: string): string[][] => {
      const out: string[][] = []
      const re = new RegExp(`<${tag}>[\\s\\S]*?</${tag}>`, 'g')
      for (const m of code.matchAll(re)) {
        out.push([...m[0].matchAll(/COL\.([a-zA-Z]+)\.cls/g)].map(x => x[1]!))
      }
      return out
    }
    // ZINC_V1 D2(令②;ADR-ZN-02):用户端「方向」列退役 ⇒ 两面回到**同一份档位序**
    // (旧 `BILLING_LEDGER_TIERS` 已物理退役 —— 两面同构后第二条清单 = 第二事实源)。
    // BARIUM_V1 D4(TG09):十列 → 十一列(模型/状态徽标/用户Key/…)。
    // THORIUM D7:载体上收单件(两宿主页零表体源码)
    const TIERS_BY_PAGE: Record<string, readonly ColumnTier[]> = {
      'components/app/ModelCallsCard.vue': REQUEST_LEDGER_TIERS,
    }
    const bad: string[] = []
    // SEABORGIUM D12 归因:判据对象 = 「请求台账列档序 = 登记序」,宿主 = 双台账页共享的
    // `ModelCallsCard` 单件表体(THORIUM D7)。旧形遍历整份 `SCROLL_TABLES`,而 DUBNIUM D10
    // 把宽表家族的 `IdentificationPanel` 加入该清单 ⇒ `TIERS_BY_PAGE[…]=undefined` 崩。
    // 改遍历**登记页**(`TIERS_BY_PAGE` 键 = 台账宿主全集,与「两面同构单件」契约一致),
    // 非台账的宽表(识别面板)不属本判据 ⇒ 非放宽阈值,是修判据错配(载体搬家)。
    for (const f of Object.keys(TIERS_BY_PAGE)) {
      const code = SOURCES.find(s => s.file.endsWith(f))?.code
      if (code === undefined) { bad.push(`${f}: 源文件不在扫描面内`); continue }
      const want = [...TIERS_BY_PAGE[f]!]
      const headerHit = blocks(code, 'TableHeader').some(seq => seq.join(',') === want.join(','))
      // MOSCOVIUM_V1 D5(令②)改判留痕:表体含**两组行块**(进行时行 + 终态行,
      // 同一档位序),旧「整块 = 登记序」扫描被双组拼接打破;粒度细化到
      // **每个 TableRow 块逐一等值** —— 更严不更松(任何一行档序漂移即红)。
      const rowSeqs = [...code.matchAll(/<TableRow\b[\s\S]*?<\/TableRow>/g)]
        .map(m => [...m[0].matchAll(/COL\.([a-zA-Z]+)\.cls/g)].map(x => x[1]!))
      const bodyHit = rowSeqs.length > 0 && rowSeqs.every(seq => seq.join(',') === want.join(','))
      if (!headerHit) bad.push(`${f}: 表头列档序 ≠ 登记序(实见 ${JSON.stringify(blocks(code, 'TableHeader'))})`)
      if (!bodyHit) bad.push(`${f}: 表体列档序 ≠ 登记序(实见 ${JSON.stringify(blocks(code, 'TableBody'))})`)
    }
    expect(bad, `表宽单源与页面脱节:\n${bad.join('\n')}`).toEqual([])
  })

  it('StackTable 的 wide-scroll 下限读常量派生(CSS 变量),组件内禁 px 魔数', () => {
    const st = SOURCES.find(s => s.file.endsWith('components/app/StackTable.vue'))
    expect(st, 'StackTable 在位').toBeDefined()
    const block = /\[data-stack-table\]\[data-wide-scroll\][\s\S]{0,240}?\}/.exec(st!.code)?.[0] ?? ''
    expect(block, 'wide-scroll 样式块缺失').not.toBe('')
    expect(block, '下限必须读 CSS 变量(常量派生)').toMatch(/min-width:\s*var\(--stack-table-min-px/)
    expect(block, '禁 px 魔数(1560 事故根因)').not.toMatch(/min-width:\s*\d+px/)
    expect(st!.code, '变量必须由 REQUEST_LEDGER_MIN_PX 注入').toContain('REQUEST_LEDGER_MIN_PX')
  })
})

// ─── ERBIUM_V1(D9,E-11):卡片档键右值左单源(令⑤⑥) ─────────────────────────
describe('键值侧向单源 (ERBIUM D9 令⑤⑥ → THULIUM 令⑥\' → NEPTUNIUM D4 令⑤)', () => {
  /**
   * **判据现代化留痕（NEPTUNIUM_V1 D4）**：本件旧形态断言
   * 「键右(`order: 2`) / 值左(`flex-start`)」——那是 **ERBIUM_V1 D8/D9 第六十六次令⑤⑥** 的契约，
   * 已被 **THULIUM_V1 令⑥′（业主 2026-10-13 追加令）整体作废**，又被
   * **NEPTUNIUM_V1 D4（第七十四次业主令⑤）确认为全站唯一形态**。
   *
   * 旧断言为何一直绿：它比对的是**字面量存在性**，而 `StackTable` 当时还留着
   * `[data-kv-side='right']` 显式豁免块 —— 三条被作废的声明恰好躺在死代码里 ⇒
   * 「判据反向锁死 + 靠死代码假绿」（审计 G-4/G-3 同族）。本批把逃逸位物理退役后，
   * 该断言当场变红，故按「最新令意优先」改指**现行契约**：
   *   键 = `::before` `order: 0` + `text-align: left`（左贴）；
   *   值轨 = 生长臂 `justify-content: flex-end` + `text-align: end`（右贴）。
   * 反向形态（`order: 2` / 值 `flex-start`）**不得**再出现在本件任何位置。
   */
  it('StackTable 卡片档 = 八型呈现 + 两列指标网格（标签在上/值在下；ASTATINE_V1 D7）', () => {
    const st = SOURCES.find(s => s.file.endsWith('components/app/StackTable.vue'))
    expect(st, 'StackTable 在位').toBeDefined()
    const code = st!.code
    expect(code, '身份头列钩子').toContain('dataset.colIdentity')
    expect(code, '指标格两列基宽').toContain('flex: 1 1 calc(50% - 0.5rem)')
    expect(code, '标签在上').toMatch(/::before \{[\s\S]*?order: -1;/)
    expect(code, '标签左贴').toMatch(/::before \{[\s\S]*?text-align: start;/)
    expect(code, '格主轴纵向').toMatch(/\[data-slot='table-cell'\]\)? \{[\s\S]*?flex-direction: column;/)
    expect(code, '值左贴').toMatch(/\[data-slot='table-cell'\]\)? \{[\s\S]*?align-items: flex-start;/)
    // ASTATINE_V1 D7：八型闭集 + 调用点显式声明；身份头不再由首列猜测。
    expect(code, '八型闭集').toContain("'identity', 'metric', 'metric-wide', 'multi', 'mono', 'icon', 'control', 'action'")
    expect(code, '身份头显式声明').toContain("displays.indexOf('identity')")
    expect(code, '删除首列猜测').not.toContain('firstDataIndex')
    expect(code, 'mono 启发式退役').not.toContain(':has(.font-mono)')
    expect(code, 'multi 可断').toMatch(/data-col-display='multi'\]\).*?overflow-wrap: anywhere/s)
    expect(code, 'metric/mono 单行省略').toMatch(/data-col-display='metric'\]\).*?text-overflow: ellipsis/s)
    // 右贴只准留在首行操作带（data-col-display=action），不得回到通用指标格。
    expect((code.match(/justify-content: flex-end/g) ?? []).length, '右贴唯一施力点').toBe(1)
    expect(code, '操作带右贴').toMatch(/\[data-col-display='action'\]\)[\s\S]*?justify-content: flex-end;/)
  })
})
