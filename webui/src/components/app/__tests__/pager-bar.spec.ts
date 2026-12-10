import { describe, expect, it } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { mount } from '@vue/test-utils'
import PagerBar from '@/components/app/PagerBar.vue'
import { useUiStore } from '@/stores/ui'
import { STORAGE_KEYS } from '@/lib/storage'
import { MAX_PAGE_SIZE, PAGE_SIZE_DEFAULT, PAGE_SIZE_OPTIONS, normalizePageSize } from '@/lib/list'
import { t } from '@/locales'

/**
 * OBSIDIAN_V2 D10(要求⑪⑧):分页组件工厂化契约。
 *
 * 取向 = **业主可见结果 + 唯一实现**:
 *  - 分页导航必须由官方 `ui/pagination` 原语呈现(可点页码直达,非「x / y」文本 + 手搓四钮);
 *  - 无障碍名随语言(库内置英文 aria-label 不得压过本地化标签);
 *  - 边界置灰、翻页 emit、页大小硬钳 100(NEXUS_V2 D7 不变量)不回退;
 *  - 当前页信息单一来源(活动页码即状态,零重复文本)。
 */

function mountBar(props: {
  page: number
  pageSize: number
  total: number
  pageSizeOptions?: number[]
}) {
  return mount(PagerBar, { props })
}

describe('PagerBar(官方 ui/pagination 单实现)', () => {
  it('分页导航出自官方原语(零手搓按钮链)', () => {
    const wrapper = mountBar({ page: 1, pageSize: 20, total: 100 })
    expect(wrapper.find('[data-slot="pagination"]').exists()).toBe(true)
    expect(wrapper.find('[data-slot="pagination-content"]').exists()).toBe(true)
    // 四臂 + 页码项皆为官方槽位;手搓实现仅有 ui/button 的 data-slot="button"
    for (const slot of ['pagination-first', 'pagination-previous', 'pagination-next', 'pagination-last']) {
      expect(wrapper.find(`[data-slot="${slot}"]`).exists(), slot).toBe(true)
    }
    expect(wrapper.findAll('[data-slot="pagination-item"]').length).toBeGreaterThan(0)
  })

  it('无障碍名随语言:本地化标签不得被库内置英文覆盖', () => {
    const wrapper = mountBar({ page: 2, pageSize: 20, total: 100 })
    const label = (slot: string) =>
      wrapper.find(`[data-slot="${slot}"]`).attributes('aria-label')
    expect(label('pagination-first')).toBe(t('common.firstPage'))
    expect(label('pagination-previous')).toBe(t('common.prevPage'))
    expect(label('pagination-next')).toBe(t('common.nextPage'))
    expect(label('pagination-last')).toBe(t('common.lastPage'))
    const item = wrapper.findAll('[data-slot="pagination-item"]')[1]
    expect(item?.attributes('aria-label')).toBe(t('common.goToPage', { n: Number(item?.text()) }))
  })

  it('页码可点直达并发出 update:page', async () => {
    const wrapper = mountBar({ page: 1, pageSize: 20, total: 200 })
    const items = wrapper.findAll('[data-slot="pagination-item"]')
    const third = items.find(i => i.text() === '3')
    expect(third, '长表应出现可点页码').toBeTruthy()
    await third!.trigger('click')
    expect(wrapper.emitted('update:page')?.at(-1)).toEqual([3])
  })

  it('首/末页边界置灰', () => {
    const first = mountBar({ page: 1, pageSize: 20, total: 100 })
    expect(first.find('[data-slot="pagination-first"]').attributes('disabled')).toBeDefined()
    expect(first.find('[data-slot="pagination-previous"]').attributes('disabled')).toBeDefined()
    const last = mountBar({ page: 5, pageSize: 20, total: 100 })
    expect(last.find('[data-slot="pagination-last"]').attributes('disabled')).toBeDefined()
    expect(last.find('[data-slot="pagination-next"]').attributes('disabled')).toBeDefined()
  })

  it('单页零导航:总数不超一页时整组隐藏分页臂,每页条数选择器恒可用(WO-131 批3 C2 令⑥)', () => {
    const wrapper = mountBar({ page: 1, pageSize: 20, total: 8 })
    expect(wrapper.find('[data-slot="pagination"]').exists()).toBe(false)
    expect(wrapper.find('[data-slot="select-trigger"]').exists()).toBe(true)
  })

  it('当前页信息零重复:除页码导航外不再另写「第 x / y 页」文本', () => {
    const wrapper = mountBar({ page: 3, pageSize: 20, total: 100 })
    expect(wrapper.text()).not.toMatch(/3\s*\/\s*5/)
    expect(wrapper.text()).toContain(t('common.total', { n: '100' }))
  })

  it('页大小硬钳 100:越界回发值不下探渲染面', async () => {
    const wrapper = mountBar({ page: 1, pageSize: 20, total: 100, pageSizeOptions: [10, 100, 500] })
    const trigger = wrapper.find('[data-slot="select-trigger"]')
    expect(trigger.attributes('aria-label')).toBe(t('common.rowsPerPage', { n: 20 }))
    const select = wrapper.findComponent({ name: 'SelectRoot' })
    expect(select.exists(), '页大小选择必须经官方 Select').toBe(true)
    await select.vm.$emit('update:modelValue', '500')
    expect(wrapper.emitted('update:pageSize')?.at(-1)).toEqual([100])
    await select.vm.$emit('update:modelValue', '10')
    expect(wrapper.emitted('update:pageSize')?.at(-1)).toEqual([10])
  })

  it('页大小触发器有宽度地板而非定宽(要求⑭:选 100 时「条」字被裁)', () => {
    const wrapper = mountBar({ page: 1, pageSize: 100, total: 500 })
    const cls = wrapper.find('[data-slot="select-trigger"]').attributes('class') ?? ''
    // 根因链:SelectTrigger 基座自带 `*:select-value:min-w-0` + `line-clamp-1` +
    // `whitespace-nowrap` ⇒ 无断词机会,定宽 `w-24/w-28` 一旦小于墨迹宽即**硬裁中间字**
    // (zh `每页 100 条` ≈74px > 72px 墨迹预算),且不产生省略号。
    // 注:匹配须排除 `min-w-*` 自身 —— `-` 是非词字符,`\bw-24\b` 会在 `min-w-24` 内命中。
    expect(cls, '触发器禁定宽:定宽 × 基座 line-clamp = 无省略号硬裁').not.toMatch(/(?<!min-)w-(24|28)\b/)
    expect(cls, '必须有 min-width 地板(基座 w-fit 才能按内容生长)').toMatch(/min-w-(24|28)/)
  })

  // ── CAESIUM_V1 D10(业主要求⑩:每页条数是纯前端偏好,和主题一样)────────────
  it('选择即写全局偏好,且新装载的 store 读回同值(= 刷新后仍是偏好值)', async () => {
    localStorage.removeItem(STORAGE_KEYS.ui)
    setActivePinia(createPinia())
    const wrapper = mountBar({ page: 1, pageSize: 20, total: 500 })
    const ui = useUiStore()
    expect(ui.listPageSize, '无偏好时必须回落出厂档').toBe(PAGE_SIZE_DEFAULT)
    await wrapper.findComponent({ name: 'SelectRoot' }).vm.$emit('update:modelValue', '50')
    expect(ui.listPageSize).toBe(50)
    expect(wrapper.emitted('update:pageSize')?.at(-1)).toEqual([50])
    // 主题同款持久判据:换一颗全新 pinia(= 刷新)后仍读到 50
    setActivePinia(createPinia())
    expect(useUiStore().listPageSize, '偏好未落盘 = 刷新即丢(要求⑩反面)').toBe(50)
    localStorage.removeItem(STORAGE_KEYS.ui)
    wrapper.unmount()
  })

  it('嵌入小表不污染全局:persist-page-size=false 只回发不写偏好', async () => {
    localStorage.removeItem(STORAGE_KEYS.ui)
    const wrapper = mount(PagerBar, {
      props: { page: 1, pageSize: 10, total: 100, persistPageSize: false },
    })
    const ui = useUiStore()
    const before = ui.listPageSize
    await wrapper.findComponent({ name: 'SelectRoot' }).vm.$emit('update:modelValue', '100')
    expect(ui.listPageSize, '详情/弹窗内的嵌入式表改页宽,不得把全站主表一起改掉').toBe(before)
    expect(wrapper.emitted('update:pageSize')?.at(-1)).toEqual([100])
    wrapper.unmount()
  })

  it('偏好归一 + 选项恒在服务端 clamp 域内(前端不复述第二份数字)', () => {
    expect(normalizePageSize('50')).toBe(50)
    for (const wild of ['7', '0', '-20', '1e9', 'abc', undefined, null, '']) {
      expect(normalizePageSize(wild), `野值 ${String(wild)} 未回落`).toBe(PAGE_SIZE_DEFAULT)
    }
    for (const n of PAGE_SIZE_OPTIONS) expect(n).toBeLessThanOrEqual(MAX_PAGE_SIZE)
  })
})

/** UNHEXBIUM W2(令②):分页器「坏」的两种表象 —— 越界页滞留 / 死选择器。 */
describe('PagerBar W2 边界回退与固定页宽', () => {
  it('总数缩小使当前页越界 ⇒ 自动回退末页(发射 update:page)', async () => {
    const wrapper = mountBar({ page: 5, pageSize: 20, total: 100 })
    await wrapper.setProps({ total: 40 })
    expect(wrapper.emitted('update:page')?.at(-1)).toEqual([2])
  })

  it('单一页宽档 ⇒ 隐藏选择器(禁死控件)', () => {
    const wrapper = mount(PagerBar, {
      props: { page: 1, pageSize: 5, total: 40, pageSizeOptions: [5], persistPageSize: false },
    })
    expect(wrapper.find('[data-slot="select-trigger"]').exists()).toBe(false)
    expect(wrapper.find('[data-slot="pagination"]').exists()).toBe(true)
  })
})
