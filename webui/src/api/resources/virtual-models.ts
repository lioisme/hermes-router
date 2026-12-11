/**
 * STACK_V1 SD-01:`virtualModelsApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { qs, boolRows, boolRow } from '../lib/request'
import type { BatchOp, BatchResult } from '../types'
import type { VirtualModelDto, ModelTier, PricingMode, RouteDto, RouteUpdate, VirtualModelPageDto, VirtualModelEnvelope, RoutesEnvelope, RouteEnvelope } from '../types'

export const virtualModelsApi = {

  // ---- virtual models ----
  /** AURUM_V1 D10:服务端分页 */
  /** AURUM_V1 D10:服务端分页;ORION_V1 D6:q 模糊搜索(name LIKE)服务端下推 */
  async virtualModels(page = 1, pageSize = 20, q?: string, vendor?: string, signal?: AbortSignal): Promise<VirtualModelPageDto> {
    const { data } = await http.get<VirtualModelPageDto>(
      `${endpoints.adminVirtualModels}${qs({ page, page_size: pageSize, q, vendor })}`, { signal },
    )
    return { ...data, virtual_models: boolRows(data.virtual_models) }
  },
  /** 单查虚拟模型(FULL_V1 G-2) */
  async virtualModel(id: number, signal?: AbortSignal): Promise<VirtualModelDto> {
    const { data } = await http.get<VirtualModelEnvelope>(
      `${endpoints.adminVirtualModels}/${id}`, { signal },
    )
    return boolRow(data.virtual_model)
  },
  async createVirtualModel(body: {
    name?: string
    description?: string
    input_price?: number
    output_price?: number
    /** CALIBER_V1 D3:缓存命中单价(USD/1M) */
    cache_price?: number
    /** PLATINUM_V2 D4:描述性元数据 */
    context_window?: number
    max_output_tokens?: number
    /** 模态声明(闭集 text/image/audio/video/pdf;缺省 = 保留/空) */
    input_modalities?: string[]
    output_modalities?: string[]
    /** 公共标签库内的标签名(缺省 = 空) */
    tags?: string[]
    /** 显式厂商键(空 = 按名派生) */
    vendor_key?: string
    /** 元数据同步锁(1 = 同步不覆写) */
    metadata_sync_locked?: boolean
    /** COBALT_V1 D14(V355):档位(缺省 normal);ROENTGENIUM TG07:类型与价格解耦,
     *  免费/测试缺省倍率 0,free 档售出倍率仅 0(400 free_multiplier_must_be_zero) */
    model_tier?: ModelTier
    /** 15D D02:计价模式(缺省 per_token);per_request 应付恒为按次单价 */
    pricing_mode?: PricingMode
    /** 15D D02:按次单价(USD/call;per_request 模式下的应付恒值) */
    price_per_request?: number
    /** LAWRENCIUM_V1 D5(令⑧):出售/收购倍率(缺省分档:normal 1.0 / free·test 0.0) */
    sale_multiplier?: number
    purchase_multiplier?: number
    is_active?: boolean
    /** COBALT_V1 D12(V352):价格同步锁(与 update 对齐;DUBNIUM F5 入参一致化) */
    price_sync_locked?: boolean
  }): Promise<VirtualModelDto> {
    const { data } = await http.post<VirtualModelEnvelope>(endpoints.adminVirtualModels, body)
    return boolRow(data.virtual_model)
  },
  async updateVirtualModel(id: number, body: {
    name?: string
    description?: string
    input_price?: number
    output_price?: number
    /** CALIBER_V1 D3:缓存命中单价(USD/1M) */
    cache_price?: number
    /** PLATINUM_V2 D4:描述性元数据(缺省 = 保留) */
    context_window?: number
    max_output_tokens?: number
    /** 模态声明(缺省 = 保留) */
    input_modalities?: string[]
    output_modalities?: string[]
    /** 公共标签库内的标签名(缺省 = 保留) */
    tags?: string[]
    /** 显式厂商键(空串 = 清空,回落按名派生) */
    vendor_key?: string
    /** 元数据同步锁(缺省 = 保留) */
    metadata_sync_locked?: boolean
    /** COBALT_V1 D14(V355):档位(缺省 = 保留);ROENTGENIUM TG07:类型与价格解耦 */
    model_tier?: ModelTier
    /** 15D D02:计价模式(缺省 = 保留) */
    pricing_mode?: PricingMode
    /** 15D D02:按次单价(缺省 = 保留) */
    price_per_request?: number
    /** LAWRENCIUM_V1 D5(令⑧):出售/收购倍率(缺省 = 保留;ROENTGENIUM TG07:free 档仅 0) */
    sale_multiplier?: number
    purchase_multiplier?: number
    is_active?: boolean
    /** COBALT_V1 D12(V352):价格同步锁(缺省 = 保留) */
    price_sync_locked?: boolean
  }): Promise<VirtualModelDto> {
    const { data } = await http.patch<VirtualModelEnvelope>(`${endpoints.adminVirtualModels}/${id}`, body)
    return boolRow(data.virtual_model)
  },
  async deleteVirtualModel(id: number): Promise<void> {
    await http.delete(`${endpoints.adminVirtualModels}/${id}`)
  },
  async routes(vmId: number, signal?: AbortSignal): Promise<RouteDto[]> {
    const { data } = await http.get<RoutesEnvelope>(
      endpoints.adminVirtualModelRoutes(vmId), { signal },
    )
    return boolRows(data.routes)
  },
  async createRoute(vmId: number, body: {
    /** DUBNIUM_V1 D4:目标 = 上游模型专业 ID(`mdl_<uuidv7>`)。 */
    physical_model_uid: string
    weight?: number
    priority?: number
    is_active?: boolean
  }): Promise<RouteDto> {
    const { data } = await http.post<RouteEnvelope>(endpoints.adminVirtualModelRoutes(vmId), body)
    return boolRow(data.route)
  },
  /** `force` = CADMIUM R9 知情放行位(RESIDUAL D3):仅确认框同意后才带,基线请求字节不变 */
  async deleteRoute(vmId: number, routeId: number, force = false): Promise<void> {
    await http.delete(endpoints.adminVirtualModelRoute(vmId, routeId) + (force ? '?force=true' : ''))
  },
  /** 原生批量启停/删除;force 是「知情放行最后可服务腿」的显式位。 */
  async batchRoutes(vmId: number, ids: number[], op: BatchOp, force = false): Promise<BatchResult> {
    const { data } = await http.post<BatchResult>(
      endpoints.adminVirtualModelRoutesBatch(vmId) + qs({ force: force || undefined }),
      { ids, op },
    )
    return data
  },
  /** 路由编辑(PORTAL_V2 D10):PATCH 语义复用 PUT。
   *  TY-03:响应 = `{ route: 富化快照 }`(APEX D11「写响应 ⊇ 列表行形」在信封**内层**成立),
   *  键由 `RouteEnvelope` 钉死 —— 后端漏包即类型错,而非 toBool(undefined)→false 污染受控 Switch。 */
  async updateRoute(vmId: number, routeId: number, body: RouteUpdate, force = false): Promise<RouteDto> {
    const { data } = await http.patch<RouteEnvelope>(
      endpoints.adminVirtualModelRoute(vmId, routeId), force ? { ...body, force: true } : body,
    )
    return boolRow(data.route)
  },
  /** 人工解除关联模型的冷却/熔断/退役。 */
  async resetRouteHealth(vmId: number, routeId: number): Promise<{ reset: boolean }> {
    const { data } = await http.post<{ reset: boolean }>(
      endpoints.adminVirtualModelRouteHealthReset(vmId, routeId),
    )
    return data
  },
}
