/**
 * STRONTIUM_V1 D14(V372,业主令⑲):网站图标运行时覆写单源。
 *
 * 出厂图标由 `index.html` 静态声明(`/favicon.ico` 等,构建期经
 * `scripts/webui_favicon.mjs` 生成);管理员自定义值(空串 = 未设置)经
 * `/api/v1/public/config` 的 `site_avatar_url` 下发,本模块运行时覆写既有 `<link rel="icon">`
 * 的 href —— 不新增节点、不删除静态出厂声明(未设置/拉取失败 = 出厂图标恒在)。
 *
 * V372 边界:版权与关于页的项目图标**不受**此值影响(它们用 BrandIcon/项目资产,
 * 零消费本函数)。
 */
const FACTORY_ICON = '/favicon.ico'

/** 文档内现有 icon link(href 命中出厂路径);找不到 = null(未挂载态)。 */
function factoryLink(): HTMLLinkElement | null {
  const links = document.querySelectorAll<HTMLLinkElement>('link[rel="icon"]')
  for (const l of links) {
    if (l.getAttribute('href') === FACTORY_ICON) return l
  }
  return links[0] ?? null
}

/** 应用 favicon 覆写:url 空 = 恢复出厂;非空 = 覆写首个 icon link 的 href。 */
export function applyFavicon(url: string | null | undefined): void {
  const link = factoryLink()
  if (!link) return
  const trimmed = (url ?? '').trim()
  link.setAttribute('href', trimmed === '' ? FACTORY_ICON : trimmed)
}
