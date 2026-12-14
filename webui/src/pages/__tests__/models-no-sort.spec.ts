/**
 * HOLMIUM_V1 D6(第六十五次业主令⑥):模型目录排序功能**整链退役**的镜像防线。
 *
 * 排序历史:SAMARIUM_D2(菜单式)→ EUROPIUM_D8/D9(表头两态+多列同时)→
 * TERBIUM_D2(default 激活 + th aria-sort + 主次指示)—— 全部于本批**退役**。
 * 退役面 = 客户端整链(态/循环/aria-sort/指示器/价格双键比较);后端
 * `catalog.rs::model_catalog` 无排序参数 ⇒ 零改,顺序 = 服务端自然序。
 *
 * 「删功能 ≠ 删防线」:旧 `models-sort.spec.ts` 断言的是「排序在位」,随功能
 * 整体翻转为本件的「零残留」断言 —— 任一排序工件回潮即红(防三态箭头 / 表头
 * button / aria-sort / sortState 映射 / locale 排序入口静默复活)。
 */
import { describe, expect, it } from 'vitest'

const page = (async () => {
  const mods = import.meta.glob<string>('../ModelsPage.vue', { query: '?raw', import: 'default', eager: true })
  return Object.values(mods)[0] ?? ''
})()

describe('HOLMIUM_V1 D6 模型目录零排序(防回潮镜像)', () => {
  it('排序状态与循环函数零残留(sortState/cycleSort/sortAriaOf/sortRankOf)', async () => {
    const code = await page
    expect(code).not.toContain('sortState')
    expect(code).not.toContain('function cycleSort')
    expect(code).not.toContain('function sortAriaOf')
    expect(code).not.toContain('function sortRankOf')
    expect(code).not.toContain('SortKey')
  })

  it('表头零排序交互(无 button / aria-sort 绑定 / 排序 testid / 排序专用图标)', async () => {
    const code = await page
    // 绑定语法与属性形态双查(注释中的历史词「aria-sort」不视为残留)
    expect(code).not.toContain(':aria-sort')
    expect(code).not.toContain('aria-sort=')
    expect(code).not.toContain('models-sort-head')
    // 排序专用图标禁回潮。注:ArrowDown/ArrowUp 自 BERKELIUM D6(令⑤)起是
    // **价格语义图标**(输入/输出,与 Token 指标同集),不再是排序工件 ——
    // 排序面判据收窄为「排序三态/双态箭头」图标名。
    for (const icon of ['ArrowUpDown', 'ArrowDownUp', 'ChevronsUpDown']) {
      expect(code, `排序图标 ${icon} 禁回潮`).not.toContain(icon)
    }
  })

  it('目录顺序 = 服务端自然序(客户端零 sort 调用)', async () => {
    const code = await page
    expect(code).not.toContain('rows.sort(')
    expect(code).not.toContain('localeCompare')
    expect(code).not.toContain('input_price - b.input_price')
  })

  it('表头 = 纯标签九列(WO-126 令⑥列重构;UNQUADNILIUM_V1 令⑦改判:状态列第二位 + sticky/wide-scroll + 厂商/类型筛选恢复)', async () => {
    const code = await page
    expect(code).toContain('<TableHead :class="[COL.name.cls, MODEL_STICKY_CLS]" data-col-display="identity">{{ t(\'models.columnId\') }}</TableHead>')
    // UNQUADNILIUM_V1 令⑦:状态指标列 = 第二位(模型名称之后),先于计价模式列。
    const nameIdx = code.indexOf("{{ t('models.columnId') }}")
    const statusIdx = code.indexOf("{{ t('models.columnStatus') }}")
    const badgeIdx = code.indexOf("{{ t('metrics.billingMode') }}")
    expect(statusIdx).toBeGreaterThan(nameIdx)
    expect(statusIdx).toBeLessThan(badgeIdx)
    // WO-126 令⑥:价格拆三列(仅最终价),延迟/吞吐入列;类型/可用率列退役。
    expect(code).toContain("<TableHead :class=\"COL.num.cls\">{{ t('virtualModels.columnInputPrice') }}</TableHead>")
    expect(code).toContain("<TableHead :class=\"COL.num.cls\">{{ t('virtualModels.columnOutputPrice') }}</TableHead>")
    expect(code).toContain("<TableHead :class=\"COL.num.cls\" data-col-priority=\"secondary\">{{ t('virtualModels.columnCachePrice') }}</TableHead>")
    expect(code).toContain("{{ t('models.columnLatency') }}")
    expect(code).toContain("{{ t('models.columnThroughput') }}")
    expect(code).toContain('models-search')
    // WO-141 令①改判(取代 UNQUADNILIUM_V1 令⑦的 wide-scroll 锚):目录仅 8 列,
    // 1760px 表宽下限 = 横滚/间距过大根因 ⇒ wide-scroll 退役(SCROLL_TABLES 同批除名),
    // sticky 改响应式档(lib/columns.ts 单源);厂商/类型/时间窗筛选同排(令⑪)。
    expect(code).toContain('<StackTable>')
    expect(code).not.toContain('<StackTable wide-scroll>')
    expect(code).toContain('MODEL_STICKY_CLS = LIB_MODEL_STICKY_CLS')
    expect(code).toContain('models-vendor-filter')
    // T2(2026-12-14 令②):时间窗/类型/模态改回 ToggleGroup 分段口径
    expect(code).toContain('<ToggleGroup')
    expect(code).toContain('models-window-')
    expect(code).toContain('models-type-filter-option-')
    expect(code).toContain('models-modality-filter-option-')
    expect(code).not.toContain('models-window-select')
  })
})