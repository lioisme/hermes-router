import { test, expect } from '@playwright/test'
import { gotoApp, collectConsoleErrors } from '../fixtures/helpers'

/**
 * J10 体验场(user)。
 * 断言:选 vm-chat → 输入 → 发送 → 会话气泡渲染。**FERRUM_V1 D12(实测修订)**:
 * mock 上游缺省随请求体 `stream` 标志回话(= 真上游语义)⇒ 本旅程走**真流式**
 * (`data:` SSE 帧),断言**真回文** 'mock stream'(旧形态:mock 恒非流式 ⇒ 网关
 * 流式腿拿 JSON 聚合体,`prime_stream` 判「无语义输出」502;前端旧回退占位 '…' 已退役)。
 * 全程零控制台错误。
 */
test.describe('J10 体验场', () => {
  for (const stream of [true, false]) {
    test(`COPERNICIUM 图片附件完整链路 stream=${stream}`, async ({ page }) => {
      const errors = collectConsoleErrors(page)
      await gotoApp(page, '/playground')
      await page.getByTestId('pg-model').click()
      await page.getByRole('option', { name: 'vm-chat' }).click()
      // UNQUADNILIUM_V1 令①:参数面收进输入框工具条 Popover —— 先开面板再动开关
      if (!stream) {
        await page.getByTestId('pg-params').click()
        await page.getByRole('switch').click()
      }
      let captured: { messages: Array<{ content: unknown }> } | undefined
      await page.route('**/v1/chat/completions', async (route) => {
        captured = route.request().postDataJSON()
        await route.continue()
      })
      const image = {
        name: 'sample.png',
        mimeType: 'image/png',
        buffer: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jB9kAAAAASUVORK5CYII=', 'base64'),
      }
      const chooser = page.waitForEvent('filechooser')
      await page.getByTestId('pg-attach-file').click()
      await (await chooser).setFiles(image)
      await expect(page.getByTestId('pg-image-preview')).toBeVisible()
      await page.getByTestId('pg-remove-attachment').click()
      await expect(page.getByTestId('pg-image-preview')).toHaveCount(0)
      await page.getByTestId('pg-attachment-input').setInputFiles(image)
      await page.getByTestId('pg-send').click()
      await expect(page.getByTestId('pg-messages')).toContainText(stream ? 'mock stream' : 'mock ok', { timeout: 15_000 })
      const parts = captured!.messages[0]!.content
      expect(parts).toEqual([{ type: 'image_url', image_url: { url: `data:image/png;base64,${image.buffer.toString('base64')}` } }])
      await expect(page.getByTestId('pg-message-image')).toBeVisible()
      await page.getByTestId('pg-edit-msg').click()
      await expect(page.getByTestId('pg-prompt')).toHaveValue('')
      await page.getByTestId('pg-prompt').fill('describe')
      await page.getByTestId('pg-send').click()
      await expect(page.getByTestId('pg-messages')).toContainText(stream ? 'mock stream' : 'mock ok', { timeout: 15_000 })
      expect(captured!.messages[0]!.content).toEqual([{ type: 'text', text: 'describe' }, ...(parts as unknown[])])
      await expect(page.getByTestId('pg-message-image')).toBeVisible()
      expect(errors).toHaveLength(0)
    })
  }

  test('选模型发送 → 会话气泡渲染', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/playground')

    // VANADIUM_V1 D6(第二十一次后令⑤):思考强度 = 与模型同族的菜单件,真开合可驱动
    // UNQUADNILIUM_V1 令①:参数面在输入框工具条 Popover 内 —— 先开面板
    await page.getByTestId('pg-params').click()
    const effortTrigger = page.getByTestId('pg-effort')
    await expect(effortTrigger, '载体必须是 select 触发器').toHaveAttribute('data-slot', /select/)
    await effortTrigger.click()
    await page.getByRole('option', { name: /高|High/ }).first().click()
    await expect(effortTrigger).toContainText(/高|High/)

    await page.getByTestId('pg-model').click()
    await page.getByRole('option', { name: 'vm-chat' }).click()
    await page.getByTestId('pg-prompt').fill('hello')
    await page.getByTestId('pg-send').click()

    await expect(page.getByTestId('pg-messages')).toContainText('mock stream', { timeout: 15_000 })

    // D7(回程模型名):FERRUM_V1 D12 起本 lane 走真 SSE(见文件头注释),署名**可见**了 ——
    // 但更强的判据仍是后端契约 `stream_and_json_legs_echo_the_requested_model_name`
    // (逐帧断 wire 值 + 两轨相等,直接量字节),故此处不留弱判据。

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  /**
   * HOLMIUM_V1 D8(第六十五次业主令⑧):已发送消息可重新编辑与发送。
   * 判据 = 行为:点编辑 → 内联编辑器预填原文 → 改文保存 → 用户气泡更新为编辑后文本,
   * 且重发触发新一轮流式(上游 SSE ⇒ 真回文再现,断计数增量);全程零控制台错误。
   */
  test('HOLMIUM_V1 D8: 编辑已发送消息并重发', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/playground')

    // 与既有旅程同构:显式选可路由模型(vm-chat),避免自动首项不可路由 → 503
    await page.getByTestId('pg-model').click()
    await page.getByRole('option', { name: 'vm-chat' }).click()
    await page.getByTestId('pg-prompt').fill('hello')
    await page.getByTestId('pg-send').click()
    await expect(page.getByTestId('pg-messages')).toContainText('mock stream', { timeout: 15_000 })

    await page.getByTestId('pg-edit-msg').click()
    const composer = page.getByTestId('pg-prompt')
    await expect(composer, '编辑态把原文回填输入框').toHaveValue('hello')
    await composer.fill('hello edited')
    await page.getByTestId('pg-send').click()

    await expect(page.getByTestId('pg-messages')).toContainText('hello edited', { timeout: 5_000 })
    // 自动重发 → **新一轮**流式回文:保存编辑 = 更新本条 + **截断其后全部**(旧回复随之移除)
    // + 重跑 ⇒ 在场的那一枚必为新流;计数恒 1 同时证「旧回复确被截断」。
    await expect(page.getByTestId('pg-messages')).toContainText('mock stream', { timeout: 15_000 })
    await expect
      .poll(async () => (await page.getByTestId('pg-messages').innerText()).split('mock stream').length - 1, { timeout: 5_000 })
      .toBe(1)
    // 取消路径:重新进入编辑态并取消,零副作用
    await page.getByTestId('pg-edit-msg').click()
    await expect(page.getByTestId('pg-prompt')).toHaveValue('hello edited')
    await page.getByTestId('pg-edit-cancel').click()
    await expect(page.getByTestId('pg-prompt')).toHaveValue('')

    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })

  /**
   * HOLMIUM_V1 D8(令⑧):思考强度全量 —— custom 数值档。
   * 判据 = wire 行为:选「自定义数值」浮出数值输入,填 2048 发送后,上行请求体
   * 含 `"reasoning_effort":"2048"`(数值串,与 Gemini thinkingBudget 归一形态一致)。
   */
  test('HOLMIUM_V1 D8: 思考强度 custom 数值档上行', async ({ page }) => {
    const errors = collectConsoleErrors(page)
    await gotoApp(page, '/playground')

    let captured = ''
    await page.route('**/v1/chat/completions', (route) => {
      captured = route.request().postData() ?? ''
      void route.continue()
    })

    await page.getByTestId('pg-model').click()
    await page.getByRole('option', { name: 'vm-chat' }).click()

    // UNQUADNILIUM_V1 令①:参数面在输入框工具条 Popover 内 —— 先开面板
    await page.getByTestId('pg-params').click()
    await page.getByTestId('pg-effort').click()
    await page.getByRole('option', { name: '自定义数值' }).click()
    const customInput = page.getByTestId('pg-effort-custom-input')
    await expect(customInput, 'custom 档应浮出数值输入').toBeVisible()
    await customInput.fill('2048')

    await page.getByTestId('pg-prompt').fill('ping')
    await page.getByTestId('pg-send').click()
    await expect(page.getByTestId('pg-messages')).toContainText('mock stream', { timeout: 15_000 })

    expect(captured, `请求体应含数值思考强度;实际:${captured.slice(0, 300)}`).toContain('"reasoning_effort":"2048"')
    expect(errors, `控制台错误: ${errors.join(' | ')}`).toHaveLength(0)
  })
})
