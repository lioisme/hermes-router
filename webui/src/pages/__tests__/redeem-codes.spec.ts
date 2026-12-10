import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import type { RedeemCodeDto } from '@/api'
import { batchApi, redeemCodesApi } from '@/api'
import { copyText } from '@/lib/copy'
import { t } from '@/locales'

/**
 * SPECTRUM_V1 D4 契约(兑换码治理):
 * - 启停 = 受控 Switch(已核销行亦可操作),成功走快照行级就地更新(零整表重取);
 * - 全行可选(含已核销行);批量删除走 useConfirm + batch 逐项更新;
 * - 删除仅存在于行菜单;查看 = reveal 端点 + KeyPlaintextDialog 弹层(WO-123 令⑥)。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    redeemCodesApi: {
      ...original.redeemCodesApi,
      redeemCodes: vi.fn(),
      redeemCodeStats: vi.fn(),
      createRedeemCodes: vi.fn(),
      updateRedeemCode: vi.fn(),
      deleteRedeemCode: vi.fn(),
      revealRedeemCode: vi.fn(),
      redeemCodeClaims: vi.fn(),
    },
    batchApi: {
      ...original.batchApi,
      batch: vi.fn(),
    },
  }
})

vi.mock('@/composables/useConfirm', () => ({
  useConfirm: () => ({ ask: vi.fn(async () => true) }),
}))

vi.mock('@/lib/copy', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/copy')>()),
  copyText: vi.fn(async () => true),
}))

function code(id: number, status: RedeemCodeDto['status'], suffix: string): RedeemCodeDto {
  return {
    id,
    code: `ABCDEF…${suffix}`,
    status,
    is_active: status !== 'inactive',
    value: 5,
    memo: '',
    created_by: 'u-root',
    redeemed_by: status === 'used' ? 'u-alice' : null,
    redeemed_by_username: status === 'used' ? 'alice' : null,
    redeemed_at: status === 'used' ? '2026-09-11T00:00:00Z' : null,
    // UNBIQUADIUM D7:核销进度(已核销 = uses 达到 max_uses)
    uses: status === 'used' ? 1 : 0,
    max_uses: 1,
    created_at: '2026-09-10T00:00:00Z',
  }
}

function listResponse(codes: RedeemCodeDto[]) {
  return { redeem_codes: codes, total: codes.length, page: 1, page_size: 20 }
}

beforeEach(() => {
  vi.mocked(redeemCodesApi.redeemCodeStats).mockReset().mockResolvedValue({ total: 123, used: 23, unused: 90, inactive: 10 })
})

async function mountPage(codes: RedeemCodeDto[]) {
  vi.mocked(redeemCodesApi.redeemCodes).mockResolvedValue(listResponse(codes))
  const wrapper = mountInHost(await import('@/components/console/RedeemCodesPanel.vue').then(m => m.default), {
    attachTo: document.body,
  })
  await vi.waitFor(() => expect(wrapper.html()).toContain(codes[0]?.code ?? t('redeemCodes.empty')))
  return wrapper
}

describe('RedeemCodesPage (SPECTRUM_V1 D4;CREST_V1 D2 无限制启停/删除)', () => {
  it('使用者遵循核销事实：用户名、已删除与真实 UUID 回退，不显示未核销身份', async () => {
    const wrapper = await mountPage([
      code(1, 'used', 'AAAA'),
      { ...code(2, 'used', 'BBBB'), redeemed_by: null, redeemed_by_username: null },
      { ...code(3, 'used', 'CCCC'), redeemed_by_username: '' },
      { ...code(4, 'unused', 'DDDD'), redeemed_by_username: 'not-redeemed' },
    ])
    expect(wrapper.text()).toContain('alice')
    expect(wrapper.text()).toContain(t('redeemCodes.userDeleted'))
    expect(wrapper.text()).toContain('u-alice')
    expect(wrapper.text()).not.toContain('not-redeemed')
    // UNBIQUADIUM D7:核销进度(uses / max_uses)并入面额格,列数仍 8
    expect(wrapper.findAll('thead th')).toHaveLength(8)
    expect(wrapper.findAll('tbody tr')[0]!.findAll('td')).toHaveLength(8)
    expect(wrapper.find('[data-testid="redeem-uses"]').text()).toBe('1 / 1')
    wrapper.unmount()
  })

  it('核销明细：点兑换人格开 Dialog，懒加载该码核销记录；多次核销附 +N 提示(令⑯)', async () => {
    vi.mocked(redeemCodesApi.redeemCodeClaims).mockResolvedValue({
      claims: [{ id: 7, code_id: 1, user_id: 'u-alice', username: 'alice', value: 5, redeemed_at: '2026-09-11T00:00:00Z' }],
      total: 1,
      page: 1,
      page_size: 20,
    })
    // uses=3 ⇒ 兑换人格旁出现 +2 计数(数据取行上已有 uses,零新增请求)
    const wrapper = await mountPage([{ ...code(1, 'used', 'AAAA'), uses: 3, max_uses: 5 }])
    const trigger = wrapper.get('[data-testid="redeem-claims-trigger"]')
    expect(wrapper.find('[data-testid="redeem-claims-count"]').text()).toBe('+2')
    // 懒加载:开盒前零请求,点击才拉取(UsersPanel 钱包明细同律)
    expect(redeemCodesApi.redeemCodeClaims).not.toHaveBeenCalled()
    await trigger.trigger('click')
    await vi.waitFor(() => {
      expect(redeemCodesApi.redeemCodeClaims).toHaveBeenCalledWith(1, 1, 20, expect.anything())
    })
    // reka Dialog 走 Portal:内容挂 document.body(wrapper.html() 不可见)
    await vi.waitFor(() => {
      expect(document.body.textContent).toContain(t('redeemCodes.claimsTitle'))
      expect(document.body.textContent).toContain('alice')
    })
    // 有记录 ⇒ 空态文案不得同屏
    expect(document.body.textContent).not.toContain(t('redeemCodes.claimsEmpty'))
    wrapper.unmount()
  })

  it('统计来自全量接口而非当前页，空列表也保留在库 KPI', async () => {
    const wrapper = await mountPage([])
    await vi.waitFor(() => {
      const stats = wrapper.find('[data-testid="redeem-code-stats"]')
      expect(stats.text()).toContain(t('redeemCodes.statsScope'))
      expect(stats.text()).toContain('123')
      expect(stats.text()).toContain('90')
    })
    expect(redeemCodesApi.redeemCodeStats).toHaveBeenCalledTimes(1)
    wrapper.unmount()
  })

  it('统计刷新错误不伪报零或展示过期数值，错误态零重试钮（UNTRITRIUM 批2 令⑦）', async () => {
    let resolveStats!: (stats: { total: number; used: number; unused: number; inactive: number }) => void
    vi.mocked(redeemCodesApi.redeemCodeStats).mockImplementationOnce(() => new Promise(resolve => { resolveStats = resolve }))
    const wrapper = await mountPage([])
    const stats = wrapper.find('[data-testid="redeem-code-stats"]')
    expect(stats.findComponent({ name: 'StatCards' }).exists()).toBe(true)
    expect(stats.findAllComponents({ name: 'Skeleton' }).length).toBeGreaterThan(0)
    resolveStats({ total: 50, used: 10, unused: 30, inactive: 10 })
    await vi.waitFor(() => expect(stats.text()).toContain('50'))

    vi.mocked(redeemCodesApi.redeemCodeStats).mockRejectedValueOnce(new Error('stats unavailable'))
    vi.mocked(redeemCodesApi.createRedeemCodes).mockResolvedValue({ created: 1, codes: ['PLAIN-AAAA'] })
    await wrapper.findAllComponents({ name: 'Button' }).find(button => button.text() === t('redeemCodes.generateAction'))!.trigger('click')
    await vi.waitFor(() => expect(document.body.querySelector('form')).not.toBeNull())
    document.body.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    await vi.waitFor(() => {
      expect(stats.text()).toContain(t('common.loadingError'))
      expect(stats.findComponent({ name: 'StatCards' }).exists()).toBe(false)
      expect(stats.text()).not.toContain('50')
    })
    // 令⑦:错误态零重试钮(恢复 = 下一次数据动作自动重取)
    expect(stats.findAllComponents({ name: 'Button' }).length).toBe(0)
    wrapper.unmount()
  })

  it('删除后重新取全量统计，不由页内行数构造 KPI', async () => {
    const wrapper = await mountPage([code(1, 'unused', 'AAAA')])
    vi.mocked(redeemCodesApi.deleteRedeemCode).mockResolvedValue(undefined)
    vi.mocked(redeemCodesApi.redeemCodeStats).mockResolvedValue({ total: 122, used: 23, unused: 89, inactive: 10 })
    await wrapper.find('[data-testid="row-more"]').trigger('click')
    await vi.waitFor(() => expect(document.body.querySelector('[role="menuitem"]')).not.toBeNull())
    const item = [...document.body.querySelectorAll('[role="menuitem"]')].find(el => el.textContent?.includes(t('common.delete')))!
    item.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await vi.waitFor(() => {
      expect(redeemCodesApi.deleteRedeemCode).toHaveBeenCalledWith(1)
      expect(redeemCodesApi.redeemCodeStats).toHaveBeenCalledTimes(2)
      expect(wrapper.find('[data-testid="redeem-code-stats"]').text()).toContain('122')
      expect(wrapper.text()).toContain(t('redeemCodes.empty'))
    })
    wrapper.unmount()
  })

  it('统计首载在途时删除完成，旧读落定后必须再取写后统计', async () => {
    let resolveFirst!: (stats: { total: number; used: number; unused: number; inactive: number }) => void
    vi.mocked(redeemCodesApi.redeemCodeStats)
      .mockImplementationOnce(() => new Promise(resolve => { resolveFirst = resolve }))
      .mockResolvedValue({ total: 122, used: 23, unused: 89, inactive: 10 })
    const wrapper = await mountPage([code(1, 'unused', 'AAAA')])
    vi.mocked(redeemCodesApi.deleteRedeemCode).mockResolvedValue(undefined)
    await wrapper.find('[data-testid="row-more"]').trigger('click')
    await vi.waitFor(() => expect(document.body.querySelector('[role="menuitem"]')).not.toBeNull())
    const item = [...document.body.querySelectorAll('[role="menuitem"]')].find(el => el.textContent?.includes(t('common.delete')))!
    item.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await vi.waitFor(() => {
      expect(redeemCodesApi.deleteRedeemCode).toHaveBeenCalledWith(1)
      expect(wrapper.text()).toContain(t('redeemCodes.empty'))
    })
    expect(redeemCodesApi.redeemCodeStats).toHaveBeenCalledTimes(1)
    resolveFirst({ total: 123, used: 23, unused: 90, inactive: 10 })
    await vi.waitFor(() => {
      expect(redeemCodesApi.redeemCodeStats).toHaveBeenCalledTimes(2)
      const stats = wrapper.find('[data-testid="redeem-code-stats"]')
      expect(stats.text()).toContain('122')
      expect(stats.text()).not.toContain('123')
    })
    wrapper.unmount()
  })

  it('已核销停用码显示关闭，行内启停及批量回写保持核销状态', async () => {
    const usedInactive = { ...code(1, 'used', 'AAAA'), is_active: false }
    const wrapper = await mountPage([usedInactive])
    const sw = wrapper.findComponent({ name: 'Switch' })
    expect(sw.props('modelValue')).toBe(false)
    expect(sw.props('disabled')).toBe(false)
    expect(wrapper.text()).toContain(t('redeemCodes.status.used'))
    vi.mocked(redeemCodesApi.redeemCodes).mockClear()
    for (const active of [true, false]) {
      vi.mocked(redeemCodesApi.updateRedeemCode).mockResolvedValue({ ...usedInactive, is_active: active })
      await sw.vm.$emit('update:model-value', active)
      await vi.waitFor(() => {
        expect(redeemCodesApi.updateRedeemCode).toHaveBeenLastCalledWith(1, active)
        expect(sw.props('modelValue')).toBe(active)
        expect(sw.props('disabled')).toBe(false)
      })
      expect(wrapper.text()).toContain(t('redeemCodes.status.used'))
    }
    vi.mocked(batchApi.batch).mockResolvedValue({ results: [{ id: '1', ok: true }], succeeded: 1, failed: 0 })
    for (const [op, active, index] of [['enable', true, 0], ['disable', false, 1]] as const) {
      await wrapper.findAllComponents({ name: 'Checkbox' })[1]!.vm.$emit('update:model-value', true)
      await wrapper.find('[data-slot="batch-toolbar"]').findAllComponents({ name: 'Button' })[index]!.trigger('click')
      await vi.waitFor(() => {
        expect(batchApi.batch).toHaveBeenLastCalledWith('redeem-codes', [1], op)
        expect(sw.props('modelValue')).toBe(active)
        expect(sw.props('disabled')).toBe(false)
      })
      expect(wrapper.text()).toContain(t('redeemCodes.status.used'))
    }
    expect(redeemCodesApi.redeemCodes).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('switch-toggle-in-place: 启停为受控 Switch,成功行级快照更新且零整表重取', async () => {
    const initial = [code(1, 'unused', 'AAAA'), code(2, 'used', 'BBBB')]
    const wrapper = await mountPage(initial)
    vi.mocked(redeemCodesApi.redeemCodes).mockClear()
    vi.mocked(redeemCodesApi.updateRedeemCode).mockResolvedValue(code(1, 'inactive', 'AAAA'))
    const sw = wrapper.findAllComponents({ name: 'Switch' })
    expect(sw.length).toBe(2)
    // CREST_V1 D2:已核销行不再锁定 —— 随意启停(守卫退役)
    expect(sw[1]!.props('disabled')).toBe(false)
    await sw[0]!.vm.$emit('update:model-value', false)
    await vi.waitFor(() => {
      expect(redeemCodesApi.updateRedeemCode).toHaveBeenCalledWith(1, false)
      expect(wrapper.html()).toContain(t('redeemCodes.status.inactive'))
    })
    // 零整表重取(仅初始挂载一次)
    expect(redeemCodesApi.redeemCodes).not.toHaveBeenCalled()
    await vi.waitFor(() => expect(redeemCodesApi.redeemCodeStats).toHaveBeenCalledTimes(2))
    wrapper.unmount()
  })

  it('batch-domain: 全行可选(CREST D2 无锁定);批量停用逐项更新 + clear', async () => {
    const wrapper = await mountPage([
      code(1, 'unused', 'AAAA'),
      code(2, 'used', 'BBBB'),
      code(3, 'inactive', 'CCCC'),
    ])
    const checkboxes = wrapper.findAllComponents({ name: 'Checkbox' })
    // 全选头 + 3 行(已核销行可选 = CREST_V1 D2)
    expect(checkboxes.length).toBe(4)
    vi.mocked(batchApi.batch).mockResolvedValue({
      results: [
        { id: '1', ok: true },
        { id: '3', ok: false, error: 'resource not found' },
      ],
      succeeded: 1,
      failed: 1,
    })
    await checkboxes[1]!.vm.$emit('update:model-value', true)
    // 全选头 [0];行序 = id1/id2(used,现可选)/id3 → 勾 id1 与 id3
    await checkboxes[3]!.vm.$emit('update:model-value', true)
    const toolbar = wrapper.find('[data-slot="batch-toolbar"]')
    expect(toolbar.exists()).toBe(true)
    const buttons = toolbar.findAllComponents({ name: 'Button' })
    // BatchToolbar 动作序:enable / disable / delete(clear 为末)
    await buttons[1]!.trigger('click')
    await vi.waitFor(() => {
      expect(batchApi.batch).toHaveBeenCalledWith('redeem-codes', [1, 3], 'disable')
      expect(redeemCodesApi.redeemCodeStats).toHaveBeenCalledTimes(2)
    })
    // 逐项:成功行就地停用,失败行收集错误 toast(不更新)
    await vi.waitFor(() => {
      expect(wrapper.html()).toContain(t('redeemCodes.status.inactive'))
    })
    wrapper.unmount()
  })

  it('reveal-via-menu + delete-in-menu: 查看与删除均走行菜单;reveal 弹层展示明文', async () => {
    const wrapper = await mountPage([code(1, 'unused', 'AAAA')])
    vi.mocked(redeemCodesApi.revealRedeemCode).mockResolvedValue({
      code: 'AAAAA-BBBBB-CCCCC-DDDDE',
    })
    const trigger = wrapper.findAll('[aria-label="' + t('common.moreActions') + '"]')[0]!
    await trigger.trigger('click')
    await new Promise(r => setTimeout(r, 50))
    const items = [...document.body.querySelectorAll('[role="menuitem"]')]
    expect(items.some(el => el.textContent?.includes(t('redeemCodes.viewAction')))).toBe(true)
    expect(items.some(el => el.textContent?.includes(t('common.delete')))).toBe(true)
    const view = items.find(el => el.textContent?.includes(t('redeemCodes.viewAction')))!
    view.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await vi.waitFor(() => {
      expect(redeemCodesApi.revealRedeemCode).toHaveBeenCalledWith(1)
      // KeyPlaintextDialog 明文落 input.value(非 textContent;WO-123 令⑥)
      const input = [...document.body.querySelectorAll<HTMLInputElement>('input[readonly]')]
        .find(el => el.value === 'AAAAA-BBBBB-CCCCC-DDDDE')
      expect(input).toBeDefined()
    })
    wrapper.unmount()
  })

  // MOSCOVIUM_V1 D6(令⑥):批量复制 = 顺序 reveal → join('\n') → 剪贴板;
  // 任一条失败 fail-closed(零明文外发);复制非破坏性(保留选择)。
  it('batch-copy-fail-closed: 顺序 reveal 全成 ⇒ 明文整体上板;任一失败 ⇒ 零复制', async () => {
    const wrapper = await mountPage([
      code(1, 'unused', 'AAAA'),
      code(2, 'unused', 'BBBB'),
    ])
    const checkboxes = wrapper.findAllComponents({ name: 'Checkbox' })
    await checkboxes[1]!.vm.$emit('update:model-value', true)
    await checkboxes[2]!.vm.$emit('update:model-value', true)
    vi.mocked(redeemCodesApi.revealRedeemCode).mockImplementation(async (id: number) => {
      if (id === 1) return { code: 'PLAIN-AAAA-1111' }
      throw new Error('secret_unavailable')
    })
    const toolbar = wrapper.find('[data-slot="batch-toolbar"]')
    await toolbar.find('[data-testid="batch-copy"]').trigger('click')
    await vi.waitFor(() => {
      expect(redeemCodesApi.revealRedeemCode).toHaveBeenCalledWith(1)
      expect(redeemCodesApi.revealRedeemCode).toHaveBeenCalledWith(2)
    })
    expect(copyText).not.toHaveBeenCalled()

    // 第二轮:两条全成 ⇒ join 换行上板(顺序与列表一致)
    vi.mocked(redeemCodesApi.revealRedeemCode).mockClear()
    vi.mocked(copyText).mockClear()
    vi.mocked(redeemCodesApi.revealRedeemCode).mockImplementation(async (id: number) => ({
      code: id === 1 ? 'PLAIN-AAAA-1111' : 'PLAIN-BBBB-2222',
    }))
    await toolbar.find('[data-testid="batch-copy"]').trigger('click')
    await vi.waitFor(() => {
      expect(copyText).toHaveBeenCalledWith('PLAIN-AAAA-1111\nPLAIN-BBBB-2222')
    })
    wrapper.unmount()
  })

})
