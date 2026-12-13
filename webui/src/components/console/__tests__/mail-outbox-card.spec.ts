import { afterEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { mailApi, type MailOutboxRow } from '@/api'
import { t } from '@/locales'

/**
 * TERRA_V1 D3/VM-04 契约(投递记录与死信管理面;UNTRISEPTIUM_V1 令⑤四列改判):
 * - **零载荷**:验证码只住密文,本卡不得凭状态猜出验证码;收/发件地址 = 明文运维列;
 * - 表体 = 业主令⑤四列:收件地址 / 发件地址 / 状态 / 时间(入队 + 送达两行);
 * - 筛选切换必须把 `status` 下推服务端(闭集 = queued|sent|dead)+ 回第一页;
 * - 只读失败与空数据**二分**(失败才出重试,SPECTRUM D7);
 * - 清理钮必经 `useConfirm`(破坏性动作)。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    mailApi: {
      ...original.mailApi,
      mailOutbox: vi.fn(),
      purgeMailOutbox: vi.fn(),
    },
  }
})

const asked = vi.fn(async (..._args: unknown[]) => true)
vi.mock('@/composables/useConfirm', () => ({
  useConfirm: () => ({ ask: (...a: unknown[]) => asked(...a) }),
}))

afterEach(() => {
  document.body.innerHTML = ''
  asked.mockClear()
})

function row(id: string, status: MailOutboxRow['status'], attempts: number, err: string | null): MailOutboxRow {
  return {
    id,
    status,
    attempts,
    last_error: err,
    created_at: '2026-09-28T00:00:00Z',
    next_attempt_at: '2026-09-28T00:01:00Z',
    sent_at: status === 'sent' ? '2026-09-28T00:00:30Z' : null,
    // UNTRISEPTIUM_V1 令⑤:收/发件地址为明文运维元数据列(发件人投递成功腿回填)
    to_addr: `${id}@example.com`,
    from_addr: status === 'sent' ? 'noreply@example.com' : null,
  }
}

async function mountCard(rows: MailOutboxRow[] | null) {
  if (rows === null) vi.mocked(mailApi.mailOutbox).mockRejectedValue(new Error('boom'))
  else {
    vi.mocked(mailApi.mailOutbox).mockResolvedValue({
      outbox: rows,
      counts: [{ status: 'dead', count: 1 }, { status: 'queued', count: 1 }, { status: 'sent', count: 1 }],
      total: rows.length,
      page: 1,
      page_size: 20,
      retain_secs: 604_800,
    })
  }
  const wrapper = mountInHost(
    await import('@/components/console/MailOutboxCard.vue').then(m => m.default),
    { attachTo: document.body },
  )
  const signal = rows === null
    ? t('common.loadingError')
    : rows.length === 0
      ? t('mailHub.outboxEmpty')
      : t('mailHub.outboxStatus.queued')
  await vi.waitFor(() => expect(wrapper.text()).toContain(signal))
  return wrapper
}

describe('MailOutboxCard (TERRA_V1 D3)', () => {
  it('renders-status-and-times: 行出收件/发件/状态/时间(令⑤四列),失败因由入浮层,零载荷字段可见', async () => {
    const wrapper = await mountCard([
      row('dead-letter-id', 'dead', 5, 'smtp down'),
      row('q1', 'queued', 1, 'timeout'),
    ])
    const text = wrapper.text()
    // 令⑤四列:收件地址 / 发件地址 / 状态 / 时间(入队 + 送达两行)
    expect(text).toContain('dead-letter-id@example.com')
    expect(text).toContain('q1@example.com')
    expect(text).toContain(t('mailHub.outboxColumnFrom'))
    expect(text).toContain(t('mailHub.outboxStatus.dead'))
    expect(text).toContain(t('mailHub.outboxStatus.queued'))
    expect(text).toContain(t('mailHub.outboxColumnCreated'))
    expect(text).toContain(t('mailHub.outboxColumnSent'))
    wrapper.unmount()
  })

  it('filter-pushes-status: 切筛选 = 服务端下推 + 回第一页', async () => {
    const wrapper = await mountCard([row('q1', 'queued', 0, null)])
    vi.mocked(mailApi.mailOutbox).mockClear()
    expect(wrapper.find('[data-testid="mail-outbox-status-filter"]').exists()).toBe(true)
    const select = wrapper.findComponent({ name: 'FilterSelect' })
    await select.vm.$emit('update:modelValue', 'dead')
    await vi.waitFor(() => expect(mailApi.mailOutbox).toHaveBeenCalledWith('dead', 1, 20, expect.anything()))
    wrapper.unmount()
  })

  it('purge-is-confirmed: 清理必经确认,结果吐司后重取', async () => {
    const wrapper = await mountCard([row('q1', 'queued', 0, null)])
    vi.mocked(mailApi.purgeMailOutbox).mockResolvedValue(3)
    vi.mocked(mailApi.mailOutbox).mockClear()
    const purge = wrapper.findAllComponents({ name: 'Button' })
      .find(b => b.text().includes(t('mailHub.outboxPurge')))
    await purge!.vm.$emit('click')
    await vi.waitFor(() => expect(mailApi.purgeMailOutbox).toHaveBeenCalled())
    expect(asked).toHaveBeenCalled()
    wrapper.unmount()
  })

  it('error-vs-empty split: 只读失败出诚实错误态且错误空态零按钮(SPECTRUM D7;UNTRITRIUM 批2 令⑦)', async () => {
    const wrapper = await mountCard(null)
    expect(wrapper.text()).toContain(t('common.loadingError'))
    expect(wrapper.text()).not.toContain(t('mailHub.outboxEmpty'))
    // 令⑦:错误态 = 非交互诚实文案,错误空态内零按钮(键已删,按结构断言)
    expect(wrapper.findComponent({ name: 'Empty' }).findAllComponents({ name: 'Button' }).length).toBe(0)
    wrapper.unmount()
  })

  it('empty-state: 零行是中性空态(UNTRITRIUM 批2 令⑦:任何态都零重试 affordance)', async () => {
    const wrapper = await mountCard([])
    await vi.waitFor(() => expect(wrapper.text()).toContain(t('mailHub.outboxEmpty')))
    expect(wrapper.findComponent({ name: 'Empty' }).findAllComponents({ name: 'Button' }).length).toBe(0)
    wrapper.unmount()
  })

  it('empty-and-error-hide-pager: 空态与错误态不渲染分页器(WO-131 批3 C2 令⑥)', async () => {
    const empty = await mountCard([])
    expect(empty.findComponent({ name: 'PagerBar' }).exists()).toBe(false)
    expect(empty.find('[data-slot="pagination"]').exists()).toBe(false)
    empty.unmount()
    const errored = await mountCard(null)
    expect(errored.findComponent({ name: 'PagerBar' }).exists()).toBe(false)
    expect(errored.find('[data-slot="pagination"]').exists()).toBe(false)
    errored.unmount()
  })
})
