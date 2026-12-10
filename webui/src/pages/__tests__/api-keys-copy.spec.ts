import { flushPromises } from '@vue/test-utils'
import { mountInHost } from '@/tests/host'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import ApiKeysPage from '@/pages/ApiKeysPage.vue'
import { keysApi } from '@/api'
import type { ApiKeyDto } from '@/api'

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    keysApi: { ...original.keysApi, list: vi.fn(), create: vi.fn(), reveal: vi.fn() },
  }
})

/**
 * PALLADIUM_V1 D1（业主要求①「不需要查看功能，只需要一个复制功能；复制按钮点击后展示对话框，
 * 在对话框里展示密钥」）——**反转** OSMIUM_V1 D2 的「行内显隐钮 + 复制直写剪贴板、零弹层」基线。
 *
 * 掩码轨本身不动(V65 的实质是「明文不进列表载荷」，与「明文如何被按需取得」是两件事)：
 * ① 行内**无**「查看」入口(`keys-row-reveal` 物理消失)，唯一取密钥动作 = 复制 ⇒ 两个入口
 *   做同一件事的形态不可达；
 * ② 点复制**先开框**、框内才现取明文 ⇒ 挂载与浏览列表全程零 `reveal`；
 * ③ 打开弹层**不写**剪贴板(Q1 拍板：展示与写入分离，禁不可见的静默写入)；
 * ④ 框内复制钮写入的是**完整明文**而非掩码(复制掩码 = 假反馈)；
 * ⑤ 关闭即让明文离开组件态(V84)；
 * ⑥ `reveal` 失败(如主密钥缺失 503)⇒ 不呈现、不写剪贴板、不谎称已复制。
 */

const copyText = vi.hoisted(() => vi.fn(async () => true))
vi.mock('@/lib/copy', async importOriginal => ({
  ...await importOriginal<typeof import('@/lib/copy')>(),
  copyText,
}))

const PLAIN = 'sk-abcdefghijklmnopqrstuvwxyz'
const MASKED = 'sk-abcdef…wxyz'

async function mountWithKey(): Promise<ReturnType<typeof mountInHost>> {
  setActivePinia(createPinia())
  const row = {
    id: 7,
    name: 'ci-key',
    key_prefix: 'sk-abcdef',
    key_suffix: 'wxyz',
    key_masked: MASKED,
    created_at: '2026-09-23T00:00:00Z',
    last_used_at: null,
    is_active: true,
  } satisfies ApiKeyDto
  vi.mocked(keysApi.list).mockResolvedValue({ keys: [row], used: 1, limit: 10 } as never)
  const w = mountInHost(ApiKeysPage)
  await flushPromises()
  return w
}

/** 弹层经 Teleport 挂 body ⇒ 判据只能取真 DOM(本仓既有范式)。 */
function dialog(): Element | null {
  return document.body.querySelector('[data-slot="dialog-content"]')
}

function dialogText(): string {
  return dialog()?.textContent ?? ''
}

function plaintextInput(): HTMLInputElement | null {
  return document.body.querySelector('[data-testid="key-plaintext-value"]')
}

/** 行内动作菜单项经 reka-ui Teleport 挂 body ⇒ 走真 DOM 点击(与弹层同范式)。 */
function clickRowAction(action: string): void {
  const el = document.body.querySelector(`[data-action="${action}"]`)
  if (!el) throw new Error(`body 内未找到菜单项 ${action}`)
  el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
}

/** Teleport _outside_ 包装器 ⇒ 走真 DOM 事件(v-model 靠 input 事件驱动)。 */
function clickInBody(testId: string): void {
  const el = document.body.querySelector(`[data-testid="${testId}"]`)
  if (!el) throw new Error(`body 内未找到 ${testId}`)
  el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
}

describe('ApiKeysPage 密钥查看必经弹层 (PROTACTINIUM D7 令⑧;V84 改判反转)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    document.body.innerHTML = ''
  })

  it('行内只有掩码与「复制」，无「查看」入口，且挂载期零解密请求', async () => {
    const w = await mountWithKey()
    expect(w.get('[data-testid="keys-row-value"]').text()).toBe(MASKED)
    expect(
      w.find('[data-testid="keys-row-reveal"]').exists(),
      '行内「查看/隐藏」钮禁回潮(业主要求①)',
    ).toBe(false)
    expect(document.body.textContent ?? '', '明文不得出现在页面任何处').not.toContain(PLAIN)
    expect(vi.mocked(keysApi.reveal), '浏览列表不得顺手 reveal').not.toHaveBeenCalled()
    w.unmount()
  })

  it('点复制 = 先开框再现取明文；打开本身不写剪贴板', async () => {
    const w = await mountWithKey()
    vi.mocked(keysApi.reveal).mockResolvedValue(PLAIN)

    // WO-120 令⑤:动作收进「更多」图标菜单(菜单项 data-action=view)
    await w.get('[data-testid="row-more"]').trigger('click')
    await flushPromises()
    clickRowAction('view')
    await flushPromises()

    expect(dialog(), '复制必须弹出对话框').not.toBeNull()
    expect(keysApi.reveal).toHaveBeenCalledTimes(1)
    expect(keysApi.reveal).toHaveBeenCalledWith(7)
    expect(plaintextInput()?.value, '框内展示完整密钥').toBe(PLAIN)
    expect(copyText, '打开弹层不等于写剪贴板(Q1)').not.toHaveBeenCalled()
    w.unmount()
  })

  it('框内复制钮写入完整明文(而非掩码)', async () => {
    const w = await mountWithKey()
    vi.mocked(keysApi.reveal).mockResolvedValue(PLAIN)
    await w.get('[data-testid="row-more"]').trigger('click')
    await flushPromises()
    clickRowAction('view')
    await flushPromises()

    expect(document.body.querySelector('[data-testid="key-plaintext-copy"]'), '框内须有复制钮').not.toBeNull()
    clickInBody('key-plaintext-copy')
    await flushPromises()

    expect(copyText).toHaveBeenCalledWith(PLAIN)
    expect(copyText.mock.calls.flat().join()).not.toContain('…')
    w.unmount()
  })

  it('关闭即让明文离开组件态(V84)', async () => {
    const w = await mountWithKey()
    vi.mocked(keysApi.reveal).mockResolvedValue(PLAIN)
    await w.get('[data-testid="row-more"]').trigger('click')
    await flushPromises()
    clickRowAction('view')
    await flushPromises()
    expect(dialogText()).not.toBe('')

    clickInBody('key-plaintext-close')
    await flushPromises()

    expect(dialog(), '弹层应已关闭').toBeNull()
    expect(document.body.textContent ?? '', '关闭后明文不得残留').not.toContain(PLAIN)
    w.unmount()
  })

  it('reveal 失败：不呈现、不写剪贴板、不谎称已复制', async () => {
    const w = await mountWithKey()
    vi.mocked(keysApi.reveal).mockRejectedValue(new Error('secret_unavailable'))
    await w.get('[data-testid="row-more"]').trigger('click')
    await flushPromises()
    clickRowAction('view')
    await flushPromises()

    expect(dialog(), '取不到明文就不留空框').toBeNull()
    expect(copyText).not.toHaveBeenCalled()
    expect(w.get('[data-testid="keys-row-value"]').text()).toBe(MASKED)
    w.unmount()
  })

  it('创建态共用同一枚弹层：值来自一次性响应，零二次 reveal', async () => {
    const w = await mountWithKey()
    vi.mocked(keysApi.create).mockResolvedValue({
      id: 8,
      name: 'fresh',
      key: PLAIN,
      key_masked: MASKED,
      key_prefix: 'sk-abcdef',
      key_suffix: 'wxyz',
      created_at: '2026-09-27T00:00:00Z',
      last_used_at: null,
      is_active: true,
    } as never)
    await w.get('[data-testid="keys-create"]').trigger('click')
    await flushPromises()

    // 创建对话框同样 Teleport 到 body ⇒ 填值与提交都走真 DOM。
    // 提交用 `submit` 事件而非点钮:jsdom 不会因点 `type=submit` 钮发 submit 事件,
    // 而 `@submit.prevent` 正是本页的提交腿(点钮会「看起来没反应」)。
    const input = document.body.querySelector('#key-name') as HTMLInputElement
    expect(input, '创建弹层应已挂载').not.toBeNull()
    input.value = 'fresh'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    await flushPromises()
    const form = input.closest('form')
    expect(form, '创建弹层内应有表单').not.toBeNull()
    form!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    await flushPromises()

    // 只准剩下明文弹层这一枚(创建框须已关)⇒ 断「同一载体」而非「页面上恰好有个框」
    const open = document.body.querySelectorAll('[data-slot="dialog-content"]')
    expect(open.length, `应只剩一枚弹层,实为 ${open.length}`).toBe(1)
    expect(open[0]!.querySelector('[data-testid="key-plaintext-value"]'), '创建成功走同一载体(禁第二份明文弹层实现)').not.toBeNull()
    expect(plaintextInput()?.value).toBe(PLAIN)
    expect(keysApi.reveal, '创建响应已含明文,不该再多取一次').not.toHaveBeenCalled()
    w.unmount()
  })
})
