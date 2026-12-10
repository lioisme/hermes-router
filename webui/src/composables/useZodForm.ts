import type { MaybeRefOrGetter, Reactive } from 'vue'
import type { ZodType, output as ZodOutput } from 'zod'
import { reactive, ref, toValue } from 'vue'
import { notifyWarn } from '@/lib/notify'
import { t, type MessageKey } from '@/locales'

/**
 * STACK_V1 FM-01 改判(§8-Q2 拍板 = 过渡档):**本站表单状态机保留自研,已补准入登记**。
 *
 * 换件门槛: * 出现「跨页共享表单态 / 异步字段级远端校验 / 多步向导」任一 ⇒ 迁 vee-validate
 * (shadcn-vue 官方 demo 即以它为状态机),本文件退役、调用点 API 形不变。
 *
 * 本期(FM-02/03/04/08/12)把**自研造成的能力缺失**补成引擎单点,而不是让各页各自造:
 *  ① 值轨按 schema 派生(`Partial<output<S>>`)⇒ 60 处 `as string | undefined` /
 *     `String(form.values.x)` 类型洞归零(FM-03);
 *  ② `touched` / `submitAttempts` / `isSubmitting` 引擎持有 ⇒ 页面不再自造
 *     「脏化才显错」那一套(FM-02/FM-04);
 *  ③ `errorMessage()` 只在**提交过一次或该字段脏过**之后给文案 ⇒ 「一进来满屏红」不可达;
 *  ④ `reset()` 单点清值(旧形态 4 处手写 `for (const k of Object.keys(values)) delete`);
 *  ⑤ `setErrors()` 承接服务端稳定码落到字段位(FM-12,配套 `api/http::fieldErrors`)。
 */

type FieldErrors = Record<string, string>
/** 带参消息的插值参数(键 → params;仅参数化规则写入) */
type FieldErrorParams = Record<string, Record<string, string | number>>
/** 表单值轨 = schema 输出型的可选化(创建态字段本就逐位填)。 */
export type FormValues<S extends ZodType> = Partial<ZodOutput<S>>

/**
 * HORIZON_V1 D5(NM-36):参数化校验消息 —— zod message 一律为 i18n 键,
 * 需要插值服务端边界值(如「至少 {min} 个字符」)时以 `key|{json}` 形态携带
 * (整串无空白 ⇒ 仍可被 `normalizeMessage` 认作键形态)。`validate()` 解码为
 * 键 + 参数:静态展示走既有的 `errorMessage(k)`,参数化字段同源插值。
 */
export function vMsg(key: MessageKey, params?: Record<string, string | number>): string {
  return params ? `${key}|${JSON.stringify(params)}` : key
}

function splitMessage(message: string): [string, string | undefined] {
  const i = message.indexOf('|')
  return i < 0 ? [message, undefined] : [message.slice(0, i), message.slice(i + 1)]
}

/** AURORA_V1:i18n key 形如 `validation.required`(含点、无空白);zod 原生
 *  英文消息(如 "Invalid input: expected string")不得直穿 UI,归一兜底。 */
function normalizeMessage(message: string): string {
  return message.includes('.') && !/\s/.test(message) ? message : 'validation.invalid'
}

/** zod 消息统一携带 i18n key,展示时 t() 翻译。
 *  HORIZON_V1 D5:身份边界类消息(`lengthRange`/`require*`/`codeRule`)不再入本表 ——
 *  它们携带服务端下发参数,一律经 `vMsg(key, params)` 现构。 */
export const v = {
  required: 'validation.required',
  email: 'validation.email',
  url: 'validation.url',
  number: 'validation.number',
  integer: 'validation.integer',
  min0: 'validation.min0',
  freeMultiplierZero: 'validation.freeMultiplierZero',
  maxWeight: 'validation.maxWeight',
  passwordMismatch: 'validation.passwordMismatch',
} as const

export interface UseZodFormOptions {
  /** 字段级重校验时机(缺省 `blur`;`input` = 逐键,**不影响显错时机** ——
   *  STRONTIUM_V1 D13/V371:显错恒在首次提交后;touch/change 只做消错不做显错)。 */
  validateOn?: 'blur' | 'input' | 'submit'
}

export function useZodForm<S extends ZodType>(
  schema: MaybeRefOrGetter<S>,
  options: UseZodFormOptions = {},
) {
  const validateOn = options.validateOn ?? 'blur'

  const values = reactive({}) as Reactive<FormValues<S>>
  const errors = reactive<FieldErrors>({})
  const errorParams: FieldErrorParams = reactive({})
  /** 字段是否被用户碰过(blur 或输入过)⇒ 与 `submitAttempts` 共同决定「现在该不该显错」。 */
  const touched = reactive<Record<string, boolean>>({})
  const submitAttempts = ref(0)
  const isSubmitting = ref(false)

  function clearError(field: string) {
    delete errors[field]
    delete errorParams[field]
  }

  function clearAllErrors() {
    for (const key of Object.keys(errors)) delete errors[key]
    for (const key of Object.keys(errorParams)) delete errorParams[key]
  }

  /** 全量校验并把 issues 落到字段位。返回 `data` = schema 输出(已 coerce/transform)。 */
  function validate(): { ok: boolean, data?: Record<string, unknown> } {
    submitAttempts.value += 1
    clearAllErrors()
    const result = toValue(schema).safeParse(values)
    if (result.success) {
      return { ok: true, data: result.data as Record<string, unknown> }
    }
    for (const issue of result.error.issues) {
      const field = String(issue.path[0] ?? '_form')
      if (errors[field]) continue
      const [key, rawParams] = splitMessage(issue.message)
      errors[field] = normalizeMessage(key)
      if (rawParams) {
        try {
          errorParams[field] = JSON.parse(rawParams) as Record<string, string | number>
        }
        catch { /* 坏参数串 = 纯键展示(宁可少插值,不吐原始 JSON) */ }
      }
    }
    // HORIZON_V1 D7(TST-21):长表单滚动区外的字段级错误零反馈 ⇒ 聚合吐司一次
    notifyWarn('validation.invalidForm')
    return { ok: false }
  }

  /** 单字段重校验(脏化/改值后调用);该字段无错即清错。 */
  function validateField(field: string) {
    const result = toValue(schema).safeParse(values)
    if (result.success) {
      clearError(field)
      return
    }
    const issue = result.error.issues.find(i => String(i.path[0] ?? '_form') === field)
    if (!issue) {
      clearError(field)
      return
    }
    const [key, rawParams] = splitMessage(issue.message)
    errors[field] = normalizeMessage(key)
    if (rawParams) {
      try {
        errorParams[field] = JSON.parse(rawParams) as Record<string, string | number>
      }
      catch { clearError(field) }
    }
  }

  /** 控件失焦时调用:置脏;提交前零显错(V371),提交后消错/刷新该字段。 */
  function touch(field: string) {
    touched[field] = true
    if (submitAttempts.value > 0) validateField(field)
  }

  /** 控件改值时调用:置脏 + 提交过之后的字段实时重校验(消错/刷新,不新增)。 */
  function change(field: string) {
    touched[field] = true
    if (submitAttempts.value === 0) {
      clearError(field)
      return
    }
    if (validateOn === 'submit')
      clearError(field)
    else
      validateField(field)
  }

  /** 服务端稳定码落到字段位(FM-12):入参见 `api/http.ts::fieldErrors`。 */
  function setErrors(map: Record<string, string>) {
    for (const [field, key] of Object.entries(map)) {
      touched[field] = true
      errors[field] = normalizeMessage(key)
      delete errorParams[field]
    }
  }

  /** 清形归位(FM-02):值/错/脏位/提交计数一次清零,可选回填下一份基线。 */
  function reset(next?: FormValues<S>) {
    // 泛型形状下「按运行时键清空」只能走内部视图 —— 公开 `values` 的类型不外泄。
    const bag = values as unknown as Record<string, unknown>
    for (const k of Object.keys(bag)) delete bag[k]
    clearAllErrors()
    for (const k of Object.keys(touched)) delete touched[k]
    submitAttempts.value = 0
    isSubmitting.value = false
    if (next) Object.assign(values, next)
  }

  /** 该字段现在是否该显错(未提交过且未碰过 = 不显 ⇒ 创建态不一进来就满屏红)。 */
  // STRONTIUM_V1 D13(V371,业主令⑮「提交的时候才提示」):显错时机 = **提交过**
  // (submitAttempts > 0)。脏化(blur/input)不再触发显错 —— 旧形态「脏过即显」
  // 在 blur 档下 = 失焦即红,违反「提交时才提示」。提交后字段级即时消错仍由
  // change()/validateField() 承担(改值即清该字段错,错误不滞后)。
  function showError(field: string): boolean {
    return Boolean(errors[field]) && submitAttempts.value > 0
  }

  /** 字段展示文案(键 + 插值参数 → 成品串;未到显错时机 = 空串)。 */
  function errorMessage(field: string): string {
    if (!showError(field)) return ''
    const key = errors[field]
    return key ? t(key as MessageKey, errorParams[field]) : ''
  }

  /** 原始错误键(不做显错时机判断;错误计数等元信息面用)。 */
  function rawError(field: string): string | undefined {
    return errors[field]
  }

  return {
    values,
    errors,
    errorParams,
    touched,
    submitAttempts,
    isSubmitting,
    validate,
    validateField,
    touch,
    change,
    setErrors,
    reset,
    showError,
    errorMessage,
    rawError,
    clearError,
    clearAllErrors,
  }
}
