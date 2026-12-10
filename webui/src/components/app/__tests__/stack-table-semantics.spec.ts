import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { h, nextTick, ref } from 'vue'
import StackTable from '../StackTable.vue'
import { COL } from '@/lib/columns'
import { COL_MIN_CONTENT_PX } from '@/lib/colWidth'
import { TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

/**
 * 等一趟列同步落定：MutationObserver 回调是微任务，而 `StackTable` 把同步排在
 * 一个 `requestAnimationFrame` 里（jsdom 的 rAF ≈ 16ms 定时器）⇒ 一拍 nextTick
 * 之后还要跨过那一帧，否则测的是「同步还没跑」那一刻的旧 DOM。
 */
async function flushSync(): Promise<void> {
  await nextTick()
  await new Promise(r => setTimeout(r, 60))
  await nextTick()
}

/**
 * STACK_V1 AC-04（P3）：表的两枚结构语义 —— **列头作用域**与**表的可访问名**。
 *
 * 缺陷形状有两种，判据也分两层：
 * ① `ui/table/TableHead.vue` 与上游逐字节（V35 基元纯净令），而 `<th>` 缺 `scope` ⇒
 *   读屏在跨列导航时只能靠位置猜列头。修法不是改基元，而是由 `StackTable` 在**已有的
 *   那一趟表头读取**里同源写入（与列标签/对齐同一处，表头换词换向自动随动）。
 * ② 同屏多张表时读屏只播报「表格」⇒ 分不清是哪张。修法 = `caption` 入参渲染
 *   `sr-only` 的 `<caption>`（HTML 里 caption 必须是 table 首子元素，故由本件占位），
 *   值**复用版面已有标题键**，禁为新造一串五语词条（那是第二份口径）。
 *
 * 为什么判据必须挂载而非扫源码：`scope` 是运行期写进 DOM 的，源码里只有那次
 * `setAttribute` 调用；扫源码看不见「有没有真落到每一枚 th 上」。
 */

function mountTable(caption?: string) {
  return mount(StackTable, {
    props: { caption },
    slots: {
      default: () => [
        h(TableHeader, () => h(TableRow, () => [
          h(TableHead, { class: COL.name.cls }, () => '名称'),
          h(TableHead, { class: COL.num.cls }, () => '数量'),
        ])),
        h(TableBody, () => h(TableRow, () => [
          h(TableCell, () => 'a'),
          h(TableCell, () => '1'),
        ])),
      ],
    },
  })
}

describe('StackTable 表结构语义 (AC-04)', () => {
  it('每一枚列头都拿到 scope="col"（含晚挂载的表：同步由观察者再跑一趟）', () => {
    const w = mountTable()
    const heads = w.findAll('[data-slot="table-head"]')
    expect(heads.length, '夹具本身要有列头，否则判据空转').toBeGreaterThanOrEqual(2)
    for (const head of heads)
      expect(head.attributes('scope'), '列头必须自带作用域').toBe('col')
  })

  it('给了 caption 才出 <caption>，且必须是 table 首子元素、只给读屏不给眼睛', () => {
    const w = mountTable('接入点')
    const table = w.get('[data-slot="table"]')
    const first = table.element.firstElementChild
    expect(first?.tagName, 'caption 必须是 <table> 的第一个子元素').toBe('CAPTION')
    expect(first?.textContent?.trim()).toBe('接入点')
    expect(first?.className).toContain('sr-only')

    const bare = mountTable()
    expect(bare.find('caption').exists(), '未命名时不得凭空造一枚空 caption').toBe(false)
  })

  /**
   * OSMIUM_V1 D1（业主要求①「多选表格卡顿」·不变量 V64）：列签名 memo 的**两面**。
   *
   * 一面是省：表头没变时不得重排全表（勾选图标的增删也会触发观察器，旧形态每次
   * 都跑一遍「逐格 `querySelector` + 至多 4 次 dataset 写」）；
   * 另一面是别省错：行增删与表头改词必须照样重发标签（V20 的随动语义是契约）。
   * 只测「省」会放行一个静默错版界面，只测「不省」抓不到卡顿 —— 故三面各一针。
   */
  function countCellSweeps(fn: () => Promise<void>): Promise<number> {
    return withSpy(fn, '[data-slot="kv-row"]')
  }

  async function withSpy(fn: () => Promise<void>, selector: string): Promise<number> {
    const proto = Element.prototype
    const original = proto.querySelector
    let hits = 0
    Object.defineProperty(proto, 'querySelector', {
      configurable: true,
      value(this: Element, sel: string) {
        if (sel === selector) hits += 1
        return (original as (s: string) => Element | null).call(this, sel)
      },
    })
    try {
      await fn()
    }
    finally {
      Object.defineProperty(proto, 'querySelector', { configurable: true, value: original })
    }
    return hits
  }

  it('memo: 表头未变的变动不重排全表；表头改词与增行必须重排', async () => {
    const rows = ref<string[]>(['a', 'b'])
    const headName = ref('名称')
    const w = mount({
      render: () => h(StackTable, () => [
        h(TableHeader, () => h(TableRow, () => [
          h(TableHead, { class: COL.name.cls }, () => headName.value),
          h(TableHead, { class: COL.num.cls }, () => '数量'),
        ])),
        h(TableBody, () => rows.value.map(r => h(TableRow, { key: r }, () => [
          h(TableCell, () => r),
          h(TableCell, () => '1'),
        ]))),
      ]),
    })
    await flushSync()
    const labelOf = (i: number) => w.findAll('[data-slot="table-cell"]')[i]?.attributes('data-col-label')
    expect(labelOf(0), '夹具:首格应拿到列标签').toBe('名称')

    // ① 不重排:一次与列无关的表头变动(勾选图标形态)不得触发逐格走查
    const idleSweeps = await countCellSweeps(async () => {
      w.vm.$el.querySelector('[data-slot="table-head"]')?.appendChild(document.createComment('x'))
      await flushSync()
    })
    expect(idleSweeps, '表头三事实未变 ⇒ 全表逐格走查必须被跳过').toBe(0)

    // ② 必须重排:表头改词 ⇒ 卡片档标签随动(V20)
    headName.value = '代号'
    const renamedSweeps = await countCellSweeps(async () => { await flushSync() })
    expect(renamedSweeps, '表头改词必须重发标签').toBeGreaterThan(0)
    expect(labelOf(0)).toBe('代号')

    // ③ 必须重排:增行 ⇒ 新行的格也得拿到标签(签名含格数)
    rows.value = [...rows.value, 'c']
    await flushSync()
    const cells = w.findAll('[data-slot="table-cell"]')
    expect(cells).toHaveLength(6)
    expect(cells[4]?.attributes('data-col-label'), '新行首格必须补上列标签').toBe('代号')
    expect(cells[5]?.attributes('data-col-label'), '新行第二格同理').toBe('数量')
    w.unmount()
  })

  /**
   * TOPAZ_V1 D18(令⑯):**等行数换页**必须重发标签。旧签名只含 `cells.length`
   * ⇒ 满页换页(格数不变、内容全换)命中 early-return ⇒ 新挂载的 `<td>` 漏写
   * `data-col-*`,而 `<thead>` 静态未卸载(属性仍在)⇒ 表头与单元格分叉。
   */
  it('等行数换页:格数不变而内容变,新行的格仍必须补标签(TOPAZ_V1 D18)', async () => {
    const rows = ref<string[]>(['a', 'b'])
    const w = mount({
      render: () => h(StackTable, () => [
        h(TableHeader, () => h(TableRow, () => [
          h(TableHead, { class: COL.name.cls }, () => '名称'),
          h(TableHead, { class: COL.num.cls }, () => '数量'),
        ])),
        h(TableBody, () => rows.value.map(r => h(TableRow, { key: r }, () => [
          h(TableCell, () => r),
          h(TableCell, () => '1'),
        ]))),
      ]),
    })
    await flushSync()
    expect(w.findAll('[data-slot="table-cell"]')[0]?.attributes('data-col-label')).toBe('名称')

    // 换页:行数不变(2 → 2)、内容全换
    rows.value = ['c', 'd']
    await flushSync()
    const cells = w.findAll('[data-slot="table-cell"]')
    expect(cells).toHaveLength(4)
    for (let i = 0; i < cells.length; i++)
      expect(cells[i]?.attributes('data-col-label'), `换页后第 ${i} 格必须带列标签`).toBe(i % 2 === 0 ? '名称' : '数量')
    w.unmount()
  })

  /**
   * 业务面「同屏多表必有名」的**清单下限**：多张多表页（用户 / 全局用量 / 路由治理 /
   * 支付治理）共 12 处，逐处 `:caption` 吃既有键。这里扫源码是因为判据对象是
   * 「版面有没有写」，与运行期 DOM 无关；下限自证 = 少一页即红（防「零违规」假绿）。
   * FERRUM_V1 D3：原提供商编辑页（7 处中的 3 处）随提供商页面族退役 ⇒ 夹具改锚
   * 到仍是多表面的四页。
   */
  it('多表页每一张表都带可访问名（清单下限 ≥10）', () => {
    const srcs = Object.values(
      import.meta.glob<string>([
        '../../../components/console/UsersPanel.vue',
        '../../../pages/console/UsageAdminPage.vue',
        '../../../pages/console/RoutingGovernancePage.vue',
        '../../../pages/console/ConsolePaymentsPage.vue',
      ], {
        query: '?raw',
        import: 'default',
        eager: true,
      }),
    )
    expect(srcs.length, '夹具清单与实际文件数漂移').toBe(4)
    let tables = 0
    let named = 0
    for (const src of srcs) {
      // 逐文件计数而非切标签体:属性值里就有 `>`(`v-if="list.length > 0"`)⇒
      // 任何「标签到第一个 > 为止」的正则都会在半路截断,这是本仓第 N 次同型坑。
      tables += (src.match(/<StackTable\b/g) ?? []).length
      named += (src.match(/:caption=/g) ?? []).length
    }
    expect(tables, '夹具清单与实际表数漂移（页面改了但用例没跟）').toBeGreaterThanOrEqual(10)
    expect(named, `十二张表里 ${tables - named} 张没名字`).toBe(tables)
  })
})

/**
 * FERRUM_V1 D1（第八十次业主令①，ADR-FR-01/02）：标准 v3 的 DOM 契约。
 *
 * 旧两链已物理退役：**`data-col-absorb`**（单一吸收列吃全部富余）与
 * **`data-col-end`**（`align-end` 末列归位带——把余量放末列 ink 左侧，打断与前一列
 * 的间距，业主反例之二）。本用例是二者的**回潮闸**：任何一处重现即红。
 * 宽度事实只剩一条：`--col-w`（运行期内容水线 + 富余均摊 + 末列尾带）。
 */
describe('StackTable 列宽标准 v3 (FERRUM_V1 D1)', () => {
  it('--col-w 派生宽写到每一枚 th；无名控件列 = 声明宽（勾选 48）', async () => {
    const w = mount(StackTable, {
      slots: {
        default: () => [
          h(TableHeader, () => h(TableRow, () => [
            h(TableHead, { class: 'w-10 @min-stack:w-12' }, () => [h('input', { type: 'checkbox' })]),
            h(TableHead, { class: COL.name.cls }, () => '名称'),
          ])),
          h(TableBody, () => h(TableRow, () => [
            h(TableCell, () => [h('input', { type: 'checkbox' })]),
            h(TableCell, () => 'a'),
          ])),
        ],
      },
    })
    await flushSync()
    const heads = w.findAll('[data-slot="table-head"]')
    expect(heads, '夹具要有两列表头').toHaveLength(2)
    expect(heads[0]!.attributes('style') ?? '', '无名控件列 = 声明宽 48（不吃内容下界）').toMatch(/--col-w:\s*48px/)
    // jsdom 无 canvas ⇒ 表头墨宽量成 0、内边距算成 0 ⇒ 派生退化为内容下界+ε；
    // 此处只判「派生宽 ≥ 内容下界」（真字体下的精确值由 col-width.spec 与 e2e 探针守）
    const named = /--col-w:\s*([\d.]+)px/.exec(heads[1]!.attributes('style') ?? '')
    expect(named, '有头列必须拿到派生宽').not.toBeNull()
    expect(Number(named![1]), '派生宽 ≥ 内容下界').toBeGreaterThanOrEqual(COL_MIN_CONTENT_PX)
    w.unmount()
  })

  it('absorb / align-end 两链零回潮：表头与单元格都不带 data-col-absorb / data-col-end', async () => {
    const w = mount(StackTable, {
      slots: {
        default: () => [
          h(TableHeader, () => h(TableRow, () => [
            h(TableHead, { class: COL.datetime.cls }, () => '时间'),
            h(TableHead, { class: COL.num.cls }, () => '请求数'),
          ])),
          h(TableBody, () => h(TableRow, () => [
            h(TableCell, () => '2026-10-05 00:00:00'),
            h(TableCell, () => '42'),
          ])),
        ],
      },
    })
    await flushSync()
    for (const el of [...w.findAll('[data-slot="table-head"]'), ...w.findAll('[data-slot="table-cell"]')]) {
      expect(el.attributes('data-col-absorb'), '单一吸收列已退役（FERRUM_V1 D1）').toBeUndefined()
      expect(el.attributes('data-col-end'), 'align-end 归位带已退役（ADR-FR-02）').toBeUndefined()
    }
    w.unmount()
  })

  it('勾选列判据保留：th/td 同批挂 data-col-check（宽度标准改判不影响既有归位语义）', async () => {
    const w = mount(StackTable, {
      slots: {
        default: () => [
          h(TableHeader, () => h(TableRow, () => [
            h(TableHead, () => [h('input', { type: 'checkbox' })]),
            h(TableHead, { class: COL.name.cls }, () => '名称'),
          ])),
          h(TableBody, () => h(TableRow, () => [
            h(TableCell, () => [h('input', { type: 'checkbox' })]),
            h(TableCell, () => 'a'),
          ])),
        ],
      },
    })
    await flushSync()
    const heads = w.findAll('[data-slot="table-head"]')
    const cells = w.findAll('[data-slot="table-cell"]')
    expect(heads[0]!.attributes('data-col-check'), 'th 不吃归位带').toBeUndefined()
    expect(cells[0]!.attributes('data-col-check'), 'td 吃到勾选列判据').toBeDefined()
    w.unmount()
  })
})
