import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { settingsApi } from '@/api'
import { http } from '../http'
import { usePublicConfigStore } from '@/stores/public-config'
import { useBrandStore } from '@/stores/brand'

/**
 * STACK_V1 ST-04 的**行为判据**：管理台改品牌名后，消费面「不刷新即随动」。
 *
 * 台账原判据写的是 e2e；本件用 jsdom 级等价判据走同一条链：
 * `settingsApi.updateSettings` → 总线发射 → store 重取 `/api/v1/public/config` → `brand.brandName` 变。
 * 关键约束 = **全程没有任何页面侧的刷新接线**（旧形态 12 处手工 `refreshPublicConfig()`
 * 正是那条可被漏写的线；臂 `VS-33a` 已禁止其回潮）。
 */

let snapshotBrand = 'Acme'
const seen: string[] = []

http.defaults.adapter = async (config) => {
  const url = config.url ?? ''
  seen.push(url)
  const data = url === '/api/v1/public/config'
    ? { brand_name: snapshotBrand, oauth: { providers: [] } }
    : { settings: { brand_name: snapshotBrand } }
  return { data, status: 200, statusText: '', headers: {}, config }
}

beforeEach(() => {
  setActivePinia(createPinia())
  localStorage.clear()
  snapshotBrand = 'Acme'
  seen.length = 0
})

describe('STACK_V1 ST-04：写成功即驱动公共配置随动', () => {
  /** PS-02 拆分后的装载序:**取快照**是公共配置域的职责,品牌域只接收推入 ⇒
   *  判据要跑同一条链,必须实例化 `usePublicConfigStore()`(旧形态由 `useUiStore()` 顺带触发)。 */
  const mountStores = () => ({ config: usePublicConfigStore(), brand: useBrandStore() })

  it('store 创建即取一次快照', async () => {
    const { brand } = mountStores()
    await flushPromises()
    expect(brand.brandName).toBe('Acme')
    expect(seen.filter(u => u === '/api/v1/public/config')).toHaveLength(1)
  })

  it('改品牌名 ⇒ 页面只发一句设置写,brandName 仍随动(总线在定义侧)', async () => {
    const { brand } = mountStores()
    await flushPromises()
    // 服务端事实源随写而变;页面侧**没有**第二句刷新
    const write = settingsApi.updateSettings({ brand_name: 'Northwind' })
    snapshotBrand = 'Northwind'
    await write
    await flushPromises()
    expect(seen.filter(u => u === '/api/v1/public/config')).toHaveLength(2)
    expect(brand.brandName).toBe('Northwind')
  })
})
