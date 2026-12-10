import { expect, test } from '@playwright/test'
import { gotoApp } from '../fixtures/helpers'

/**
 * CHROMA_V1 D7/D8(业主要求⑦品牌色 + 要求⑧徽标即文件)—— 真渲染上的判据。
 *
 * 为什么不在单元面测:令牌住在 `assets/index.css`,而 Vite 的 `import.meta.glob`
 * 不采 `.css`/`public/` 原文(实测空集)⇒ 退化成对 CSS 文件做正则 = 又一次「grep 当门禁」。
 * 本用例改读**计算值**,量的是业主看到的东西:
 *  ① `--brand` 亮/暗双档 = Rust 导览色(与 `public/icon.svg` 同源);
 *  ② 克制令:主色与图表色族**不得**被品牌翻新(它们仍是中性/自身色相);
 *  ③ 焦点环确实吃品牌(非文本面 1.4.11 阈 ≥3:1);
 *  ④ 徽标 = 磁盘文件经 `<img>` 渲染且**真解码成功**(`naturalWidth > 0`)。
 */
const cssVar = (name: string) => `getComputedStyle(document.documentElement).getPropertyValue('${name}').trim()`

test.describe('品牌色与徽标文件(v04)', () => {
  // IRIDIUM D4/V43(业主要求④「太克制了…要应用于一个正常的范围」):
  // CHROMA 期「主色不得吃品牌」的断言被后令**反转**;本用例同时补上
  // `CB-07*` 字符串 forbid 挡不住的那一半 —— **计算值**实测。
  test('亮档:品牌接管动作面主色,且语义/调色板/配对色各守其位', async ({ page }) => {
    // 取管理台平台模型页:该面必有默认变体主操作钮(新建平台模型)⇒ 消费者计数不会是 0
    // (FERRUM_V1 D3:原提供商页退役,落点改锚在役管理页)
    await gotoApp(page, '/console/models/platform')
    const brand = await page.evaluate(cssVar('--brand'), '')
    const ring = await page.evaluate(cssVar('--ring'), '')
    const primary = await page.evaluate(cssVar('--primary'), '')
    const chart1 = await page.evaluate(cssVar('--chart-1'), '')
    const destructive = await page.evaluate(cssVar('--destructive'), '')
    expect(brand.toLowerCase(), '--brand 必须是 icon.svg 登记的 Rust 橙').toBe('#d34516')
    expect(ring.toLowerCase(), '焦点环吃品牌(该上清单)').toBe(brand.toLowerCase())
    expect(primary.toLowerCase(), '主色必须由品牌供值(V43 动作面接管)').toBe(brand.toLowerCase())
    expect(chart1.toLowerCase(), '分类调色板不得吃品牌(相邻 ≥70° 契约)').not.toBe(brand.toLowerCase())
    expect(destructive.toLowerCase(), '语义状态色不得吃品牌').not.toBe(brand.toLowerCase())
    // 配对色可读性实测:品牌底与其文字色的 WCAG 比值必须达 AA 文本阈,
    // 且页面上**确实有**真实消费者(只量令牌 = 恒真断言)。
    const pair = await page.evaluate(() => {
      const cs = getComputedStyle(document.documentElement)
      const parse = (hex: string) => {
        // 产物里的 CSS 变量值会被压缩器缩短(`#ffffff` → `#fff`),只认 6 位则读回静默错值
        // (`#fff` 按 6 位解析 = 0x000fff = 纯蓝,实测把白判成蓝 ⇒ 1.84:1 假红)。
        const body = hex.trim().replace('#', '')
        const full = body.length === 3 ? [...body].map(c => c + c).join('') : body
        const n = Number.parseInt(full, 16)
        return [(n >> 16) & 255, (n >> 8) & 255, n & 255] as const
      }
      const lum = ([r, g, b]: readonly [number, number, number]) => {
        const [x, y, z] = [r, g, b].map(v => {
          const s = v / 255
          return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
        })
        return 0.2126 * x! + 0.7152 * y! + 0.0722 * z!
      }
      const bg = cs.getPropertyValue('--primary').trim()
      const fg = cs.getPropertyValue('--primary-foreground').trim()
      const rgbOf = (hex: string) => `rgb(${parse(hex).join(', ')})`
      const target = rgbOf(bg)
      const consumers = [...document.querySelectorAll('button')]
        .filter(el => getComputedStyle(el).backgroundColor === target).length
      const a = lum(parse(bg))
      const b = lum(parse(fg))
      return {
        ratio: (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05),
        consumers,
        bg,
        fg,
      }
    })
    expect(pair.consumers, `页面上必须有真实按钮吃 ${pair.bg}(0 = 判据空转)`).toBeGreaterThan(0)
    expect(pair.ratio, `品牌底/文字对 ${pair.fg} on ${pair.bg} = ${pair.ratio.toFixed(2)}:1 不达 AA`).toBeGreaterThanOrEqual(4.5)
  })

  /**
   * CAESIUM_V1 D7(业主要求⑦「所有输入框正在使用时边框要有品牌色高亮,不要有的有有的没有」)。
   *
   * 环色本就指品牌(上一条用例已量计算值);缺陷在**触发态** —— 注册表副本清一色
   * `focus-visible:`(键盘启发式:鼠标点击与触屏 tap 不命中)⇒「在用」时有的亮有的不亮。
   * 修复位 = `index.css` base 层按 `data-slot` 声明 `:focus`(基元保持与 shadcn 逐字节零差)。
   *
   * 本用例刻意走 **`locator.focus()`(程序化聚焦,非键盘)** 这条最容易露馅的路径,
   * 逐类控件量**计算值**:边框色必须等于 `--brand` 的 rgb 形态,且与未聚焦态不同
   * (只量令牌 = 恒真;必须真把焦点打上去)。
   */
  test('在用态品牌环逐控件统一(程序化聚焦,不吃 focus-visible 启发式)', async ({ page }) => {
    await gotoApp(page, '/keys')
    const brandRgb = await page.evaluate(() => {
      const brand = getComputedStyle(document.documentElement).getPropertyValue('--brand').trim()
      const probe = document.createElement('div')
      probe.style.color = brand
      document.body.append(probe)
      const rgb = getComputedStyle(probe).color
      probe.remove()
      return rgb
    })
    // 一枚真实输入框:创建密钥弹层里的名称
    await page.getByTestId('keys-create').click()
    const field = page.locator('[role="dialog"] input[data-slot="input"]').first()
    await expect(field).toBeVisible()
    // 未聚焦基线**必须先把焦点挪开再量**:reka Dialog 打开即自动聚焦首个可聚焦件
    // (正是这枚输入框)⇒ 直接读 idle 会读到聚焦态,「前后不同色」自证臂当场红
    // (实测 idle = live = rgb(211,69,22) = 本轮首跑症状,是判据缺陷不是产品缺陷)。
    await field.evaluate(el => (el as HTMLInputElement).blur())
    // ⚠ 两态样本都必须**等过渡定形后再取**:件上写的是
    // `transition-[color,box-shadow]`,刚 flip 完就读会量到插值中途 ——
    // 实测 blur 与 focus 两次样本的扩散半径分别落在 0.53px / 1.07px,
    // 两次都读到同一个中间值 ⇒ 报「聚焦无光环(两态全等)」的假红(本轮首跑即此)。
    const settle = async () => { await page.waitForTimeout(320) }
    await settle()
    const read = (el: Element) => {
      const cs = getComputedStyle(el)
      return { border: cs.borderColor, shadow: cs.boxShadow }
    }
    const idle = await field.evaluate(read)
    expect(idle.border, '未聚焦就已吃品牌色 ⇒ 两态无法区分,判据恒真').not.toBe(brandRgb)
    await field.focus()
    await settle()
    const live = await field.evaluate(read)
    expect(live.border, `聚焦后边框未吃品牌(实得 ${live.border},期望 ${brandRgb})`).toBe(brandRgb)
    expect(live.border, '聚焦与未聚焦同色 ⇒ 判据恒真').not.toBe(idle.border)
    // 光环判据量**两态是否真的变了 + 是否为扩散环**,不量颜色串形:
    // Tailwind v4 的 ring 把 `--tw-ring-color` 写成 oklab,Chromium 序列化不换算回 rgb ⇒
    // 旧「shadow 里必须有 `rgb(`」这条臂把正确的环判成「无光环」
    // (实测串为 `oklab(0.586876 0.149307 0.111364 / 0.17868) 0px 0px 0px 3px`)。
    expect(live.shadow, '聚焦无光环(两态 box-shadow 全等)').not.toBe(idle.shadow)
    expect(live.shadow, '光环不是扩散环(缺 0 0 0 形)').toMatch(/0px 0px 0px/)

    // 逐载体同轨:**每枚都必须真的找到并真的聚焦**(旧形态 `if (!count) continue`
    // 让二载体臂一次都没跑过 = 本仓「选择器空转即假绿」的第四次,不做)。
    // 载体清单 = base 层律动覆盖的件类各一枚;组合件的环归**容器**,故 control 聚焦后
    // 同时量 `[data-slot="input-group"]` 祖先出值。
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog')).toBeHidden()
    let carriersChecked = 0
    // FERRUM_V1 D11:载体清单改锚**在役表单最密页** —— 旧 `/console/commerce/plans/new`
    // 随订阅域物理退役 ⇒ 三件(Textarea / SelectTrigger / Switch)的平台模型新建页承接
    // (`/console/models/platform/new`:vm-description / vm-strategy / vm-active 三件同屏)。
    for (const [label, route, sel] of [
      ['Textarea', '/console/models/platform/new', '[data-slot="textarea"]'],
      ['SelectTrigger', '/console/models/platform/new', '[data-slot="select-trigger"]'],
      ['Switch', '/console/models/platform/new', '[data-slot="switch"]'],
      ['InputGroup', '/keys', '[data-testid="key-plaintext-row"] input'],
    ] as const) {
      await gotoApp(page, route)
      // VELUM D8a:线路行不再含 input ⇒ 组合件载体 = 行复制弹层的明文行(先开框)
      if (label === 'InputGroup') {
        // 走**创建流**而非行复制:本 project 的用户可能零密钥(无行可复制);
        // 创建提交后明文弹层必现(创建响应即一次性明文),组合件 + input 在位
        await page.getByTestId('keys-create').click()
        await page.locator('#key-name').fill('v04-ring-probe')
        await page.getByTestId('keys-create-submit').click()
        await expect(page.getByTestId('key-plaintext-row')).toBeVisible()
      }
      const loc = page.locator(sel).first()
      await expect(loc, `${label} 载体在 ${route} 上不存在(判据不可证)`).toBeVisible()
      // VELUM D8a(判据自证修正):明文弹层开框即自动聚焦其 input ⇒ 「静息态」
      // 必须先显式交还焦点再取样,否则 idle=focus,「两态可分」恒真
      await loc.evaluate((el) => (el as HTMLElement).blur())
      await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())
      // 程序化聚焦(与首枚 Input 同轨):本判据要证的是**态**(focus)不是**手势**(click)。
      const idleBorder = await loc.evaluate(el => getComputedStyle(el as HTMLElement).borderColor)
      await loc.focus()
      await page.waitForTimeout(340) // 过渡定形后再取样(见首枚 Input 的 settle 注)
      const painted = await loc.evaluate((el) => {
        const cs = getComputedStyle(el)
        const host = el.closest('[data-slot="input-group"]') as HTMLElement | null
        const hs = host ? getComputedStyle(host) : null
        return {
          focused: el.matches(':focus'),
          border: cs.borderColor,
          shadow: cs.boxShadow,
          hostBorder: hs?.borderColor ?? '',
        }
      })
      expect(painted.focused, `${label} 聚焦未落地`).toBe(true)
      // 组合件由容器出值,其余由件自身出值 ⇒ 两路任一命中品牌即同轨
      expect(
        painted.border === brandRgb || painted.hostBorder === brandRgb,
        `${label} 在用态未随品牌环统一(自身 ${painted.border},容器 ${painted.hostBorder},期望 ${brandRgb})`,
      ).toBe(true)
      // 反向自证:未聚焦必须是 `--input` 灰边,否则「同色」这条判据恒真
      expect(idleBorder, `${label} 未聚焦就已吃品牌色 ⇒ 两态不可分`).not.toBe(brandRgb)
      carriersChecked++
    }
    expect(carriersChecked, '载体臂一枚都没量到 = 判据空转').toBe(4)
  })

  test('暗档:同色相提亮版 + 主色仍由品牌供值(旧「反转浅灰底」形态退役)', async ({ page }) => {
    await page.addInitScript(() => {
      window.localStorage.setItem('hermes-router:ui', JSON.stringify({ theme: 'dark' }))
    })
    await gotoApp(page, '/usage')
    await expect(page.locator('html')).toHaveClass(/dark/)
    const brand = await page.evaluate(cssVar('--brand'), '')
    const primary = await page.evaluate(cssVar('--primary'), '')
    expect(brand.toLowerCase()).toBe('#ef6c33')
    expect(brand.toLowerCase(), '暗档不得与亮档同值(暗底上低透明橙不可辨)').not.toBe('#d34516')
    expect(primary.toLowerCase(), '暗档主色同样吃品牌').toBe(brand.toLowerCase())
  })

  test('活跃度阶梯确实吃品牌(品牌覆盖点)', async ({ page }) => {
    await gotoApp(page, '/usage')
    // URANIUM D9/D12:热力图引擎化后视觉体为 SVG fill(无 bg-brand/* 类);
    // 阶梯色与引擎同源 = 图例色卡(LEVEL_COLOR 单源),量色卡计算色即可证「阶梯吃品牌」。
    const cells = page.locator('[data-testid="activity-legend-swatch"]')
    const ladder = await page.evaluate(() => {
      const out: string[] = []
      for (const el of [...document.querySelectorAll<HTMLElement>('[data-testid="activity-legend-swatch"]')]) {
        out.push(getComputedStyle(el).backgroundColor)
      }
      return out
    })
    expect(ladder.length, '扫描器自证:页面上必须量到阶梯色卡(0 = 判据空转)').toBeGreaterThan(0)
    expect(new Set(ladder).size, '阶梯至少两档不同色(全同 = α 未生效)').toBeGreaterThanOrEqual(2)
    void cells
  })

  test('徽标 = public/icon.svg 文件且真解码(<img>,非内联 path)', async ({ page }) => {
    await gotoApp(page, '/usage')
    const logo = page.locator('img[data-app-logo]').first()
    await expect(logo).toBeVisible()
    const shot = await logo.evaluate(el => ({
      tag: el.tagName,
      src: (el as HTMLImageElement).getAttribute('src'),
      natural: (el as HTMLImageElement).naturalWidth,
      inlineSvg: el.querySelectorAll('svg').length,
    }))
    expect(shot.tag).toBe('IMG')
    expect(shot.src, '徽标 src 必须是文件路径(内联进 JS = 违背要求⑧)').toBe('/icon.svg')
    expect(shot.natural, 'svg 未解码(失败形态必须是「不渲染」而非实心方块)').toBeGreaterThan(0)

    // 内联 path 禁回潮:布局层不得再有 <svg> 手画徽标
    expect(shot.inlineSvg).toBe(0)
    // VANADIUM_V1 D2(第二十一次业主后令②)把文档头规范化后,icon 链 =
    // `favicon.ico(sizes=any)` + SVG 主 + PNG 两档 —— **旧判据「取首个 = SVG」随之
    // 失效**(实测恒红,与本波无关:index.html 与 v04 均未被本波改动,在册为
    // 存量陈旧臂)。现判据改按 **type 取主图标**(与声明序解耦,意图不变:
    // SVG 主图标在位 + PNG 回退在册 + apple-touch 在位)。
    await expect(page.locator('link[rel="icon"][type="image/svg+xml"]')).toHaveAttribute('href', '/icon.svg')
    await expect(page.locator('link[rel="icon"][href="/icon-192.png"]')).toBeAttached()
    await expect(page.locator('link[rel="apple-touch-icon"]')).toHaveAttribute('href', '/icon-touch.png')

    // 登录壳(匿名面)同一份文件
    await page.goto('/login', { waitUntil: 'domcontentloaded' })
    await expect(page.locator('img[data-app-logo]').first()).toBeVisible()
  })
})
