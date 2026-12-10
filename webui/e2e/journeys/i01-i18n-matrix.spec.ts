import { test, expect } from '@playwright/test'
import { gotoApp, switchLang, collectConsoleErrors } from '../fixtures/helpers'

/**
 * T9 §4 i18n 矩阵 —— 五语(zh/en/ja/ko/pt,RHODIUM_V1 D14 扩)× J1(登录)/ J2(注册)。
 *
 * 断言:① 语言偏好持久化(独立单值键 lang 落盘并跨重载生效,DM-03);
 * ② `<html lang>` 随语种映射;③ 关键文案按语言精确命中(取各语唯一串,
 * 规避「登录」等重复串触发 strict mode);④ 全程零控制台错误。
 * 词典侧的「语种数量不硬编码」判据在 `lib/__tests__/i18n.spec.ts`(吃 ALL_LANGS);
 * 本面是**逐语真渲染覆盖** ⇒ 新语种必须在此登记期望串,否则下面的对账断言即红。
 */
// IC-05:语种清单与 `<html lang>` 映射一律吃 `src/locales/langs`(零运行时依赖模块,
// 故 node 侧可 import)⇒ 本文件不再自抄 `type Lang` / 语种数组 / 映射表三份。
import { ALL_LANGS, DOCUMENT_LANGS, type Lang } from '../../src/locales/langs'
import { STORAGE_KEYS } from '../../src/lib/storage'

// 各语取**唯一**串:登录副标题(登录页)/ 注册副标题邮箱标签(注册页)
const I18N: Record<Lang, { loginSubtitle: string, registerTitle: string, email: string }> = {
  zh: { loginSubtitle: '使用账号或邮箱访问你的控制台', registerTitle: '创建账号', email: '邮箱' },
  en: { loginSubtitle: 'Use your username or email to access the console', registerTitle: 'Create account', email: 'Email' },
  ja: { loginSubtitle: 'アカウントまたはメールアドレスでコンソールにアクセスします', registerTitle: 'アカウント作成', email: 'メールアドレス' },
  ko: { loginSubtitle: '계정 또는 이메일로 콘솔에 접근합니다', registerTitle: '계정 만들기', email: '이메일' },
  pt: { loginSubtitle: 'Aceda à sua consola com o utilizador ou o e-mail', registerTitle: 'Criar conta', email: 'E-mail' },
}

const LANGS: readonly Lang[] = ALL_LANGS

test.describe('I 五语 i18n 矩阵', () => {
  /**
   * IC-05 对账臂:期望串表必须**恰好**覆盖语种全集 —— 加第六语而忘了在此登记,
   * 旧形态的表现是「矩阵臂数不变、依旧全绿」(静默少覆盖),现在的表现是这条先红。
   */
  test('语种清单与期望串表同源(IC-05:矩阵不得静默少覆盖)', () => {
    expect(LANGS.length, '语种下限自证').toBeGreaterThanOrEqual(5)
    expect(Object.keys(I18N).sort()).toEqual([...LANGS].sort())
    expect(Object.keys(DOCUMENT_LANGS).sort()).toEqual([...LANGS].sort())
  })

  for (const lang of LANGS) {
    const exp = I18N[lang]

    test(`${lang} · 登录页文案与 <html lang>`, async ({ page }) => {
      const errors = collectConsoleErrors(page)
      await gotoApp(page, '/login')
      await switchLang(page, lang)

      await expect(page.locator('#app')).toBeVisible()
      await expect(page.getByText(exp.loginSubtitle, { exact: false })).toBeVisible()
      await expect(page.locator('html')).toHaveAttribute('lang', DOCUMENT_LANGS[lang])
      // 偏好持久化:落盘 lang 键随重载生效(DM-03 起为独立单值键,键名取自 storage.ts)
      const stored = await page.evaluate((key) => localStorage.getItem(key), STORAGE_KEYS.lang)
      expect(stored).toBe(lang)
      expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
    })

    test(`${lang} · 注册页文案`, async ({ page }) => {
      await gotoApp(page, '/login')
      await switchLang(page, lang)
      await gotoApp(page, '/register')

      await expect(page.getByText(exp.registerTitle, { exact: false }).first()).toBeVisible()
      await expect(page.getByText(exp.email, { exact: true }).first()).toBeVisible()
      await expect(page.locator('html')).toHaveAttribute('lang', DOCUMENT_LANGS[lang])
    })
  }
})
