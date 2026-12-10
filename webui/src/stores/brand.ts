import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { applyBrandVars, brandVarsFor } from '@/lib/color'
import { STORAGE_KEYS, localGet, localSet } from '@/lib/storage'

/**
 * STACK_V1 PS-02:品牌位独立成域(自 `stores/ui.ts` 拆出)。
 *
 * 拆的理由是性质不同:名与色是**服务端下发的只读事实**(公共配置推入),
 * 而主题/侧栏/每页条数是**本机偏好** —— 旧形态把两者塞进同一枚 store,
 * 于是「本机偏好」的装载路径(localStorage)与「服务端快照」的装载路径
 * 混在一条链上,读代码时无法判断某一位到底归谁写。
 *
 * 不变量 V22(零代码兜底):此处**没有任何厂牌名字面量**;取不到 = 空串 =
 * 消费面不渲染品牌段。缓存存**派生后的覆写位**而非原始 hex:首帧内联脚本
 * (`index.html`)里没有也不该有第二份颜色算术。
 */

interface BrandCache { name: string; vars: Record<string, string> | null }

/** 读上次服务端真值(同浏览器内的首帧来源);读失败 = 未就绪(空串 / null) */
function readBrandCache(): BrandCache {
  try {
    const raw = localGet(STORAGE_KEYS.brand)
    if (!raw) return { name: '', vars: null }
    const parsed = JSON.parse(raw) as { name?: unknown, vars?: unknown }
    return {
      name: typeof parsed.name === 'string' ? parsed.name : '',
      vars: parsed.vars && typeof parsed.vars === 'object'
        ? parsed.vars as Record<string, string>
        : null,
    }
  }
  catch {
    return { name: '', vars: null }
  }
}

function writeBrandCache(name: string, vars: Record<string, string> | null): void {
  try {
    localSet(STORAGE_KEYS.brand, JSON.stringify({ name, vars, at: Date.now() }))
  }
  catch { /* 隐私模式/配额:降级为「未就绪」,绝不退回字面量 */ }
}

export const useBrandStore = defineStore('brand', () => {
  // 装载即读:首帧真名/真色的双闸之二(之一 = index.html 内联脚本重放)。
  const cached = readBrandCache()
  const name = ref(cached.name)
  applyBrandVars(cached.vars)

  /**
   * 品牌名(要求⑥):`null` = 内置数据尚未到位 ⇒ 消费面**不渲染品牌段**
   * (旧形态在此拼出厂厂牌名兜底,就是刷新闪出的初始名 —— 见 OV2-06 断言)。
   */
  const brandName = computed<string | null>(() => name.value || null)

  /**
   * 唯一写点:公共配置快照到达时由 `usePublicConfigStore` 推入
   * (名进缓存供首帧、色派生四枚覆写位并同样进缓存)。
   * `color` 空串 = 未设置 = CSS 出厂色(覆写位清空)。
   */
  function applyFromConfig(nextName: string, color: string): void {
    name.value = nextName
    const vars = color ? brandVarsFor(color) : null
    applyBrandVars(vars)
    writeBrandCache(nextName, vars)
  }

  return { brandName, applyFromConfig }
})
