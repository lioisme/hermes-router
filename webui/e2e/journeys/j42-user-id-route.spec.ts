import { expect, test } from '@playwright/test'
import { collectConsoleErrors, env, gotoApp } from '../fixtures/helpers'

/**
 * WO-111 G9-T1(令⑬):用户信息页双轨 URL —— `/id/{username}`(id 即用户名)与
 * `/user/{uuid}` 同页同守卫。
 *
 * 判据:① admin 经 `/id/{username}` 看他人 = 按名解析渲染同页五分区(恰好一次
 * by-username 请求,零 by-id 请求);② admin 经 `/id/{own}` = 本人命中走会话快照
 * (零 admin 用户读请求);③ 双轨同页;④ 按名解析 404(查无此人)不破页面
 * (E366 出参语义,RFC 9110)。userNav 零孤儿:参数段路由被 uncoveredUserRoutes
 * 排除(userNav.ts),注册表免增条目。
 */
test('admin 经 /id/{username} 看他人 = 按名解析同页渲染', async ({ page }) => {
  const errors = collectConsoleErrors(page)
  const adminUserReqs: string[] = []
  page.on('request', (r) => {
    if (r.url().includes('/api/v1/admin/users')) adminUserReqs.push(r.url())
  })
  await gotoApp(page, `/id/${env.users.user}`)
  await expect(page.getByText('身份信息', { exact: true })).toBeVisible()
  // 按名轨数据源 = E366 恰一次;零 by-id 详情请求
  expect(adminUserReqs.filter(u => u.includes('by-username'))).toHaveLength(1)
  expect(adminUserReqs.filter(u => !u.includes('by-username') && /\/admin\/users\/[^/?]+$/.test(u))).toHaveLength(0)
  // 与 /user/{uuid} 同页(同组件同五分区)
  await gotoApp(page, `/user/${env.ids.alice}`)
  await expect(page.getByText('身份信息', { exact: true })).toBeVisible()
  expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
})

test('admin 经 /id/{own} = 本人命中会话快照(零 admin 用户读请求)', async ({ page }) => {
  const errors = collectConsoleErrors(page)
  const adminUserReqs: string[] = []
  page.on('request', (r) => {
    if (r.url().includes('/api/v1/admin/users')) adminUserReqs.push(r.url())
  })
  await gotoApp(page, `/id/${env.users.admin}`)
  await expect(page.getByText('身份信息', { exact: true })).toBeVisible()
  expect(adminUserReqs, `本人轨零详情请求: ${adminUserReqs.join(' | ')}`).toHaveLength(0)
  expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
})

test('按名解析 404(查无此人)不破页面', async ({ page }) => {
  const errors = collectConsoleErrors(page)
  await gotoApp(page, '/id/ghost-user-s01')
  // 详情 404 → 中性空态(V113 四相律)+ 身份分区不渲染 + 零未捕获异常。
  // 判据改判(lane 首跑归因):Chromium 把**预期内**的 404 资源响应本身记为
  // console error(「Failed to load resource … status of 404」)—— 该行正是
  // 本用例被测语义,滤出后其余必须为零(与「404 不破页面」不矛盾)。
  await expect(page.getByText('用户不存在或已被删除。')).toBeVisible()
  await expect(page.getByText('身份信息', { exact: true })).toHaveCount(0)
  const unexpected = errors.filter(e => !e.includes('status of 404'))
  expect(unexpected, `控制台错误: ${unexpected.join(' | ')}`).toHaveLength(0)
})
