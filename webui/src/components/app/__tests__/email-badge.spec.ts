import { describe, expect, it } from 'vitest'
import { mountInHost } from '@/tests/host'
import EmailVerificationBadge from '@/components/app/EmailVerificationBadge.vue'
import { makeRegisterSchema } from '@/forms/schemas'
import { t } from '@/locales'

/** ATLAS_V1 P5/P6:注册 schema 随 email_enabled 联动 + 验证徽标三态。
 * HORIZON_V1 D5:用户名/密码边界改由服务端策略下发(本组用例吃编译期缺省
 * 4–7 英数 + 8–128 含大小写与数字),用例焦点仍是 email 字段的显隐。 */
const VALID_ID = { username: 'u1ab', password: 'Abcd1234', confirmPassword: 'Abcd1234' }

describe('makeRegisterSchema (ATLAS_V1 D4)', () => {
  it('register-email-field-follows-public-config: 开启时缺邮箱 → required', () => {
    const r = makeRegisterSchema(true).safeParse({
      ...VALID_ID,
    })
    expect(r.success).toBe(false)
    if (!r.success) {
      const fields = r.error.issues.map(i => i.path[0])
      expect(fields).toContain('email')
    }
  })

  it('开启时非法邮箱 → email 规则', () => {
    const r = makeRegisterSchema(true).safeParse({
      ...VALID_ID, email: 'bad',
    })
    expect(r.success).toBe(false)
  })

  it('关闭时无 email 字段也能通过;非法值(若提供)不校验缺席字段', () => {
    const r = makeRegisterSchema(false).safeParse({
      ...VALID_ID,
    })
    expect(r.success).toBe(true)
  })
})

describe('EmailVerificationBadge (ATLAS_V1 D5)', () => {
  it('三态:已验证/未验证/未绑定', () => {
    const verified = mountInHost(EmailVerificationBadge, { props: { email: 'a@x.com', verified: true } })
    expect(verified.text()).toBe(t('users.emailVerified'))

    const unverified = mountInHost(EmailVerificationBadge, { props: { email: 'a@x.com', verified: false } })
    expect(unverified.text()).toBe(t('users.emailUnverified'))

    const unbound = mountInHost(EmailVerificationBadge, { props: { email: null, verified: false } })
    expect(unbound.text()).toBe(t('users.emailUnbound'))
    // email 未绑定优先于 verified 位
    const unbound2 = mountInHost(EmailVerificationBadge, { props: { email: null, verified: true } })
    expect(unbound2.text()).toBe(t('users.emailUnbound'))
  })
})
