import { CREDITS, TECH_STACK } from './credits'

/**
 * 关于页徽标单源(UNHEXTRIUM_V1 W1;第一百六十次业主令①)。
 *
 * 业主令:使用标准 GitHub / shields 徽标,背景用品牌色,图标用白/黑,逐枚正确、
 * 零 404。本站采用 **shields 静态徽标**(`img.shields.io/badge/…`),不依赖 GitHub
 * API —— `PROJECT_REPO_URL` 当前匿名 404,任何 `github/stars` 动态徽标都会返回
 * `repo not found`。静态 URL 由本文件唯一构造,`badges_live.mjs` 逐枚探活。
 *
 * 形状事实与图标 slug 住 `credits.ts`(名称/许可同源);本文件只做 URL 呈现派生。
 */

export interface Badge {
  readonly id: string
  /** shields 左段(label);固定英文事实词,不随语种 */
  readonly label: string
  /** shields 右段(message) */
  readonly message: string
  /** 背景色(hex,不带 #) */
  readonly color: string
  /** simple-icons slug(shields `logo=` 参数) */
  readonly logo: string
  /** 图标/文字前景档(白/黑二选一;远程 SVG 无法跟随 CSS 主题) */
  readonly logoColor: 'white' | 'black'
  readonly href?: string
  readonly testid?: string
}

/** shields 段转义:shields 以 `-` 分段,`_` 表空格,`/` 会被当路径分隔 ⇒ 三处必须编码。 */
function shieldSegment(s: string): string {
  return s
    .replace(/%/g, '%25')
    .replace(/\//g, '%2F')
    .replace(/-/g, '--')
    .replace(/_/g, '__')
    .replace(/ /g, '_')
}

/** 唯一 URL 构造点(禁页面内再拼第二份)。 */
export function shieldUrl(b: Badge): string {
  const color = b.color.replace(/^#/, '')
  return `https://img.shields.io/badge/${shieldSegment(b.label)}-${shieldSegment(b.message)}-${color}?style=flat&logo=${b.logo}&logoColor=${b.logoColor}`
}

export interface BadgeContext {
  readonly version: string
  readonly license: string
  readonly repoUrl: string
}

/** 项目事实三枚 + 技术栈/致谢(形状与许可取自 `credits.ts`)。 */
export function buildBadges(ctx: BadgeContext) {
  const repo = ctx.repoUrl.replace(/^https?:\/\/github\.com\//, '')
  const project: Badge[] = [
    { id: 'version', label: 'version', message: ctx.version, color: '#f74c00', logo: 'rust', logoColor: 'white', testid: 'about-version' },
    { id: 'license', label: 'license', message: ctx.license, color: '#2ea44f', logo: 'opensourceinitiative', logoColor: 'white', testid: 'about-license' },
    { id: 'repo', label: 'GitHub', message: repo, color: '#181717', logo: 'github', logoColor: 'white', href: ctx.repoUrl, testid: 'about-repo' },
  ]
  const tech: Badge[] = TECH_STACK.map(s => ({
    id: s.name,
    label: s.name,
    message: s.note,
    color: s.color,
    logo: s.logo,
    logoColor: s.logoColor,
  }))
  const credits: Badge[] = CREDITS.map(c => ({
    id: c.id,
    label: 'license',
    message: c.license,
    color: c.color,
    logo: c.logo,
    logoColor: c.logoColor,
  }))
  return { project, tech, credits }
}
