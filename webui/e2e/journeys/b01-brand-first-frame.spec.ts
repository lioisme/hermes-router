import { expect, test, type Page } from '@playwright/test'
import { adminApi, adminToken, env } from '../fixtures/helpers'

/**
 * OBSIDIAN_V2 D4/D11(业主要求⑥)· 品牌名首帧与零兜底的行为门禁。
 *
 * 判据 = 业主表述本身:「刷新时闪出初始名称」+「禁止硬编码或用系统名称兜底」⇒
 *  ① 改名后整页加载期间的 `document.title` **序列**里,旧厂牌名一次都不许出现
 *     (只断言终态 = 抓不到「先闪出厂牌名、再换成真名」那一帧,而那正是业主所见的形态);
 *  ② 取不到配置(`public/config` 断链)时品牌段**缺位**,而不是静默显某个名字;
 *  ③ 被测词不写死:旧厂牌名在测试内从 `/public/config` 现读 ⇒ 本用例不依赖任何字面量,
 *     源码里回潮兜底字符串照样被②抓到。
 *
 * 存储卫生:引导器导出的 storageState 可能带品牌缓存(缓存优先是设计,不是缺陷),
 * 故每次判据前 warm-up 一次并清空 localStorage ⇒ 断言的是「无缓存 + 无配置」的真兜底面。
 * 品牌名改动必须在本用例内还原(引导器库为全套 e2e 共用)。
 */

const CUSTOM_BRAND = 'Acme 网关'

async function setBrand(page: Page, name: string): Promise<void> {
  const token = await adminToken(page)
  const res = await adminApi(page, token).patch('/api/v1/admin/settings', { brand_name: name })
  expect(res.status(), `改品牌名失败:${res.status()}`).toBe(200)
}

async function currentBrand(page: Page): Promise<string> {
  const res = await page.request.get(`${env.base}/api/v1/public/config`)
  expect(res.ok(), `公开配置读取失败:${res.status()}`).toBe(true)
  return String((await res.json()).brand_name ?? '')
}

/**
 * 标题采样器:整段加载期间的每一次标题变化都入册(init script 逐文档重置)。
 * 观测根必须用 `document` 本身 —— addInitScript 跑在 `<html>` 解析之前,
 * 以 `document.documentElement` 为 target 会当场抛错(实测只剩两帧假通过)。
 */
function installTitleSampler(page: Page): Promise<unknown> {
  return page.addInitScript(() => {
    const w = window as unknown as { __titles: string[] }
    w.__titles = []
    const push = () => {
      const last = w.__titles[w.__titles.length - 1]
      if (w.__titles.length < 200 && last !== document.title) w.__titles.push(document.title)
    }
    push()
    document.addEventListener('DOMContentLoaded', push)
    window.addEventListener('load', push)
    new MutationObserver(push).observe(document, {
      subtree: true,
      childList: true,
      characterData: true,
    })
  })
}

function titles(page: Page): Promise<string[]> {
  return page.evaluate(() => (window as unknown as { __titles: string[] }).__titles)
}

/** 清缓存后的一次纯净首帧加载。 */
async function coldLoad(page: Page, path: string): Promise<void> {
  await page.goto(`${env.base}${path}`, { waitUntil: 'load' }).catch(() => undefined)
  await page.evaluate(() => localStorage.clear())
  await page.goto(`${env.base}${path}`, { waitUntil: 'load' }).catch(() => undefined)
  await expect(page.locator('#app')).toBeVisible({ timeout: 15_000 })
}

test.describe('b01 品牌名首帧与零兜底(要求⑥)', () => {
  test('改名后整页加载:标题序列零旧厂牌名,首帧即真名', async ({ page }) => {
    test.setTimeout(90_000)
    const original = await currentBrand(page)
    expect(original.length, '出厂品牌名不得为空串').toBeGreaterThan(0)
    try {
      await setBrand(page, CUSTOM_BRAND)
      await installTitleSampler(page)
      await coldLoad(page, '/login')
      const seen = await titles(page)
      expect(seen.length, '标题采样器未取到任何帧(采样失效)').toBeGreaterThan(0)
      const polluted = seen.filter(t => t.includes(original))
      expect(polluted, `标题帧残留旧厂牌名:${JSON.stringify(polluted)}`).toEqual([])
      // 「闪一帧初始名称」= 真名之后又退回别的串 ⇒ 以「首个真名帧之后的每一帧都必须是真名」
      // 为判据(与 JS 前占位帧有几帧无关,不依赖 index.html 的字面量)。
      const firstBranded = seen.findIndex(t => t.includes(CUSTOM_BRAND))
      expect(firstBranded, `从未出现真名标题:${JSON.stringify(seen)}`).toBeGreaterThanOrEqual(0)
      const regress = seen.slice(firstBranded).filter(t => !t.includes(CUSTOM_BRAND))
      expect(regress, `真名之后标题退回其它串(闪帧缺陷):${JSON.stringify(regress)}`).toEqual([])
    }
    finally {
      await setBrand(page, original)
    }
  })

  test('配置断链:界面品牌段缺位而非兜底', async ({ page }) => {
    test.setTimeout(90_000)
    const original = await currentBrand(page)
    try {
      await setBrand(page, CUSTOM_BRAND)
      await page.route('**/public/config', route => route.abort())
      await installTitleSampler(page)
      await coldLoad(page, '/login')
      // VANADIUM_V1 D2(V112)改判探针对象:`<title>` 现由**服务端文档腿**按
      // settings.brand_name 注入(爬虫与收藏夹读到的就是真名),它不再是
      // 「前端有没有兜底」的证据。V22 保护的对象 = 前端在拿不到服务端品牌时
      // 不得凭空造名 ⇒ 量**正文可见品牌段**(document.title 不进 innerText)。
      //
      // FULLVALIDATION_V1 D6 收窄探针作用域:旧形扫**整页** innerText,而页脚版权行
      // 刻意署**项目身份**(NICKEL_V1 D6 / 不变量 V339:`lib/project.ts::PROJECT_NAME`,
      // 与「站点品牌 brand_name」分栏;宪审 PN1 对该文件豁免)⇒ 当实例品牌恰为
      // 「Hermes Router」时,页脚署名被误判成「代码兜底回潮」(b01 长期红)。
      // 本判据要保护的是**品牌段**,故按自身注释的口径排除 `<footer>`(项目署名)。
      const bodyText = await page.evaluate(() => {
        const clone = document.body.cloneNode(true) as HTMLElement
        clone.querySelectorAll('footer').forEach(el => el.remove())
        return clone.innerText
      })
      const polluted = [original, CUSTOM_BRAND].filter(w => w && bodyText.includes(w))
      expect(polluted, `取不到配置仍在界面出现品牌词(= 代码兜底回潮):${JSON.stringify(polluted)}\n${bodyText.slice(0, 200)}`).toEqual([])
      // 断链不得白屏:登录表单仍可用
      await expect(page.locator('input').first()).toBeVisible()
    }
    finally {
      await page.unroute('**/public/config')
      await setBrand(page, original)
    }
  })
})
