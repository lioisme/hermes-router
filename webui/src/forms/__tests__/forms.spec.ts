import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { describe, expect, it } from 'vitest'
import { VueQueryPlugin } from '@tanstack/vue-query'
import { queryClient } from '@/lib/query'
import { createMemoryHistory, createRouter } from 'vue-router'
import { makeRegisterSchema } from '../../forms/schemas'
import { setLang } from '../../locales'
import { useZodForm } from '../../composables/useZodForm'

/**
 * HORIZON_V1 D5:注册 schema 边界来自服务端 `validation` 组;无 store 上下文
 * (单测)= `lib/policy.ts` 编译期缺省(用户名 4–7 英数 / 密码 8–128 含大小写与数字),
 * 与 Rust `USERNAME_POLICY_DEFAULT`/`PASSWORD_POLICY_DEFAULT` 同值。
 * 断言的仍是「键」(errors[k] = i18n key),参数由 `errorMessage()` 展示期插值。
 */
function makeForm() {
  return useZodForm(makeRegisterSchema(true))
}

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/', component: { template: '<div />' } },
      { path: '/login', component: { template: '<div />' } },
      { path: '/register', component: { template: '<div />' } },
    ],
  })
}

describe('注册表单 zod 校验（服务端策略镜像）', () => {
  it('合法输入通过', () => {
    const form = makeForm()
    Object.assign(form.values, {
      username: 'alice',
      email: 'alice@example.com',
      password: 'Abc12345',
      confirmPassword: 'Abc12345',
    })
    expect(form.validate().ok).toBe(true)
  })

  it('用户名越界（>7）→ lengthRange 携服务端边界参数', () => {
    const form = makeForm()
    Object.assign(form.values, {
      username: 'averylongname',
      email: 'a@b.co',
      password: 'Abc12345',
      confirmPassword: 'Abc12345',
    })
    expect(form.validate().ok).toBe(false)
    expect(form.errors.username).toBe('validation.lengthRange')
    expect(form.errorParams.username).toEqual({ min: 4, max: 7 })
    expect(form.errorMessage('username')).toContain('4')
  })

  it('用户名含空格（alnum 档）→ usernameAlnum', () => {
    const form = makeForm()
    Object.assign(form.values, {
      username: 'ab c',
      email: 'a@b.co',
      password: 'Abc12345',
      confirmPassword: 'Abc12345',
    })
    expect(form.validate().ok).toBe(false)
    expect(form.errors.username).toBe('validation.usernameAlnum')
  })

  it('密码无数字 → requireDigit', () => {
    const form = makeForm()
    Object.assign(form.values, {
      username: 'alice',
      email: 'a@b.co',
      password: 'Abcdefgh',
      confirmPassword: 'Abcdefgh',
    })
    form.validate()
    expect(form.errors.password).toBe('validation.requireDigit')
  })

  it('密码缺大写 → requireUpper', () => {
    const form = makeForm()
    Object.assign(form.values, {
      username: 'alice',
      email: 'a@b.co',
      password: 'abcdefg1',
      confirmPassword: 'abcdefg1',
    })
    form.validate()
    expect(form.errors.password).toBe('validation.requireUpper')
  })

  it('两次密码不一致 → confirmPassword', () => {
    const form = makeForm()
    Object.assign(form.values, {
      username: 'alice',
      email: 'a@b.co',
      password: 'Abc12345',
      confirmPassword: 'Abc123456',
    })
    form.validate()
    expect(form.errors.confirmPassword).toBe('validation.passwordMismatch')
  })
})

describe('登录页渲染冒烟', () => {
  it('渲染标题与提交按钮', async () => {
    setLang('zh')
    setActivePinia(createPinia())
    const router = makeRouter()
    const { default: LoginPage } = await import('../../pages/LoginPage.vue')
    const wrapper = mount(LoginPage, {
      global: {
        plugins: [router, [VueQueryPlugin, { queryClient }]],
        stubs: {
          RouterLink: { template: '<a><slot /></a>' },
          Teleport: true,
        },
      },
    })
    expect(wrapper.text()).toContain('登录')
    // PINNACLE_V1 D1:标题去具名(旧双品牌串「登录 Hermes Router」禁回归);版权署名行为豁免面
    expect(wrapper.text()).not.toContain('登录 Hermes Router')
    wrapper.unmount()
  })
})
