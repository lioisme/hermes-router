/**
 * UNBIOCTIUM_V1 批5 U5-1(业主令⑦):`modelSyncApi` —— 模型数据同步器统一入口。
 *
 * 一个入口管理全部同步任务:目录同步(models.dev 元数据/上下文窗/模态/推理)
 * ＋价格同步三源(**价格同步是数据同步器的一部分**)。出站抓取在服务端完成
 * (复用 `AppState.http` 单源,V304);前端只触发与呈现。
 * 失败 fail-closed:抓取/解析失败 ⇒ 502,库零写入。
 * 旧 `priceSyncApi`(/admin/price-sync/*)随统一入口退役。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type { CatalogSyncResultDto, ModelMetadataSyncReport, ModelSyncStatusDto, PriceSyncResultDto } from '../types'

export const modelSyncApi = {
  /** 统一状态:两轨任务清单 + 自动同步开关/间隔 + 价格覆盖态。 */
  async status(signal?: AbortSignal): Promise<ModelSyncStatusDto> {
    const { data } = await http.get<ModelSyncStatusDto>(endpoints.adminModelSyncStatus, { signal })
    return data
  },
  /** 显式触发一个同步任务(`task` ∈ `catalog|models_dev`)。 */
  async run(task: string): Promise<CatalogSyncResultDto | PriceSyncResultDto> {
    const { data } = await http.post<CatalogSyncResultDto | PriceSyncResultDto>(
      endpoints.adminModelSyncRun(task),
      {},
    )
    return data
  },
  /** WO-164 令④:目录元数据 → 平台模型(唯一匹配才写;锁行跳过;逐条报告)。 */
  async runMetadata(): Promise<ModelMetadataSyncReport> {
    const { data } = await http.post<ModelMetadataSyncReport>(
      endpoints.adminModelSyncMetadata,
      {},
    )
    return data
  },
}
