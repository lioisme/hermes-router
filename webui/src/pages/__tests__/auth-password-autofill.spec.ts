import { createPinia, setActivePinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { describe, expect, it, beforeEach } from 'vitest'
import { mount } from '@vue/test-utils'
import { VueQueryPlugin } from '@tanstack/vue-query'
import { queryClient } from '@/lib/query'
import LoginPage from '@/pages/LoginPage.vue'
import RegisterPage from '@/pages/RegisterPage.vue'
import PasswordInput from '@/components/app/PasswordInput.vue'

/**
 * MOLYBDENUM_V1 D2(业主要求⑥,不变量 V-MB6):auth 页密码字段浏览器契约。
 *
 * 背景(实机取证):登录页密码框曾带 `default-visible`(ZENITH D6「密钥编辑显原文」
 * 浪潮被扫入 auth 三页)⇒ 加载即 `type="text"` = 浏览器密码管理器**不识别为密码字段**
 * (填充/保存契约在字段分类时机上依赖 `type=password`),业主实录「掩码后才不能填」。
 *
 * 判据三层:
 *  ① 真挂载:登录/注册页**加载即** `input[type=password]` 且 name/autocomplete 契约在位;
 *  ② 源码面:auth 三页禁 `default-visible`(忘记密码页密码在 step2 惰渲染 ⇒ 以源面判定,
 *     与 ① 互补;臂 MB-03 同判据);
 *  ③ 机制单测:`PasswordInput` 不传 `defaultVisible` 恒 `type=password`
 *     (prop 保留给「编辑已存密文」场景,禁在 auth 页出现)。
 */
const AUTH_SOURCES = Object.entries(
  import.meta.glob<string>(['../LoginPage.vue', '../RegisterPage.vue', '../ForgotPasswordPage.vue'], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
)

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/', component: { template: '<div />' } },
      { path: '/login', component: { template: '<div />' } },
      { path: '/register', component: { template: '<div />' } },
      { path: '/forgot-password', component: { template: '<div />' } },
      { path: '/verify-email', component: { template: '<div />' } },
      { path: '/invite/:code', component: { template: '<div />' } },
      { path: '/:pathMatch(.*)*', component: { template: '<div />' } },
    ],
  })
}

function mountPage(page: unknown, path: string) {
  const router = makeRouter()
  const pinia = createPinia()
  setActivePinia(pinia)
  return router.push(path).then(() => router.isReady()).then(() => mount(page as never, {
    global: { plugins: [pinia, router, [VueQueryPlugin, { queryClient }]] },
  }))
}

describe('auth 密码字段浏览器契约 (MOLYBDENUM_V1 D2)', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('login-page-loads-as-password: 登录页加载即 type=password + current-password 契约', async () => {
    const w = await mountPage(LoginPage, '/login')
    const pw = w.find('input#login-password')
    expect(pw.exists()).toBe(true)
    expect(pw.attributes('type')).toBe('password')
    expect(pw.attributes('name')).toBe('password')
    expect(pw.attributes('autocomplete')).toBe('current-password')
    const user = w.find('input#login-username')
    expect(user.attributes('autocomplete')).toBe('username')
  })

  it('register-page-loads-as-password: 注册页两枚密码框加载即 type=password(new-password)', async () => {
    const w = await mountPage(RegisterPage, '/register')
    const pw = w.find('input#reg-password')
    const cf = w.find('input#reg-confirm')
    expect(pw.attributes('type')).toBe('password')
    expect(cf.attributes('type')).toBe('password')
    expect(pw.attributes('autocomplete')).toBe('new-password')
    expect(cf.attributes('autocomplete')).toBe('new-password')
  })

  it('auth-pages-never-default-visible: auth 三页禁 default-visible(源面,含 step2 惰渲染面)', () => {
    expect(AUTH_SOURCES.length).toBe(3)
    const hits = AUTH_SOURCES.filter(([, src]) => /default-visible/.test(src)).map(([f]) => f)
    expect(hits).toEqual([])
    // 反向自证:正确形态在扫面内确有消费(登录 current / 注册·忘记 new)
    const src = Object.fromEntries(AUTH_SOURCES.map(([f, s]) => [f.split('/').pop(), s]))
    expect(/autocomplete="current-password"/.test(src['LoginPage.vue']!)).toBe(true)
    expect(/autocomplete="new-password"/.test(src['RegisterPage.vue']!)).toBe(true)
    expect(/autocomplete="new-password"/.test(src['ForgotPasswordPage.vue']!)).toBe(true)
  })

  it('password-input-default-is-masked: PasswordInput 不传 defaultVisible 恒掩码', () => {
    const plain = mount(PasswordInput)
    expect(plain.find('input').attributes('type')).toBe('password')
    const visible = mount(PasswordInput, { props: { defaultVisible: true } })
    expect(visible.find('input').attributes('type')).toBe('text')
  })
})
