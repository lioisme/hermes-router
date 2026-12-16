<script setup lang="ts">
import { Brain, Eraser, Paperclip, Pencil, SendHorizontal, SlidersHorizontal, Square, CircleUserRound, TriangleAlert, MessagesSquare, X } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { ApiError, apiErrorMessage, gatewayApi, normalizeError, streamChatCompletion, serializeChatRequest, type ChatMessageInput, type ChatUsage } from '@/api'
import { notifyError, notifyErrorText, notifySuccess } from '@/lib/notify'
import { EMPTY_VALUE } from '@/lib/format'
import { Input } from '@/components/ui/input'
import { formatNumber } from '@/lib/money'
import { useAsyncData } from '@/composables/useAsyncData'
import { t, type MessageKey } from '@/locales'
import { PageHeader, TooltipIconButton } from '@/lib/components'
import { NumberInput } from '@/lib/components'
import {
  Alert,
  AlertDescription,
} from '@/components/ui/alert'
import { Avatar, AvatarFallback } from '@/components/ui/avatar'
import {
  Bubble,
  BubbleContent,
  BubbleGroup,
} from '@/components/ui/bubble'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
} from '@/components/ui/card'
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Field, FieldLabel } from '@/components/ui/field'
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupTextarea,
} from '@/components/ui/input-group'
import { Kbd, KbdGroup } from '@/components/ui/kbd'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Message, MessageAvatar, MessageContent, MessageHeader } from '@/components/ui/message'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Slider } from '@/components/ui/slider'
import { Spinner } from '@/components/ui/spinner'
import { ModelIcon } from '@/lib/components'
import { renderAssistantHtml } from '@/lib/domain/assistantRender'
import { Switch } from '@/components/ui/switch'
import { EFFORT_VALUES as PLAYGROUND_EFFORTS, EFFORT_CUSTOM_DEFAULT, buildPlaygroundRequest, playgroundContent, readPlaygroundAttachment, type PlaygroundAttachment } from '@/lib/domain/playground'
import { Textarea } from '@/components/ui/textarea'

interface ChatEntry {
  role: 'user' | 'assistant'
  content: string
  attachments?: PlaygroundAttachment[]
  /** UNTRISEPTIUM_V1 令①:思维链(网关透传的 reasoning_content/reasoning/thinking) */
  reasoning?: string
  /** RHODIUM_V1 D4(业主要求④):回程模型标识(流式取首帧、非流式取信封) */
  model?: string
  /** 回程 finish_reason(`length` = 输出被生成长度截断) */
  finishReason?: string
}

/**
 * PROTACTINIUM_V1 D6（令⑦；ASTATINE_V1 D9 改判）：调试台候选 = **全量活跃
 * 平台模型** —— 「只要有平台模型就要求是支持使用的，和有没有映射上游模型无关」。
 *
 * 旧形态吃 `?view=selectable`（按 `routable > 0` 过滤）：零映射模型被事前
 * 隐藏 ⇒ 空态「暂无可用模型，无法调试」—— 正是业主点名禁止的
 * 「无映射即不可用」逻辑。现改吃 `?view=platform`（全量活跃 + 可用率状态器）；
 * 无上游映射的模型调用 = 诚实错误（`no_physical_models_routed`）+ 就地引导
 * 文案（错误卡），**禁**以列表事前隐藏代替。
 */
const modelsHandle = useAsyncData(signal =>
  gatewayApi.catalogModels({ view: 'platform', signal }))
const models = computed(() => modelsHandle.data.value?.data ?? [])
const selectedModel = ref<string>('')

// 候选集变化（重取/重试）时校正选中：当前模型已不可用 ⇒ 回落到第一枚。
// 禁保留一个已不在列表里的名字（发送时才 404 = 空态之后第二次失败）。
watch(models, (list) => {
  if (!list.some(m => m.name === selectedModel.value)) {
    selectedModel.value = list[0]?.name ?? ''
  }
}, { immediate: true })

// 参数
const temperature = ref(0.7)
const topP = ref(1)
const maxTokens = ref<number | undefined>(undefined)
// UNTRISEPTIUM_V1 令①:标准参数面补全(stop/penalties/seed/top_k;值缺省 = 字段缺席)
const stopInput = ref('')
const presencePenalty = ref<number | undefined>(undefined)
const frequencyPenalty = ref<number | undefined>(undefined)
const seed = ref<number | undefined>(undefined)
const topK = ref<number | undefined>(undefined)
/** stop 输入 = 逗号分隔 → 数组(去空;引号内逗号不做特殊解析 —— 调试台语义从简) */
const stopTokens = computed(() =>
  stopInput.value.split(',').map(s => s.trim()).filter(s => s.length > 0),
)
/**
 * 思考强度档位(RHODIUM_V1 D4,业主要求④;HOLMIUM_V1 D8 全量)。
 * `default` = **不发送该字段**(默认行为交回模型/上游;reka Select 不接受空串值,
 * 故用显式哨兵)。档位名是通用 wire 串,与具体模型无关 —— V9 能力无关纪律:
 * 禁按 model 名灰化或裁剪选项,不支持即由上游错误透传兜底。
 * HOLMIUM_V1 D8(令⑧):新增 `custom` 数值档 —— canonical wire 是 `Option<String>`
 * 透传,数值思考强度方言将 thinkingBudget 转成数值串上行,旧 UI 只到预设枚举 ⇒
 * 数值思考强度不可达;custom 选中时浮出数值输入,`String(n)` 上行。
 */
type EffortValue = (typeof PLAYGROUND_EFFORTS)[number]
const EFFORT_LABELS: Record<EffortValue, MessageKey> = {  default: 'playground.effortDefault',
  minimal: 'playground.effortMinimal',
  low: 'playground.effortLow',
  medium: 'playground.effortMedium',
  high: 'playground.effortHigh',
  custom: 'playground.effortCustom',
}
const effortOptions = computed(() => PLAYGROUND_EFFORTS.map(v => ({ value: v, label: t(EFFORT_LABELS[v]) })))
const reasoningEffort = ref<EffortValue>('default')
/** HOLMIUM_V1 D8:custom 数值档输入(custom 选中时生效;预填 = 单源常量) */
const customEffort = ref<number | undefined>(EFFORT_CUSTOM_DEFAULT)
/** 上行思考强度 = custom 档取数值(空输入回落预填),其余取枚举(装配纯函数消费) */
const effectiveEffort = computed<EffortValue | number>(() =>
  reasoningEffort.value === 'custom'
    ? (customEffort.value ?? EFFORT_CUSTOM_DEFAULT)
    : reasoningEffort.value,
)
const streamEnabled = ref(true)
const systemPrompt = ref('')

// 会话
const entries = ref<ChatEntry[]>([])
const input = ref('')
// UNTRISEPTIUM_V1 令①:图片之外补音频与文件附件(单件 4MiB、单消息合计 6MiB 不变)
const attachments = ref<PlaygroundAttachment[]>([])
const attachmentInput = ref<{ inputElement: HTMLInputElement | null } | null>(null)
const readingAttachments = ref(false)
let attachmentSelection = 0

function attachmentSize(a: PlaygroundAttachment): number {
  return a.kind === 'image' || a.kind === 'video' ? a.url.length : a.data.length
}

async function selectAttachments(event: Event) {
  const target = event.target as HTMLInputElement
  const files = Array.from(target.files ?? [])
  target.value = ''
  if (readingAttachments.value || streaming.value || files.length === 0) return
  const selection = ++attachmentSelection
  readingAttachments.value = true
  try {
    for (const file of files) {
      const attachment = await readPlaygroundAttachment(file)
      if (selection !== attachmentSelection) return
      const total = attachments.value.reduce((size, item) => size + attachmentSize(item), attachmentSize(attachment))
      if (total > 6 * 1024 * 1024) {
        throw new Error('attachmentTooLarge')
      }
      attachments.value.push(attachment)
    }
  }
  catch (error) {
    if (selection !== attachmentSelection) return
    const key = error instanceof Error ? error.message : ''
    sendError.value = key === 'attachmentTooLarge' ? t('playground.attachmentTooLarge') : t('playground.attachmentReadFailed')
    notifyErrorText(sendError.value)
  }
  finally {
    if (selection === attachmentSelection) readingAttachments.value = false
  }
}

onBeforeUnmount(() => {
  attachmentSelection++
  abortController?.abort()
})

const streaming = ref(false)
const usage = ref<ChatUsage | null>(null)
const sendError = ref<string | null>(null)
let abortController: AbortController | null = null

// 令:编辑态 = 被编辑的唯一用户消息下标;文本回填底部输入框,发送 = 截断重发
const editingIndex = ref<number | null>(null)

// UNTRISEPTIUM_V1 令①:思维链面板开合(按气泡;缺省收起,点开才渲染可见)。
// MAGNESIUM_V1 D7:官方 `ui/collapsible` 承载 aria-expanded/controls,禁手写 v-show 开关。

// OBSIDIAN D8:滚动改哨兵 scrollIntoView(旧实现 querySelector 抓 ScrollArea 内部
// viewport 节点,依赖 vendored 组件 DOM 结构 = 脆弱);哨兵随内容尾部滚动即可。
const sentinel = ref<HTMLElement | null>(null)

async function scrollToBottom() {
  await nextTick()
  sentinel.value?.scrollIntoView({ block: 'end' })
}

function mapError(err: ApiError): string {
  if (err.status === 413) return t('playground.requestTooLarge')
  if (err.status === 403 || err.code === 'insufficient_quota') return t('playground.errNoSubscription')
  if (err.code === 'model_not_found') return t('playground.errModelNotFound')
  if (err.code === 'rate_limit_exceeded') return t('playground.errRateLimited', { seconds: err.retryAfter ?? 60 })
  // PROTACTINIUM D6(令⑦):无上游映射 = 诚实错误 + 就地引导(禁事前隐藏)
  if (err.status === 503 || err.code === 'no_physical_models_routed') return t('playground.errNoRouteMessage')
  if (err.status === 502) return t('playground.errUpstream')
  // HORIZON_V1 D7(TST-08):后端英文串禁直穿,走稳定码/通用文案归一
  return apiErrorMessage(err)
}

/**
 * HOLMIUM_V1 D8(令⑧):发送链拆两段 —— `pushUserMessage` 只负责入会话并返回
 * assistant 占位下标,`runRequest` 负责组包与流式;编辑保存后「截断 → 追加占位 →
 * `runRequest`」与普通发送共用同一路径(旧「跳过末位下标」魔法退役,统一改判为
 * 「空 assistant 占位不上行」的语义规则 —— LUMEN D9 不变量等价且编辑路径可复用)。
 */
function pushUserMessage(text: string): number {
  entries.value.push({ role: 'user', content: text, attachments: attachments.value.length ? [...attachments.value] : undefined })
  entries.value.push({ role: 'assistant', content: '' })
  return entries.value.length - 1
}

function requestFor(messages: ChatEntry[]) {
  const payloadMessages: ChatMessageInput[] = []
  if (systemPrompt.value.trim()) {
    payloadMessages.push({ role: 'system', content: systemPrompt.value.trim() })
  }
  messages.forEach((e) => {
    if (e.role === 'assistant' && e.content === '') return
    payloadMessages.push({ role: e.role, content: playgroundContent(e.content, e.attachments) })
  })
  return buildPlaygroundRequest({
    model: selectedModel.value,
    messages: payloadMessages,
    temperature: temperature.value,
    topP: topP.value,
    maxTokens: maxTokens.value,
    stop: stopTokens.value,
    presencePenalty: presencePenalty.value,
    frequencyPenalty: frequencyPenalty.value,
    seed: seed.value,
    topK: topK.value,
    effort: effectiveEffort.value,
    stream: streamEnabled.value,
  })
}

function requestFits(messages: ChatEntry[]): boolean {
  try {
    serializeChatRequest(requestFor(messages))
    return true
  }
  catch {
    sendError.value = t('playground.requestTooLarge')
    notifyErrorText(sendError.value)
    return false
  }
}

function runRequest(ai: number): void {
  streaming.value = true
  abortController = new AbortController()
  streamChatCompletion({
    ...requestFor(entries.value),
    signal: abortController.signal,
  }, {
    onDelta: (delta) => {
      const slot = entries.value[ai]
      if (slot) slot.content += delta
      void scrollToBottom()
    },
    // UNTRISEPTIUM_V1 令①:思维链增量(网关透传的扩展字段;有则呈现,无则零打扰)
    onReasoning: (delta) => {
      const slot = entries.value[ai]
      if (slot) slot.reasoning = (slot.reasoning ?? '') + delta
      void scrollToBottom()
    },
    // LUMEN V-D9 同纪律:回程元数据也只写下标位,不得持 push 前的 raw 引用
    onModel: (m) => {
      const slot = entries.value[ai]
      if (slot) slot.model = m
    },
    onUsage: (u) => {
      usage.value = u
    },
    // 截断可见化:`length` 由页面提示并提供「继续生成」
    onFinish: (reason) => {
      const slot = entries.value[ai]
      if (slot) slot.finishReason = reason
    },
  })
    .catch((e: unknown) => {
      if (e instanceof DOMException && e.name === 'AbortError') {
        sendError.value = null
        if (entries.value[ai]?.content === '') entries.value.splice(ai, 1)
        return
      }
      // HORIZON_V1 D7(TST-08):流式失败必吐司(内联错误面保留具体文案,
      // 吐司走稳定码归一 —— OBSIDIAN D9 将统一为登记表驱动)
      const apiErr = e instanceof ApiError ? e : normalizeError(e)
      sendError.value = mapError(apiErr)
      if (entries.value[ai]?.content === '') entries.value.splice(ai, 1)
      notifyError(apiErr)
    })
    .finally(() => {
      streaming.value = false
      abortController = null
      void scrollToBottom()
    })
}

function send() {
  if (streaming.value || readingAttachments.value) return
  const text = input.value.trim()
  const editIndex = editingIndex.value
  const original = editIndex === null ? undefined : entries.value[editIndex]
  // 编辑纯附件消息时,原文可为空;附件沿用原消息,新选附件追加
  const editAttachments = original?.attachments ?? []
  if (!text && attachments.value.length === 0 && editAttachments.length === 0) return
  if (!selectedModel.value) {
    sendError.value = t('playground.noModels')
    return
  }
  const outgoingAttachments = [...editAttachments, ...attachments.value]
  const outgoing: ChatEntry = {
    role: 'user',
    content: text,
    attachments: outgoingAttachments.length ? outgoingAttachments : undefined,
  }
  const history = editIndex === null ? entries.value : entries.value.slice(0, editIndex)
  if (!requestFits([...history, outgoing])) return
  sendError.value = null
  usage.value = null
  input.value = ''

  let ai: number
  if (editIndex !== null) {
    // 用输入框内容替换该用户消息,截断其后全部(旧回复/残留占位一并移除)
    editingIndex.value = null
    entries.value = [...history, outgoing]
    entries.value.push({ role: 'assistant', content: '' })
    ai = entries.value.length - 1
  }
  else {
    ai = pushUserMessage(text)
  }
  attachments.value = []
  void scrollToBottom()
  runRequest(ai)
}

/** 进入编辑态:原文回填底部输入框(发送 = 替换该条 + 截断其后 + 重发) */
function startEdit(i: number): void {
  if (streaming.value || entries.value[i]?.role !== 'user') return
  editingIndex.value = i
  input.value = entries.value[i]?.content ?? ''
  attachments.value = []
}

function cancelEdit(): void {
  editingIndex.value = null
  input.value = ''
}

/** 续写:保留现有 assistant 正文作为历史,追加新占位再发一次(不带新 user) */
function continueGeneration(): void {
  if (streaming.value || readingAttachments.value) return
  entries.value.push({ role: 'assistant', content: '' })
  const ai = entries.value.length - 1
  if (!requestFits(entries.value)) {
    entries.value.splice(ai, 1)
    return
  }
  sendError.value = null
  usage.value = null
  void scrollToBottom()
  runRequest(ai)
}

/** 编辑纯附件消息时原文可为空:有原附件/新附件即可发送 */
const canSend = computed(() => {
  if (streaming.value || readingAttachments.value || !selectedModel.value) return false
  if (input.value.trim() || attachments.value.length > 0) return true
  return editingIndex.value !== null && (entries.value[editingIndex.value]?.attachments?.length ?? 0) > 0
})

function stop() {
  // OBSIDIAN D9(业主要求⑭):此前「停止/清空」双缺反馈 ⇒ 用户无法区分
  // 「已停」与「卡住」。中止是用户显式意图,必须确认性回执。
  if (!abortController) return
  abortController.abort()
  notifySuccess('playground.stopped')
}

function clearConversation() {
  attachmentSelection++
  readingAttachments.value = false
  attachments.value = []
  entries.value = []
  editingIndex.value = null
  usage.value = null
  sendError.value = null
  notifySuccess('playground.cleared')
}
</script>

<template>
  <div class="flex h-full min-h-0 flex-col gap-6">
    <PageHeader
      :title="t('playground.title')"
    />

    <!-- UNQUADNILIUM_V1 令①:调试台仅聊天窗 —— 参数配置/清空记录/模型选择全部收进
         输入框工具条(左:选择文件/参数配置/清空记录;右:模型菜单/发送),独立配置卡退役。 -->
    <div class="flex min-h-0 flex-1 flex-col">
      <!-- OBSIDIAN_V1 D8(业主要求⑫):调试台改官方 chat 形态。
           ① 输入区此前是裸 Textarea + size=icon Button 拼装,现走官方
              InputGroup / InputGroupTextarea / InputGroupAddon / InputGroupButton;
           ② 气泡此前手工覆写 padding 与手搓 ▍ 光标,现吃 Bubble 变体 +
              官方 animate-caret-blink;头像是文本 'U'/'AI',现 Avatar 组件 + 图标;
           ③ 错误面此前自定义 destructive div,现 ui/alert;空态现 ui/empty;
           ④ 卡片高度走父级 flex 高度链(移动档 min-h 保底,禁视口魔数)。 -->
      <Card class="flex min-h-[24rem] flex-1 flex-col">
        <CardContent class="flex min-h-0 flex-1 flex-col gap-3 pt-6">
          <Alert
            v-if="sendError"
            variant="destructive"
            data-testid="pg-error"
          >
            <MorphIcon :icon="TriangleAlert" reducedMotion="user" />
            <AlertDescription>{{ sendError }}</AlertDescription>
          </Alert>

          <ScrollArea
            class="min-h-0 flex-1 pr-3"
            data-testid="pg-messages"
          >
            <!-- VANADIUM exempt: 会话条目是本地态(非服务端列表),空态即「还没说话」本体 -->
          <Empty v-if="entries.length === 0">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <MorphIcon :icon="MessagesSquare" reducedMotion="user" />
                </EmptyMedia>
                <EmptyTitle>{{ t('playground.emptyTitle') }}</EmptyTitle>
                <EmptyDescription>{{ t('playground.disclaimer') }}</EmptyDescription>
              </EmptyHeader>
            </Empty>
            <BubbleGroup
              v-else
              class="flex min-h-full flex-col justify-end p-1"
            >
              <Message
                v-for="(e, i) in entries"
                :key="i"
                :align="e.role === 'user' ? 'end' : 'start'"
                class="!flex-col gap-1 data-[align=end]:items-end"
              >
                <MessageAvatar>
                  <Avatar class="size-8">
                    <AvatarFallback class="font-medium">
                      <MorphIcon :icon="CircleUserRound" reducedMotion="user"
                        v-if="e.role === 'user'"
                        class="size-4"
                      />
                      <ModelIcon
                        v-else
                        :name="e.model"
                        size="size-4"
                      />
                    </AvatarFallback>
                  </Avatar>
                </MessageAvatar>
                <MessageContent>
                  <!-- RHODIUM_V1 D4(业主要求④):回复必须署名是哪个模型说的。
                       值取回程 `model`(非流式 = 网关改写后的平台模型名;流式 = SSE 帧),
                       零本地拼装 ⇒ 界面上的名字与实际应答者是同一个串。 -->
                  <MessageHeader
                    v-if="e.model"
                    class="font-mono text-xs text-muted-foreground break-all"
                    :data-testid="`pg-msg-model-${i}`"
                  >
                    {{ e.model }}
                  </MessageHeader>
                  <Bubble
                    :variant="e.role === 'user' ? 'default' : 'outline'"
                    :align="e.role === 'user' ? 'end' : 'start'"
                  >
                      <BubbleContent class="whitespace-pre-wrap break-words leading-relaxed">
                        <!-- UNTRISEPTIUM_V1 令①:思维链面板(有则可折叠呈现;不与正文混排) -->
                        <Collapsible
                          v-if="e.role === 'assistant' && e.reasoning"
                          class="mb-2"
                        >
                          <CollapsibleTrigger as-child>
                            <Button
                              variant="ghost"
                              size="sm"
                              class="text-muted-foreground"
                              :data-testid="`pg-reasoning-toggle-${i}`"
                            >
                              <MorphIcon :icon="Brain" reducedMotion="user" data-icon="inline-start" />
                              {{ t('playground.thinking') }}
                            </Button>
                          </CollapsibleTrigger>
                          <CollapsibleContent>
                            <pre
                              class="mt-1 max-h-60 overflow-y-auto whitespace-pre-wrap break-words rounded-md bg-muted p-2 font-mono text-xs text-foreground"
                              :data-testid="`pg-reasoning-${i}`"
                            >{{ e.reasoning }}</pre>
                          </CollapsibleContent>
                        </Collapsible>
                        <!-- 令①:多模态附件回显(图片缩略;音频/文件 = 名称片) -->
                        <div
                          v-if="e.attachments?.length"
                          class="mb-2 flex flex-wrap gap-2"
                        >
                          <template
                            v-for="(a, attachmentIndex) in e.attachments"
                            :key="attachmentIndex"
                          >
                            <img
                              v-if="a.kind === 'image'"
                              :src="a.url"
                              :alt="a.name"
                              class="h-24 w-24 rounded-md object-contain"
                              data-testid="pg-message-image"
                            >
                            <!-- eslint-disable-next-line vuejs-accessibility/media-has-caption -- 上游生成视频无字幕源 -->
                            <video
                              v-else-if="a.kind === 'video'"
                              :src="a.url"
                              controls
                              preload="metadata"
                              class="h-24 max-w-48 rounded-md"
                              data-testid="pg-message-video"
                            />
                            <!-- eslint-disable-next-line vuejs-accessibility/media-has-caption -- TTS 预览音频无字幕源 -->
                            <audio
                              v-else-if="a.kind === 'audio'"
                              :src="a.data"
                              controls
                              preload="metadata"
                              class="h-8 max-w-48"
                              data-testid="pg-message-audio"
                            />
                            <span
                              v-else
                              class="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-xs text-muted-foreground"
                            >
                              <MorphIcon :icon="Paperclip" reducedMotion="user" class="size-3" />
                              {{ a.name }}
                            </span>
                          </template>
                        </div>
                        <!-- eslint-disable vue/no-v-html --><!-- 助手正文经 DOMPurify 消毒(单源 = lib/assistantRender;script/事件属性剥离) -->
                        <div
                          v-if="e.role === 'assistant'"
                          class="assistant-md w-full min-w-0"
                          data-testid="pg-assistant-md"
                          v-html="renderAssistantHtml(e.content)"
                        />
                        <template v-else>{{ e.content }}</template>
                        <!-- 空正文明确文案(禁 `…` 占位):有思考/无思考两档 -->
                        <p
                          v-if="e.role === 'assistant' && e.content === '' && !streaming"
                          class="text-muted-foreground"
                          :data-testid="`pg-empty-${i}`"
                        >
                          {{ e.reasoning ? t('playground.reasoningOnlyNotice') : t('playground.emptyResponse') }}
                        </p>
                        <span
                          v-if="streaming && i === entries.length - 1 && e.role === 'assistant'"
                          class="animate-caret-blink ml-0.5 inline-block font-mono"
                          aria-hidden="true"
                        >▍</span>
                      </BubbleContent>
                    </Bubble>
                  <!-- finish_reason=length:截断可见化 + 继续生成(仅末条空闲态) -->
                  <div
                    v-if="e.role === 'assistant' && e.finishReason === 'length' && !streaming && i === entries.length - 1"
                    class="mt-1 flex w-full flex-wrap items-center justify-end gap-2"
                  >
                    <span
                      class="text-xs text-muted-foreground"
                      data-testid="pg-truncated"
                    >
                      {{ t('playground.truncatedNotice') }}
                    </span>
                    <Button
                      variant="outline"
                      size="sm"
                      data-testid="pg-continue"
                      @click="continueGeneration"
                    >
                      {{ t('playground.continue') }}
                    </Button>
                  </div>
                  <!-- 用户消息的编辑钮(空闲态可点;MorphIcon Pencil = 单实例 prop 驱动) -->
                  <div
                    v-if="e.role === 'user' && editingIndex !== i"
                    class="mt-1 flex w-full justify-end"
                  >
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      :disabled="streaming"
                      data-testid="pg-edit-msg"
                      :aria-label="t('playground.editMessage')"
                      @click="startEdit(i)"
                    >
                      <MorphIcon :icon="Pencil" reducedMotion="user" />
                    </Button>
                  </div>
                </MessageContent>
              </Message>
            </BubbleGroup>
            <div
              ref="sentinel"
              class="h-px"
            />
          </ScrollArea>

          <div
            v-if="attachments.length"
            class="flex flex-wrap gap-2"
            data-testid="pg-attachments"
          >
            <div
              v-for="(a, attachmentIndex) in attachments"
              :key="attachmentIndex"
              class="relative"
            >
              <img
                v-if="a.kind === 'image'"
                :src="a.url"
                :alt="a.name"
                class="h-20 w-20 rounded-md object-contain"
                data-testid="pg-image-preview"
              >
              <!-- eslint-disable-next-line vuejs-accessibility/media-has-caption -- 上游生成视频无字幕源 -->
              <video
                v-else-if="a.kind === 'video'"
                :src="a.url"
                controls
                preload="metadata"
                class="h-20 max-w-48 rounded-md"
                data-testid="pg-video-preview"
              />
              <!-- eslint-disable-next-line vuejs-accessibility/media-has-caption -- TTS 预览音频无字幕源 -->
              <audio
                v-else-if="a.kind === 'audio'"
                :src="a.data"
                controls
                preload="metadata"
                class="h-8 max-w-48"
                data-testid="pg-audio-preview"
              />
              <span
                v-else
                class="inline-flex max-w-48 items-center gap-1 truncate rounded-md border px-2 py-1.5 text-xs text-muted-foreground"
                data-testid="pg-attachment-chip"
              >
                <MorphIcon :icon="Paperclip" reducedMotion="user" class="size-3 shrink-0" />
                {{ a.name }}
              </span>
              <TooltipIconButton
                :label="t('playground.removeAttachment')"
                :icon="X"
                variant="secondary"
                class="absolute end-0 top-0"
                :disabled="streaming || readingAttachments"
                test-id="pg-remove-attachment"
                @click="attachments.splice(attachmentIndex, 1)"
              />
            </div>
          </div>
          <Input
            ref="attachmentInput"
            type="file"
            multiple
            class="hidden"
            :aria-label="t('playground.attachFile')"
            :disabled="streaming || readingAttachments"
            data-testid="pg-attachment-input"
            @change="selectAttachments"
          />
          <!-- 编辑态回执:被编辑的消息在输入框中;取消 = 清空输入并退出 -->
          <div
            v-if="editingIndex !== null"
            class="flex items-center justify-between gap-2 rounded-md border px-3 py-1.5 text-xs text-muted-foreground"
            data-testid="pg-editing-banner"
          >
            <span>{{ t('playground.editingMessage', { n: editingIndex + 1 }) }}</span>
            <Button
              variant="ghost"
              size="sm"
              data-testid="pg-edit-cancel"
              :disabled="streaming"
              @click="cancelEdit"
            >
              {{ t('playground.editCancel') }}
            </Button>
          </div>
          <!-- InputGroup 是 role=group 的 div(无 as 形参)⇒ 不套 form,
               发送由 Enter keydown 与按钮 click 双通道驱动。 -->
          <InputGroup class="items-end">
            <InputGroupTextarea
              v-model="input"
              :placeholder="t('playground.userPlaceholder')"
              data-testid="pg-prompt"
              class="max-h-40 min-h-12"
              :disabled="streaming"
              @keydown.enter.exact.prevent="send"
            />
            <!-- UNQUADNILIUM_V1 令①:输入框工具条双组 —— 左 = 选择文件/参数配置/清空记录,
                 右 = 模型菜单/发送(模型菜单在发送左侧)。`block-end` 保垂直居底,
                 `justify-between` 分左右两组(twMerge 同组后者胜出),窄屏允许换行。
                 参数配置 = Popover 承载原参数卡全部控件(功能零丢失)。 -->
            <InputGroupAddon align="block-end" class="flex-wrap justify-between gap-2">
              <div class="flex items-center gap-1">
                <InputGroupButton
                  size="icon-sm"
                  :disabled="streaming || readingAttachments"
                  :aria-label="t('playground.attachFile')"
                  data-testid="pg-attach-file"
                  @click="attachmentInput?.inputElement?.click()"
                >
                  <MorphIcon :icon="Paperclip" reducedMotion="user" />
                </InputGroupButton>
                <Popover>
                  <PopoverTrigger as-child>
                    <InputGroupButton
                      size="icon-sm"
                      :aria-label="t('playground.params')"
                      data-testid="pg-params"
                    >
                      <MorphIcon :icon="SlidersHorizontal" reducedMotion="user" />
                    </InputGroupButton>
                  </PopoverTrigger>
                  <PopoverContent class="flex max-h-[60vh] w-80 max-w-[calc(100vw-2rem)] flex-col gap-5 overflow-y-auto p-4" align="start">
                    <Field>
                      <div class="flex items-center justify-between">
                        <FieldLabel for="pg-temperature">{{ t('playground.temperature') }}</FieldLabel>
                        <span class="text-sm tabular-nums text-muted-foreground">{{ temperature.toFixed(2) }}</span>
                      </div>
                      <Slider
                        id="pg-temperature"
                        :thumb-aria-label="t('playground.temperature')"
                        :model-value="[temperature]"
                        :min="0"
                        :max="2"
                        :step="0.05"
                        @update:model-value="(v: number[] | undefined) => (temperature = v?.[0] ?? temperature)"
                      />
                    </Field>
                    <Field>
                      <div class="flex items-center justify-between">
                        <FieldLabel for="pg-top-p">{{ t('playground.topP') }}</FieldLabel>
                        <span class="text-sm tabular-nums text-muted-foreground">{{ topP.toFixed(2) }}</span>
                      </div>
                      <Slider
                        id="pg-top-p"
                        :thumb-aria-label="t('playground.topP')"
                        :model-value="[topP]"
                        :min="0"
                        :max="1"
                        :step="0.05"
                        @update:model-value="(v: number[] | undefined) => (topP = v?.[0] ?? topP)"
                      />
                    </Field>
                    <Field>
                      <FieldLabel for="pg-max-tokens">{{ t('playground.maxTokens') }}</FieldLabel>
                      <NumberInput
                        id="pg-max-tokens"
                        v-model="maxTokens"
                        :min="1"
                      />
                    </Field>
                    <!-- UNTRISEPTIUM_V1 令①:标准参数面补全(OpenAI 兼容;值缺省 = 字段缺席) -->
                    <Field>
                      <FieldLabel for="pg-stop">{{ t('playground.stopSequences') }}</FieldLabel>
                      <Input
                        id="pg-stop"
                        v-model="stopInput"
                        :placeholder="t('playground.stopPlaceholder')"
                        data-testid="pg-stop-input"
                        class="font-mono text-xs"
                      />
                    </Field>
                    <Field>
                      <div class="flex items-center justify-between">
                        <FieldLabel for="pg-presence">{{ t('playground.presencePenalty') }}</FieldLabel>
                        <span class="text-sm tabular-nums text-muted-foreground">{{ presencePenalty ?? EMPTY_VALUE }}</span>
                      </div>
                      <Slider
                        id="pg-presence"
                        :thumb-aria-label="t('playground.presencePenalty')"
                        :model-value="[presencePenalty ?? 0]"
                        :min="-2"
                        :max="2"
                        :step="0.1"
                        @update:model-value="(v: number[] | undefined) => (presencePenalty = v?.[0] ?? presencePenalty)"
                      />
                    </Field>
                    <Field>
                      <div class="flex items-center justify-between">
                        <FieldLabel for="pg-frequency">{{ t('playground.frequencyPenalty') }}</FieldLabel>
                        <span class="text-sm tabular-nums text-muted-foreground">{{ frequencyPenalty ?? EMPTY_VALUE }}</span>
                      </div>
                      <Slider
                        id="pg-frequency"
                        :thumb-aria-label="t('playground.frequencyPenalty')"
                        :model-value="[frequencyPenalty ?? 0]"
                        :min="-2"
                        :max="2"
                        :step="0.1"
                        @update:model-value="(v: number[] | undefined) => (frequencyPenalty = v?.[0] ?? frequencyPenalty)"
                      />
                    </Field>
                    <Field orientation="horizontal">
                      <NumberInput
                        id="pg-seed"
                        v-model="seed"
                        data-testid="pg-seed"
                        class="w-28"
                      />
                      <FieldLabel for="pg-seed">{{ t('playground.seed') }}</FieldLabel>
                    </Field>
                    <Field orientation="horizontal">
                      <NumberInput
                        id="pg-top-k"
                        v-model="topK"
                        data-testid="pg-top-k"
                        class="w-28"
                        :min="1"
                      />
                      <FieldLabel for="pg-top-k">{{ t('playground.topK') }}</FieldLabel>
                    </Field>
                    <!-- VANADIUM_V1 D6(第二十一次后令⑤,V116):同类参数同载体(菜单件)。
                         判据已下移为纯函数 `lib/playground.ts::buildPlaygroundRequest`
                         (default ⇒ 字段缺席),真开合与回显交 e2e(ADR-VA-2)。 -->
                    <Field>
                      <FieldLabel for="pg-effort">{{ t('playground.reasoningEffort') }}</FieldLabel>
                      <Select v-model="reasoningEffort">
                        <SelectTrigger id="pg-effort" class="w-full" data-testid="pg-effort">
                          <SelectValue :placeholder="t('playground.effortDefault')" />
                        </SelectTrigger>
                        <SelectContent>
                          <SelectItem
                            v-for="opt in effortOptions"
                            :key="opt.value"
                            :value="opt.value"
                            :data-testid="`pg-effort-${opt.value}`"
                          >
                            {{ opt.label }}
                          </SelectItem>
                        </SelectContent>
                      </Select>
                    </Field>
                    <!-- HOLMIUM_V1 D8(令⑧):custom 档浮出数值输入(数值串上行) -->
                    <Field
                      v-if="reasoningEffort === 'custom'"
                      orientation="horizontal"
                    >
                      <NumberInput
                        id="pg-effort-custom"
                        v-model="customEffort"
                        data-testid="pg-effort-custom-input"
                        class="w-28"
                        :min="1"
                        :step="256"
                      />
                      <FieldLabel for="pg-effort-custom">{{ t('playground.effortCustom') }}</FieldLabel>
                    </Field>
                    <Field orientation="horizontal">
                      <Switch
                        id="pg-stream"
                        :model-value="streamEnabled"
                        @update:model-value="(val: boolean) => (streamEnabled = val)"
                      />
                      <FieldLabel for="pg-stream">{{ t('playground.stream') }}</FieldLabel>
                    </Field>
                    <Field>
                      <FieldLabel for="pg-system">{{ t('playground.systemPrompt') }}</FieldLabel>
                      <Textarea
                        id="pg-system"
                        v-model="systemPrompt"
                        :placeholder="t('playground.systemPlaceholder')"
                        class="min-h-20"
                      />
                    </Field>
                  </PopoverContent>
                </Popover>
                <InputGroupButton
                  size="icon-sm"
                  :disabled="streaming || entries.length === 0"
                  :aria-label="t('playground.clear')"
                  data-testid="pg-clear"
                  @click="clearConversation"
                >
                  <MorphIcon :icon="Eraser" reducedMotion="user" />
                </InputGroupButton>
              </div>
              <div class="flex items-center gap-1">
                <!-- UNQUADNILIUM_V1 令①:模型选择菜单入输入框(发送钮左侧);空态 =
                     触发器禁用 + 占位/说明(aria/title),加载骨架卡退役 -->
                <Select v-model="selectedModel" :disabled="models.length === 0">
                  <SelectTrigger
                    class="h-8 w-auto max-w-44 gap-1 border-0 bg-transparent px-2 font-mono text-xs shadow-none"
                    :aria-label="models.length > 0 ? t('playground.model') : t('playground.noModelsDesc')"
                    :title="models.length > 0 ? undefined : t('playground.noModelsDesc')"
                    data-testid="pg-model"
                  >
                    <SelectValue :placeholder="models.length > 0 || modelsHandle.phase.value === 'loading' ? t('playground.model') : t('playground.noModels')" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem
                      v-for="m in models"
                      :key="m.name"
                      :value="m.name"
                      class="font-mono"
                    >
                      <ModelIcon
                        class="shrink-0"
                        :name="m.name"
                        :label="m.name"
                        size="size-4"
                      />
                      {{ m.name }}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <KbdGroup class="me-1 hidden lg:flex">
                  <Kbd>Enter</Kbd>
                </KbdGroup>
                <!-- DYSPROSIUM_V1 D1(V14):发送⇄停止收敛为单钮单图标;`pg-send`(空闲)/
                     `pg-stop`(流式)互斥语义不变 -->
                <InputGroupButton
                  :variant="streaming ? 'destructive' : undefined"
                  size="icon-sm"
                  :data-testid="streaming ? 'pg-stop' : 'pg-send'"
                  :disabled="!streaming && !canSend"
                  :aria-label="streaming ? t('playground.stop') : editingIndex !== null ? t('playground.editSave') : t('playground.send')"
                  @click="streaming ? stop() : send()"
                >
                  <MorphIcon :icon="streaming ? Square : SendHorizontal" reducedMotion="user" />
                </InputGroupButton>
              </div>
            </InputGroupAddon>
          </InputGroup>

          <div class="flex items-center justify-end text-xs text-muted-foreground">
            <span
              v-if="usage"
              class="tabular-nums"
            >
              {{ t('playground.usagePrompt', { n: formatNumber(usage.prompt_tokens ?? 0) }) }} ·
              {{ t('playground.usageCompletion', { n: formatNumber(usage.completion_tokens ?? 0) }) }} ·
              {{ t('playground.usageTotal', { n: formatNumber(usage.total_tokens ?? 0) }) }}
            </span>
            <span
              v-else-if="streaming"
              class="flex items-center gap-1.5"
            >
              <Spinner class="size-3" />
              {{ t('playground.sending') }}
            </span>
          </div>
        </CardContent>
      </Card>

    </div>
  </div>
</template>

<style scoped>
/* UNQUADBIUM_V1 令⑪:助手消息 markdown 排版(最小集;主题变量取既有令牌) */
.assistant-md :deep(h1),
.assistant-md :deep(h2),
.assistant-md :deep(h3),
.assistant-md :deep(h4) {
  font-weight: 600;
  margin: 0.75em 0 0.25em;
  line-height: 1.3;
}
.assistant-md :deep(h1) { font-size: 1.15rem; }
.assistant-md :deep(h2) { font-size: 1.05rem; }
.assistant-md :deep(p) { margin: 0.35em 0; }
.assistant-md :deep(ul),
.assistant-md :deep(ol) { margin: 0.35em 0; padding-left: 1.25em; }
.assistant-md :deep(ul) { list-style: disc; }
.assistant-md :deep(ol) { list-style: decimal; }
.assistant-md :deep(li) { margin: 0.15em 0; }
.assistant-md :deep(code) {
  font-family: var(--font-mono, monospace);
  font-size: 0.85em;
  background: var(--muted);
  border-radius: 4px;
  padding: 0.1em 0.35em;
}
.assistant-md :deep(pre) {
  background: var(--muted);
  border-radius: 6px;
  padding: 0.6em 0.8em;
  overflow-x: auto;
  margin: 0.5em 0;
}
.assistant-md :deep(pre code) { background: transparent; padding: 0; }
.assistant-md :deep(blockquote) {
  border-left: 3px solid var(--border);
  padding-left: 0.75em;
  margin: 0.5em 0;
  color: var(--muted-foreground);
}
.assistant-md :deep(table) { border-collapse: collapse; margin: 0.5em 0; }
.assistant-md :deep(th),
.assistant-md :deep(td) { border: 1px solid var(--border); padding: 0.25em 0.5em; }
.assistant-md :deep(a) { text-decoration: underline; }
.assistant-md :deep(svg) { max-width: 100%; height: auto; }
.assistant-md :deep(hr) { border-color: var(--border); margin: 0.75em 0; }
</style>
