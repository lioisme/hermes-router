import { h } from 'vue'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it } from 'vitest'
import CopyableValue from '@/components/app/CopyableValue.vue'
import { mountInHost } from '@/tests/host'

/**
 * NIOBIUM_V1 D1/V118 长值唯一载体门禁(第二十二次后令①「URL 在移动端溢出」)。
 *
 * 实测病灶(375px,`scripts/validation/url_carrier_probe.mjs`):旧形态把可换行的长值装进
 * `InputGroup` 的 `h-9` **单行控件盒** ⇒ 墨迹 100px 对盒 36px,上下各溢出 32px,
 * 其中 8px 被 `Card{overflow-hidden}` 物理裁掉(首尾行不可读)。修法 = 盒随墨。
 *
 * 两层判据:① 真挂载的结构断言(jsdom 无布局 ⇒ 量不到几何,量**契约 class**);
 * ② 手抄串零副本(V118「唯一载体」的执行体,带命中下限自证 —— 空扫描会让
 *   「零违规」与「什么都没扫到」输出完全一样,是本仓在册的假绿形态)。
 * 几何终值由 e2e `m01 [xviii]` 在实时页上量墨迹(浏览器才有的东西不在 jsdom 里编)。
 */
const SOURCES = Object.entries(
  import.meta.glob<string>(['../{pages,components,oauth}/**/*.vue', '!**/__tests__/**', '!**/ui/**'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)

/**
 * CHROMIUM_V1 D6 改判:哨兵串随**载体范式**同步推进 ——
 * 旧哨兵是「字符级硬折」那一代的手抄串,载体改单行截断后它在本件也不存在了
 * (于是自证臂从「本件必须持有该串」当场红 = 判据跟着载体改的正例)。
 * 现哨兵 = 新范式在**本件之外**被手抄的形态(去掉 `text=` prop 只抄 class)。
 */
const HAND_COPIED = /min-w-0 flex-1 items-baseline justify-start truncate py-0\.5 pr-0\.5 pl-2\.5 font-mono/
const HOME = '../components/app/CopyableValue.vue'

describe('长值 + 复制唯一载体 (NIOBIUM D1/V118)', () => {
  beforeEach(() => setActivePinia(createPinia()))

  it('盒随墨:min-h-9 供下限、h-auto 让盒随内容长,禁留单行钉死', () => {
    const w = mountInHost(CopyableValue, {
      props: { value: 'https://gw.example.internal/v1', label: '接入地址' },
    })
    const group = w.find('[data-slot="input-group"]')
    expect(group.exists(), '载体必须是 InputGroup(V106 值与复制钮同组)').toBe(true)
    expect(group.classes()).toContain('min-h-9')
    expect(group.classes()).toContain('h-auto')
    expect(group.classes()).not.toContain('h-9')
    // 左内距是 TITANIUM D4 的在册判据(e2e j11 量 paddingLeft ≥ 10px),换载体不得丢
    // (`InputGroupText` 无 data-slot ⇒ 按结构位取:组内第一枚 span 就是值轨)
    expect(group.get('span').classes()).toContain('pl-2.5')
    // CHROMIUM D6(R3):值轨单行截断 + 提示,禁字符级硬折
    expect(group.get('span').classes(), '单行截断').toContain('truncate')
    expect(group.html(), '禁字符级硬折回潮').not.toContain('break-all')
    expect(w.text()).toContain('https://gw.example.internal/v1')
  })

  it('复制钮恰一枚且坐组内;trailing 槽由调用方自带 testid', () => {
    const w = mountInHost(CopyableValue, {
      props: { value: 'v', label: 'l', testId: 'row-x' },
      // `mountInHost` 直接把槽对象交给 `h()`:**字符串会被当文本渲染**,
      // 与 VTU 顶层 `mount` 会编译 HTML 的行为不同 ⇒ 槽必须给渲染函数。
      slots: { trailing: () => h('span', { 'data-testid': 'slot-probe' }, 'X') },
    })
    const group = w.get('[data-testid="row-x"]')
    expect(group.findAll('button')).toHaveLength(1)
    expect(group.find('[data-testid="slot-probe"]').exists(), '附加件必须进同一组').toBe(true)
  })

  it('手抄串只准活在本件(唯一载体)', () => {
    const offenders = SOURCES
      .filter(([p, src]) => p !== HOME && HAND_COPIED.test(src))
      .map(([p]) => p)
    expect(offenders, '第二份载体实现').toEqual([])
  })

  it('扫描器自证 + 采集面非空(空 glob / 正则空转都会伪装成零违规)', () => {
    expect(SOURCES.length, '业务面 .vue 文件数').toBeGreaterThan(60)
    expect(
      HAND_COPIED.test('class="min-w-0 flex-1 items-baseline justify-start truncate py-0.5 pr-0.5 pl-2.5 font-mono"'),
      '哨兵必须认得新范式的手抄串',
    ).toBe(true)
    const home = SOURCES.find(([p]) => p === HOME)?.[1] ?? ''
    expect(HAND_COPIED.test(home), '本件必须真的持有该串(否则上一条判据是空转)').toBe(true)
  })
})
