import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h as render, nextTick } from 'vue'
import { TooltipProvider } from '@/components/ui/tooltip'
import PlaygroundPage from '@/pages/PlaygroundPage.vue'
import { t } from '@/locales'
import { notifyErrorText } from '@/lib/notify'
import type { ChatMessageInput } from '@/api'

/**
 * LUMEN_V1 D9(业主要求⑧:调试台信息支持流式输出)。
 *
 * 本 spec 的**存在理由**是钉住一条 JS 语义:写 `ref` 数组内对象必须走
 * `entries.value[i]`(reactive proxy)路径,持有 push 前的 raw 引用直接改字段
 * 不触发任何渲染 ⇒ 「流式」在 UI 上退化为「最后一次性吐出」。
 * 既有 e2e(`j10`)以纯 JSON mock 上游驱动,结构上不可能发现此缺陷(其注释自认
 * 「零增量」),故本件是这条契约的唯一可执行判据。
 *
 * 判据是**渲染结果**,不是代码形态:第一帧增量落地后气泡文本必须已经出现该增量。
 */

interface Harness {
  calls: Array<{
    opts: { stream: boolean, messages: ChatMessageInput[], reasoning_effort?: string, max_tokens?: number }
    cb: {
      onDelta: (d: string) => void
      onUsage: (u: unknown) => void
      onReasoning?: (d: string) => void
      onModel?: (m: string) => void
      onFinish?: (reason: string) => void
    }
  }>
  settle: (() => void) | null
  /** 调试台候选拉取的视图参数(PROTACTINIUM D6 消费面断言) */
  catalogView: string | null
}

const h: Harness = vi.hoisted(() => ({ calls: [], settle: null, catalogView: null as string | null })) as unknown as Harness

vi.mock('@/lib/notify', async (importOriginal) => ({
  ...await importOriginal<typeof import('@/lib/notify')>(),
  notifyErrorText: vi.fn(),
}))

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    // STACK_V1 SD-02:页面现从单一出口 `@/api` 取 `ApiError`/`normalizeError`,
    // 整颗替换会把它们抹成 undefined ⇒ 保留原模块,只换 gatewayApi.models。
    ...original,
    gatewayApi: {
      ...original.gatewayApi,
      catalogModels: vi.fn(async (opts?: { view?: string }) => {
        h.catalogView = opts?.view ?? null
        return {
          object: 'list',
          window_days: 30,
          scope: h.catalogView,
          data: [{ id: 1, name: 'vm-chat' }],
          total: 1,
        }
      }),
    },
  }
})

vi.mock('@/api/sse', async (importOriginal) => ({
  ...await importOriginal<typeof import('@/api/sse')>(),
  streamChatCompletion: vi.fn(
    (opts: Harness['calls'][number]['opts'], cb: Harness['calls'][number]['cb']) =>
      new Promise<void>((resolve) => {
        h.calls.push({ opts, cb })
        h.settle = resolve
      }),
  ),
}))

function mountPage() {
  return mount(defineComponent({
    setup: () => () => render(TooltipProvider, null, { default: () => render(PlaygroundPage) }),
  }))
}

beforeEach(() => {
  vi.mocked(notifyErrorText).mockClear()
  h.calls.length = 0
  h.settle = null
})

/** 取最近一次上行请求的消息序列(角色:正文)。 */
function sent(turn: number) {
  return h.calls[turn]!.opts.messages.map(m => `${m.role}:${typeof m.content === 'string' ? m.content : JSON.stringify(m.content)}`)
}

async function attachImage(wrapper: ReturnType<typeof mountPage>, name = 'sample.png', type = 'image/png') {
  const input = wrapper.get('[data-testid="pg-attachment-input"]')
  Object.defineProperty(input.element, 'files', { value: [new File(['png'], name, { type })], configurable: true })
  await input.trigger('change')
  await vi.waitFor(() => expect(wrapper.find('[data-testid="pg-image-preview"]').exists()).toBe(true))
}

describe('PlaygroundPage 流式回显 (LUMEN D9)', () => {
  it.each(['clear', 'unmount'])('图片读取在%s后失效，迟到失败不回写或弹吐司', async (action) => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-testid="pg-prompt"]').setValue('hello')
    await wrapper.get('[data-testid="pg-send"]').trigger('click')
    h.settle!()
    await flushPromises()
    let fail!: () => void
    const Reader = class {
      onerror: (() => void) | null = null
      onabort: (() => void) | null = null
      readAsDataURL() { fail = () => this.onerror?.() }
    }
    vi.stubGlobal('FileReader', Reader)
    try {
      const input = wrapper.get('[data-testid="pg-attachment-input"]')
      Object.defineProperty(input.element, 'files', { value: [new File(['png'], 'late.png', { type: 'image/png' })], configurable: true })
      await input.trigger('change')
      if (action === 'unmount') wrapper.unmount()
      else await wrapper.findAll('button').find(button => button.attributes('aria-label') === t('playground.clear'))!.trigger('click')
      fail()
      await flushPromises()
      expect(notifyErrorText).not.toHaveBeenCalled()
      if (action === 'clear') {
        expect(wrapper.find('[data-testid="pg-error"]').exists()).toBe(false)
        expect(wrapper.find('[data-testid="pg-image-preview"]').exists()).toBe(false)
        wrapper.unmount()
      }
    }
    finally { vi.unstubAllGlobals() }
  })
  it('图片选择/移除、纯图发送、编辑保留图片且后续会话保真', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await attachImage(wrapper)
    expect(wrapper.get('[data-testid="pg-image-preview"]').attributes('src')).toBe('data:image/png;base64,cG5n')
    await wrapper.get('[data-testid="pg-remove-attachment"]').trigger('click')
    expect(wrapper.find('[data-testid="pg-image-preview"]').exists()).toBe(false)
    expect(wrapper.get('[data-testid="pg-send"]').attributes('disabled')).toBeDefined()
    await attachImage(wrapper)
    await wrapper.get('[data-testid="pg-send"]').trigger('click')
    const imagePart = { type: 'image_url', image_url: { url: 'data:image/png;base64,cG5n' } }
    expect(h.calls[0]!.opts.messages[0]!.content).toEqual([imagePart])
    expect(wrapper.find('[data-testid="pg-image-preview"]').exists()).toBe(false)
    expect(wrapper.get('[data-testid="pg-message-image"]').attributes('alt')).toBe('sample.png')
    h.calls[0]!.cb.onDelta('answer')
    h.settle!()
    await flushPromises()
    await wrapper.get('[data-testid="pg-edit-msg"]').trigger('click')
    expect((wrapper.get('[data-testid="pg-prompt"]').element as HTMLTextAreaElement).value, '纯图消息编辑回填空文本').toBe('')
    await wrapper.get('[data-testid="pg-prompt"]').setValue('describe')
    await wrapper.get('[data-testid="pg-send"]').trigger('click')
    expect(h.calls[1]!.opts.messages[0]!.content).toEqual([{ type: 'text', text: 'describe' }, imagePart])
    h.calls[1]!.cb.onDelta('answer2')
    h.settle!()
    await flushPromises()
    await wrapper.get('[data-testid="pg-prompt"]').setValue('next')
    await wrapper.get('[data-testid="pg-send"]').trigger('click')
    expect(h.calls[2]!.opts.messages[0]!.content).toEqual([{ type: 'text', text: 'describe' }, imagePart])
    h.settle!()
    await flushPromises()
    wrapper.unmount()
  })

  it('UNTRISEPTIUM 令①:未知类型按 file 附件放行(不阉割);超限附件错误可感知', async () => {
    const wrapper = mountPage()
    await flushPromises()
    // SVG 不再被类型白名单拒收 —— 归类为 file 附件(网关 OpenAI 入口对 parts
    // 无类型白名单,raw_body 逐字透传;上游不认 = 诚实错误透传)。
    const input = wrapper.get('[data-testid="pg-attachment-input"]')
    Object.defineProperty(input.element, 'files', { value: [new File(['svg'], 'sample.svg', { type: 'image/svg+xml' })], configurable: true })
    await input.trigger('change')
    await vi.waitFor(() => expect(wrapper.find('[data-testid="pg-attachment-chip"]').exists()).toBe(true))
    expect(wrapper.find('[data-testid="pg-error"]').exists()).toBe(false)
    expect(h.calls).toHaveLength(0)
    // 超限:单件 > 4MiB ⇒ attachmentTooLarge,不加入会话
    const big = wrapper.get('[data-testid="pg-attachment-input"]')
    Object.defineProperty(big.element, 'files', { value: [new File([new Uint8Array(4 * 1024 * 1024 + 1)], 'big.bin', { type: 'application/octet-stream' })], configurable: true })
    await big.trigger('change')
    await flushPromises()
    expect(wrapper.get('[data-testid="pg-error"]').text()).toBe(t('playground.attachmentTooLarge'))
    wrapper.unmount()
  })

  it('完整会话过大时保留草稿，零HTTP请求', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const text = 'x'.repeat(8 * 1024 * 1024)
    await wrapper.get('[data-testid="pg-prompt"]').setValue(text)
    await wrapper.get('[data-testid="pg-send"]').trigger('click')
    expect(h.calls).toHaveLength(0)
    expect(wrapper.get('[data-testid="pg-error"]').text()).toBe(t('playground.requestTooLarge'))
    expect((wrapper.get('[data-testid="pg-prompt"]').element as HTMLTextAreaElement).value).toBe(text)
    wrapper.unmount()
  })
  it('model-source-platform-view: 调试台候选 = 全量平台模型(PROTACTINIUM D6 令⑦)', async () => {
    mountPage()
    await flushPromises()
    // 「只要有平台模型就要求是支持使用的,和有没有映射上游模型无关」——
    // 消费面必须吃 `?view=platform`(selectable 按 routable>0 过滤 = 业主点名
    // 禁止的「无映射即不可用」事前隐藏逻辑,已退役)。
    expect(h.catalogView).toBe('platform')
  })

  it('streaming-repaints-per-delta: 每帧增量即时进入 DOM(非末尾一次性出现)', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('hello')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')

    const body = () => wrapper.find('[data-testid="pg-messages"]').text()
    expect(h.calls).toHaveLength(1)
    expect(h.calls[0]!.opts.stream).toBe(true)

    h.calls[0]!.cb.onDelta('alpha')
    await nextTick()
    expect(body()).toContain('alpha')

    h.calls[0]!.cb.onDelta(' beta')
    await nextTick()
    expect(body()).toContain('alpha beta')

    h.settle!()
    await flushPromises()
    expect(body()).toContain('alpha beta')
    wrapper.unmount()
  })

  it('assistant-placeholder-not-resent: 本轮占位不得混入上行上下文', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('one')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    // 首轮:仅 [user];旧实现因 `e === assistant` 恒 false 而多送一条 assistant:(空)
    expect(sent(0)).toEqual(['user:one'])

    h.calls[0]!.cb.onDelta('reply-one')
    h.settle!()
    await flushPromises()

    await wrapper.find('[data-testid="pg-prompt"]').setValue('two')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    // 次轮:历史 + 新问题,零空串
    expect(sent(1)).toEqual(['user:one', 'assistant:reply-one', 'user:two'])
    expect(sent(1).some(s => s.endsWith(':'))).toBe(false)

    h.settle!()
    await flushPromises()
    wrapper.unmount()
  })

  /**
   * RHODIUM_V1 D4(业主要求④):「接收的消息都要显示模型名称(模型 ID)」。
   * 名字来自**回程**(`onModel`),不是本页选择的串 ⇒ 界面署名与实际应答者同源。
   */
  it('reply-carries-model-name: 回程 model 落到该条气泡头部', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('hi')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')

    // 首帧之前无署名(禁伪造模型名)
    expect(wrapper.find('[data-testid="pg-msg-model-1"]').exists()).toBe(false)
    h.calls[0]!.cb.onModel?.('vm-chat')
    h.calls[0]!.cb.onDelta('pong')
    await nextTick()
    expect(wrapper.get('[data-testid="pg-msg-model-1"]').text()).toBe('vm-chat')

    h.settle!()
    await flushPromises()
    wrapper.unmount()
  })

  /**
   * RHODIUM_V1 D4(要求④):思考强度可选,且「跟随缺省」= **不发该字段**
   * (发 null 会被方言层解读成显式关闭思考 = 伪装用户意图)。
   */
  it('reasoning-effort: 缺省档零字段,选定档原样上行', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('one')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    expect(h.calls[0]!.opts.reasoning_effort, '缺省不得发思考强度字段').toBeUndefined()

    h.settle!()
    await flushPromises()

    // VANADIUM_V1 D6(第二十一次后令⑤,V116):载体 = 与「模型」同族的 `Select`。
    // 「选定档原样上行」这条判据**不再靠点开浮层**驱动 —— 它在纯函数用例里
    // (`lib/__tests__/playground-request.spec`),真开合在 e2e `j10`(ADR-VA-2:
    // 判据不可执行时下移判据,不换控件迁就 jsdom)。
    // UNQUADNILIUM_V1 令①:参数面收进输入框工具条 Popover(teleport 到 body)——
    // 先点开面板,再从 document 面取触发器判载体。
    await wrapper.get('[data-testid="pg-params"]').trigger('click')
    await flushPromises()
    const effort = document.body.querySelector('[data-testid="pg-effort"]') as HTMLElement | null
    expect(effort, '参数面板打开后应浮出思考强度触发器').toBeTruthy()
    expect(effort!.closest('[data-slot*="select"]'), '思考强度必须是 reka Select 家族件').toBeTruthy()
  })

  /**
   * DYSPROSIUM_V1 D2(V-DY-03):发送⇄停止 = 单枚按钮单枚 MorphIcon —— 业主文档 §8.6
   * 「播放/暂停类切换须 MorphIcon 动态变形」;旧 v-if/v-else 双钮换装 = 整体换件,
   * 零变形过渡面。判据 = 按钮区 MorphIcon **恒 1 枚** + `pg-send`/`pg-stop` 互斥在位。
   */
  it('send-stop-single-instance-morph: 发送⇄停止为单枚 MorphIcon prop 驱动', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('hello')

    const sendBtn = wrapper.get('[data-testid="pg-send"]')
    expect(wrapper.find('[data-testid="pg-stop"]').exists(), '空闲态不得有 pg-stop').toBe(false)
    expect(sendBtn.findAll('svg'), '发送钮恰一枚 MorphIcon 实例').toHaveLength(1)
    expect(sendBtn.attributes('aria-label')).toBe(t('playground.send'))

    await sendBtn.trigger('click')
    await nextTick()

    const stopBtn = wrapper.get('[data-testid="pg-stop"]')
    expect(stopBtn.findAll('svg'), '流式态仍恰一枚 MorphIcon(变形而非换件)').toHaveLength(1)
    expect(stopBtn.attributes('aria-label'), '停止语义随态切换').toBe(t('playground.stop'))

    h.settle!()
    await flushPromises()
    wrapper.unmount()
  })

  /**
   * 令:已发送消息可重新编辑与发送 —— 点击编辑回填底部输入框,发送 = 截断该条及其后
   * 全部消息、以输入框内容替换并自动重发;取消 = 清空输入并退出编辑态。
   */
  it('edit-resend: 编辑回填输入框 → 取消零副作用 → 截断重发', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('one')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    h.calls[0]!.cb.onDelta('reply-one')
    h.settle!()
    await flushPromises()

    const body = () => wrapper.find('[data-testid="pg-messages"]').text()
    const prompt = wrapper.get('[data-testid="pg-prompt"]')
    const promptValue = () => (prompt.element as HTMLTextAreaElement).value
    expect(body()).toContain('reply-one')

    // 编辑第一条用户消息 → 原文回填输入框 + 编辑态回执
    await wrapper.find('[data-testid="pg-edit-msg"]').trigger('click')
    expect(promptValue(), '编辑应把原文回填到底部输入框').toBe('one')
    expect(wrapper.get('[data-testid="pg-editing-banner"]').text()).toContain('1')
    // 取消 → 清空输入并退出编辑态,消息体未变
    await wrapper.find('[data-testid="pg-edit-cancel"]').trigger('click')
    expect(wrapper.find('[data-testid="pg-editing-banner"]').exists(), '取消应退出编辑态').toBe(false)
    expect(promptValue(), '取消应清空输入').toBe('')
    expect(body()).toContain('reply-one')

    // 重新进入编辑态并发送 → 截断重发
    await wrapper.find('[data-testid="pg-edit-msg"]').trigger('click')
    await prompt.setValue('one-edited')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    await flushPromises()

    expect(sent(1), '重发上行 = 仅编辑后的消息,旧回复不得混入').toEqual(['user:one-edited'])
    expect(body()).toContain('one-edited')
    expect(body(), '旧回复应被截断消失').not.toContain('reply-one')

    h.settle!()
    await flushPromises()
    wrapper.unmount()
  })

  it('default-request-no-max-tokens: 未手动设置时不携带 max_tokens', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('hello')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    expect(h.calls[0]!.opts.max_tokens, '默认必须交给上游默认,不得发送 1024').toBeUndefined()
    h.settle!()
    await flushPromises()
    wrapper.unmount()
  })

  it('finish-length: 截断提示 + 继续生成(不带新 user 消息)', async () => {
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.find('[data-testid="pg-prompt"]').setValue('hello')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    h.calls[0]!.cb.onDelta('partial')
    h.calls[0]!.cb.onFinish?.('length')
    h.settle!()
    await flushPromises()

    expect(wrapper.get('[data-testid="pg-truncated"]').text()).toBe(t('playground.truncatedNotice'))
    await wrapper.get('[data-testid="pg-continue"]').trigger('click')
    await flushPromises()

    expect(h.calls, '继续生成 = 追加新一轮请求').toHaveLength(2)
    expect(sent(1), '继续生成不得新增/重复 user 消息').toEqual(['user:hello', 'assistant:partial'])
    h.calls[1]!.cb.onFinish?.('stop')
    h.settle!()
    await flushPromises()
    expect(wrapper.find('[data-testid="pg-truncated"]').exists(), '非截断结束不显示提示').toBe(false)
    wrapper.unmount()
  })

  it('empty-response: 空正文不显示 …，思考-only 与全空各有明确文案', async () => {
    const wrapper = mountPage()
    await flushPromises()
    const body = () => wrapper.find('[data-testid="pg-messages"]').text()

    await wrapper.find('[data-testid="pg-prompt"]').setValue('hello')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    h.settle!()
    await flushPromises()
    expect(body()).not.toContain('…')
    expect(body()).toContain(t('playground.emptyResponse'))

    await wrapper.find('[data-testid="pg-prompt"]').setValue('again')
    await wrapper.find('[data-testid="pg-send"]').trigger('click')
    h.calls[1]!.cb.onReasoning?.('想')
    h.settle!()
    await flushPromises()
    expect(body()).not.toContain('…')
    expect(body()).toContain(t('playground.reasoningOnlyNotice'))
    wrapper.unmount()
  })
})
