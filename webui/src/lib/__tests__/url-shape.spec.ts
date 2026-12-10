import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { describe, expect, it } from 'vitest'
import { QUERY_ALLOWED_FILES } from '@/lib/urlPolicy'

/**
 * VANADIUM_V1 D5(第二十一次后令④,V115):URL 形态的可判定面。
 *
 * ① 路由表的 `path` 里不得出现 `?`/`#`(页面身份只准住在路径段);
 * ② 读写路由查询串的落点必须 ⊆ `lib/urlPolicy.ts::QUERY_ALLOWED_FILES`,
 *    且集合非空 —— 命中下限自证,否则「零违规」与「什么都没扫到」输出相同(本仓在册教训)。
 */

const SRC = join(process.cwd(), 'src')

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const full = join(dir, name)
    if (statSync(full).isDirectory()) return walk(full)
    return /\.(vue|ts)$/.test(name) && !name.includes('.spec.') ? [full] : []
  })
}

/** 查询串读写点:`route.query` / `to.query` / `{ query: ... }`(排除 `query: '?url'` 这类资产键) */
const QUERY_PATTERNS = [/route\.query\b/, /to\.query\b/, /\bquery:\s*[{]/]

describe('URL 形态策略 (VANADIUM_V1 D5)', () => {
  it('路由表 path 零查询串/零哈希', () => {
    const text = readFileSync(join(SRC, 'router/index.ts'), 'utf8')
    const paths = [...text.matchAll(/^\s*path:\s*'([^']*)'/gm)].map(m => m[1]!)
    expect(paths.length, '路由表解析必须有命中(空转判据自检)').toBeGreaterThan(30)
    for (const p of paths) {
      // `?` 只准作为 vue-router 的**可选路径段**标记(`/:name?`),不得作为查询串起点
      for (const seg of p.split('/')) {
        if (seg.includes('?') || seg.includes('#'))
          expect(seg, `路由段必须要么是路径、要么是可选段 :name?: ${p}`).toMatch(/^:[A-Za-z][A-Za-z0-9]*\?$/)
      }
    }
    // 归一后的三类页面身份必须是路径段形态
    // 基路径与深链**各立一条记录**:vue-router 的可选段只作用末段(`?` 挂不上必需字面量)
    // FERRUM_V1 D3:提供商面两形(`console/providers/new[/:vendor]`)随页面族退役,
    // 改锚到在役的平台模型「新建页 + 编辑深链」两形(同一判定意图)。
    for (const want of ['console/mail', 'console/mail/:tab', 'console/settings', 'console/settings/:section', 'console/models/platform/new', 'console/models/platform/:id/edit', 'console/usage', 'console/usage/user/:userId', '/invite/:invite'])
      expect(paths, `路由表缺路径形态 ${want}`).toContain(want)
  })

  it('查询串消费点集合 ⊆ 在册白名单(带命中下限)', () => {
    const allowed = new Set<string>(QUERY_ALLOWED_FILES)
    const consumers: string[] = []
    for (const file of walk(SRC)) {
      const text = readFileSync(file, 'utf8')
      if (file.endsWith('lib/urlPolicy.ts')) continue
      if (QUERY_PATTERNS.some(re => re.test(text)))
        consumers.push(relative(SRC, file).replaceAll('\\', '/'))
    }
    expect(consumers.length, '扫描器必须至少命中在册文件(空扫 = 假绿)').toBeGreaterThanOrEqual(allowed.size)
    for (const c of consumers)
      expect([...allowed], `${c} 新增查询串消费点未登记理由`).toContain(c)
  })

  it('邀请链接与邮件分区 URL 出面上零查询串', () => {
    // 呈现面产生链接的唯一两处:lib/invite.ts 与邮件中心 switchTab
    const invite = readFileSync(join(SRC, 'lib/domain/invite.ts'), 'utf8')
    expect(invite).toContain('/invite/')
    expect(invite).not.toMatch(/`[^`]*\?[a-z]+=|'\/[a-z-]+\?/)
    const mail = readFileSync(join(SRC, 'pages/console/MailCenterPage.vue'), 'utf8')
    expect(mail).toContain('/console/mail/')
    expect(mail).not.toMatch(/query:\s*\{[^}]*tab/)
  })
})
