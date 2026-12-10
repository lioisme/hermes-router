import { afterEach, describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { invitesApi } from '@/api'
import { t } from '@/locales'
import { inviteLinkOf } from '@/lib/domain/invite'

/**
 * TITANIUM_V1 D2/D3 契约(业主要求②③):邀请面的「值 + 复制」必须是全站唯一范式。
 *
 * 三条可失败判据(全是业主可见结果,不是 class 名):
 *  ① 门户页复制 affordance **恰一枚**,且它坐在那一枚 `InputGroup` 的 addon 位(V106/V107);
 *     裸码仍展示(可手填进注册页)但**零复制控件**;
 *  ② 复制钮的**可访问名 = 动词短语 `invites.copyLink`**,不是缺省「复制」—— 旧形态传的是
 *     `:aria-label`,而 `CopyButton` 真 prop 叫 `labelKey`,那枚属性从没生效过(TI-04);
 *  ③ VANADIUM_V1 D4(V114):管理端只剩关系台账 ⇒ 页内**零复制 affordance、零码面**。
 */

const CODE = 'ABCDE-FGHIJ-KLMNO-PQRST'

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    invitesApi: {
      ...original.invitesApi,
      myInvites: vi.fn(),
      inviteRelations: vi.fn(),
    },
  }
})

vi.mock('@/composables/useConfirm', () => ({
  useConfirm: () => ({ ask: vi.fn(async () => true) }),
}))

// 弹层经 Portal 挂 body ⇒ 逐例清场
afterEach(() => {
  document.body.innerHTML = ''
})

async function mountPortal() {
  vi.mocked(invitesApi.myInvites).mockResolvedValue({
    invite: { code: CODE, used_count: 2, is_enabled: true },
    relations: [],
  })
  const wrapper = mountInHost(await import('@/pages/InvitesPortalPage.vue').then(m => m.default), {
    attachTo: document.body,
  })
  await vi.waitFor(() => expect(wrapper.text()).toContain(CODE))
  return wrapper
}

/** 「值 + 复制」正形 = 钮是 input-group 的后代;返回页内全部复制钮的归属判定 */
function copyButtons(root: ParentNode): Array<{ el: Element, insideGroup: boolean, name: string | null }> {
  return [...root.querySelectorAll('button[data-testid="invite-copy-link"], button[data-testid="invite-reveal-copy"]')]
    .map(el => ({
      el,
      insideGroup: !!el.closest('[data-slot="input-group"]'),
      name: el.getAttribute('aria-label'),
    }))
}

describe('邀请面复制范式 (TITANIUM_V1 D2/D3)', () => {
  it('门户页:复制 affordance 恰一枚 ∧ 坐在 InputGroup 内 ∧ 值为链接明文', async () => {
    const wrapper = await mountPortal()
    const buttons = copyButtons(wrapper.element)
    expect(buttons).toHaveLength(1)
    expect(buttons[0]!.insideGroup, '复制钮必须是 InputGroup 的后代(旁挂形态 = 回潮)')
      .toBe(true)
    expect(wrapper.find('[data-testid="invite-link"]').attributes('data-slot'))
      .toBe('input-group')
    expect(wrapper.text()).toContain(inviteLinkOf(CODE))
    wrapper.unmount()
  })

  it('门户页:可访问名 = 复制邀请链接(动词短语),不是缺省「复制」', async () => {
    const wrapper = await mountPortal()
    const [btn] = copyButtons(wrapper.element)
    expect(btn!.name, 'labelKey 未生效 ⇒ 钮名恒为缺省(旧 :aria-label 伪 prop 的形态)')
      .toBe(t('invites.copyLink'))
    expect(btn!.name).not.toBe(t('common.copy'))
    wrapper.unmount()
  })

  it('门户页:裸码只读展示,其复制钮整枚退役(D3)', async () => {
    const wrapper = await mountPortal()
    expect(wrapper.find('[data-testid="my-invite-code"]').exists(), '码仍须可读展示(Q3)').toBe(true)
    // 缺省名「复制」的钮 = 裸码那一枚的旧形态;页内只准有具名(复制邀请链接)的一枚
    const defaults = [...wrapper.element.querySelectorAll('button')]
      .filter(b => b.getAttribute('aria-label') === t('common.copy'))
    expect(defaults, '裸码复制钮禁回潮(TI-05)').toHaveLength(0)
    wrapper.unmount()
  })

  it('管理端台账:零码面、零复制钮(V114:码面整链退役)', async () => {
    vi.mocked(invitesApi.inviteRelations).mockResolvedValue({
      relations: [{
        id: 1,
        inviter_user_id: 'u-1',
        inviter_username: 'carol',
        invitee_user_id: 'u-2',
        invitee_username: 'inv1',
        created_at: '2026-09-28T00:00:00Z',
      }],
      total: 1,
      page: 1,
      page_size: 20,
    })
    const wrapper = mountInHost(
      await import('@/components/console/InviteRelationsPanel.vue').then(m => m.default),
      { attachTo: document.body },
    )
    await vi.waitFor(() => expect(wrapper.text()).toContain('carol'))
    expect(wrapper.text()).toContain('inv1')
    const page = wrapper.element
    expect(page.querySelectorAll('button[data-testid^="invite-"]'), '台账不得出现邀请码复制钮')
      .toHaveLength(0)
    expect(page.textContent, '台账零码面').not.toContain(CODE)
    expect(page.querySelectorAll('[data-slot="input-group"]')).toHaveLength(0)
    wrapper.unmount()
  })
})
