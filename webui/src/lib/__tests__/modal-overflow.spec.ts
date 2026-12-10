import { describe, expect, it } from 'vitest'

/**
 * IRIDIUM_V1 D6(业主要求⑥「对话框中的文本过长要省略或换行,而不是整个对话框可以横向滑动」)。
 *
 * 两条机制同时成立才产生业主所见:
 * ① 三件模态 Content 基座都是 `grid`,而**网格项缺省 `min-width:auto`** ⇒ 一枚不可断的
 *    长值(上游 error 串 / URL / IPv6 / 密钥)把单条隐式轨撑宽;
 * ② `overflow-x:visible` 与 `overflow-y:auto` 并存时,按 CSS Overflow 3,`visible` 计算为
 *    `auto` ⇒ **弹层框自己变成横滚容器**(而不是内容容器)。
 *
 * 修在基元(R-24 登记式扩展),不在 ≈40 处调用点逐处补 class —— 同仓教训:
 * 「第 27 处必然再漏」(KvRow / Popover 高度 / Select min-w 皆此族)。
 * 像素侧真值 = e2e `m01 [xv]`(jsdom 无布局引擎,此处只能钉接线)。
 */
/** `import.meta.glob` 只吃字面量 ⇒ 采全量 *Content.vue,再按名取模态三件 */
const sources = import.meta.glob<string>('../../components/ui/**/*Content.vue', {
  eager: true,
  query: '?raw',
  import: 'default',
})

const MODAL_CONTENTS = [
  '../../components/ui/dialog/DialogContent.vue',
  '../../components/ui/dialog/DialogScrollContent.vue',
  '../../components/ui/alert-dialog/AlertDialogContent.vue',
]

describe('弹层正文零横滑 (IRIDIUM D6 / R-24)', () => {
  it('扫描器自证:三枚模态 wrapper 全部采到(0 命中 = 本用例空转)', () => {
    const missing = MODAL_CONTENTS.filter(p => !(p in sources))
    expect(missing, `采集面缺件 ⇒ 判据失效: ${missing.join(', ')}`).toEqual([])
  })

  it.each(MODAL_CONTENTS)('%s 必须有横向溢出闸 + 子项尺寸地板', (path) => {
    const code = sources[path] ?? ''
    expect(code, `${path} 缺 overflow-x-hidden ⇒ 框体自身成为横滚宿主`).toContain('overflow-x-hidden')
    expect(code, `${path} 缺 [&>*]:min-w-0 ⇒ 网格项 min-width:auto 被长值撑破`).toContain('[&>*]:min-w-0')
  })

  it('AlertDialogContent 不得只有横向闸(它历史上连纵向 max-h 都没有)', () => {
    const code = sources['../../components/ui/alert-dialog/AlertDialogContent.vue'] ?? ''
    expect(code, '长确认正文(级联删除清单)必须有纵向滚动宿主').toContain('max-h-[calc(100dvh-2rem)]')
    expect(code).toContain('overflow-y-auto')
  })
})
