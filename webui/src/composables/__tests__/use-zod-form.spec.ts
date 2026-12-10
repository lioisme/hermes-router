import { beforeEach, describe, expect, it } from 'vitest'
import { z } from 'zod'
import { useZodForm } from '../useZodForm'
import { t } from '@/locales'
import { ApiError, fieldErrors } from '@/api'

/**
 * STACK_V1 W1c-1:表单状态机的**能力缺失**补成引擎单点后,逐态判据。
 * 判的是「自研缺的那五件」而非 zod 本身:reset 清零、blur 才校验、
 * 未到时机不显错、改值实时消错、服务端码落字段位。
 */
const schema = z.object({
  username: z.string().min(3, 'validation.required'),
  password: z.string().min(8, 'validation.required'),
})

function make() {
  return useZodForm(schema)
}

describe('useZodForm 引擎态(FM-02 / FM-04;STRONTIUM_V1 D13/V371 显错 = 提交过)', () => {
  beforeEach(() => localStorage.clear())

  it('提交前零显错(touch/blur 脏化不触发;业主令⑮「提交的时候才提示」)', () => {
    const f = make()
    // 服务端码路径:setErrors 有错误,但未提交 ⇒ 不显
    f.setErrors({ username: 'common.errUsernameTaken' })
    expect(f.errorMessage('username')).toBe('')
    f.clearAllErrors()
    // 校验路径:值非法 + 失焦(旧形态此处即红)⇒ 提交前恒空串
    f.values.username = 'ab'
    f.touch('username')
    expect(f.errorMessage('username')).toBe('')
    expect(f.showError('username')).toBe(false)
  })

  it('提交过一次后错误可见;blur 重校验合法值即消错(提交后字段级即时)', () => {
    const f = make()
    f.values.username = 'ab'
    expect(f.validate().ok).toBe(false)
    expect(f.errorMessage('username')).toBe(t('validation.required'))
    f.values.username = 'abcd'
    f.touch('username')
    expect(f.errorMessage('username')).toBe('')
  })

  it('改值:提交前纯消错;提交后实时重校验(不新增错)', () => {
    const f = make()
    f.validate() // 提交一次 ⇒ 错误可见
    expect(f.errorMessage('username')).not.toBe('')
    f.values.username = 'x'
    f.change('username')
    // 'x' 仍非法 = 实时刷新错误(消错=无错才清)
    expect(f.errorMessage('username')).not.toBe('')
    f.values.username = 'abcd'
    f.change('username')
    expect(f.errorMessage('username')).toBe('')
    // password 仍空:change('username') 不制造新错字段
    expect(f.errors.password).toBeDefined()
  })

  it('validate() 递增 submitAttempts 并聚合全部字段错误', () => {
    const f = make()
    expect(f.submitAttempts.value).toBe(0)
    const r = f.validate()
    expect(r.ok).toBe(false)
    expect(f.submitAttempts.value).toBe(1)
    expect(Object.keys(f.errors).sort()).toEqual(['password', 'username'])
  })

  it('reset() 清 values + errors + touched + 提交计数(FM-02 的 7 处手写循环代之以此)', () => {
    const f = make()
    f.validate()
    f.values.username = 'abcd'
    f.touch('username')
    f.reset()
    expect({ ...f.values }).toEqual({})
    expect({ ...f.errors }).toEqual({})
    expect({ ...f.touched }).toEqual({})
    expect(f.submitAttempts.value).toBe(0)
    expect(f.isSubmitting.value).toBe(false)
  })

  it('reset(next) 回填新基线(编辑态复用同一表单)', () => {
    const f = make()
    f.validate()
    f.reset({ username: 'abcd', password: 'abcdefgh' })
    expect(f.values.username).toBe('abcd')
    expect(f.errorMessage('username')).toBe('')
    expect(f.validate().ok).toBe(true)
  })

  it('isSubmitting 由引擎持有(旧形态每页一枚局部 ref)', async () => {
    const f = make()
    expect(f.isSubmitting.value).toBe(false)
    f.isSubmitting.value = true
    expect(f.isSubmitting.value).toBe(true)
    f.reset()
    expect(f.isSubmitting.value).toBe(false)
  })
})

describe('显错时机 = 提交过(STRONTIUM_V1 D13 / V371 契约)', () => {
  const schema = z.object({ name: z.string().min(1, 'validation.required') })

  it('提交前脏化零显错;提交后错误可见;改值实时消错', () => {
    const f = useZodForm(schema)
    f.values.name = ''
    f.touch('name')
    f.change('name')
    expect(f.errorMessage('name'), '提交前恒空串').toBe('')
    expect(f.validate().ok).toBe(false)
    expect(f.errorMessage('name')).not.toBe('')
    f.values.name = 'ok'
    f.change('name')
    expect(f.errorMessage('name'), '提交后改值实时消错').toBe('')
  })
})

describe('服务端稳定码落字段位(FM-12)', () => {
  it('已映射码 ⇒ 落声明的字段;未知码 / 未声明归属 ⇒ 空(吐司面兜底,零双消息)', () => {
    const taken = new ApiError('username_taken', 409, { code: 'username_taken' })
    expect(fieldErrors(taken, { username_taken: 'username' })).toEqual({ username: 'common.errUsernameTaken' })
    // 后端加码但词典未在册 ⇒ 不落字段(不把内部码喷到界面上)
    expect(fieldErrors(new ApiError('x', 400, { code: 'brand_new_code' }), { brand_new_code: 'username' })).toEqual({})
    // 码在册但该页未声明归属 ⇒ 不落字段
    expect(fieldErrors(new ApiError('x', 409, { code: 'email_taken' }), { username_taken: 'username' })).toEqual({})
    expect(fieldErrors(new Error('boom'), { username_taken: 'username' })).toEqual({})
  })

  it('setErrors 落码后可见(生产路径 = 提交后服务端反驳;V371 显错门已开)', () => {
    const f = make()
    // 生产形态:客户端校验过了(或提交了)⇒ 服务端反驳落字段位即显
    f.validate()
    f.setErrors({ username: 'common.errUsernameTaken' })
    expect(f.errorMessage('username')).toBe(t('common.errUsernameTaken'))
    f.values.username = 'free-name'
    f.change('username')
    expect(f.errorMessage('username')).toBe('')
  })
})
