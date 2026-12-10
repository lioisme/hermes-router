/**
 * PLATINUM_V2 D4/D10:`catalogApi` —— 模型目录元数据 / 源。
 *
 * 目录是**描述性事实**(V9′):用于管理端呈现与客户端配置,不参与推理准入。
 * 同步失败 fail-closed(库零写入);前端只触发与呈现。
 * UNBIOCTIUM_V1 批4 U4-2(业主令⑥):别名面全链删除。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { qs } from '../lib/request'
import type {
  CatalogEntryDto,
  CatalogListDto,
  CatalogSourceDto,
  CatalogSourcesEnvelope,
} from '../types'

export const catalogApi = {
  async models(page = 1, pageSize = 50, q?: string, signal?: AbortSignal): Promise<CatalogListDto> {
    const { data } = await http.get<CatalogListDto>(
      `${endpoints.adminCatalogModels}${qs({ page, page_size: pageSize, q })}`,
      { signal },
    )
    return data
  },

  async sources(signal?: AbortSignal): Promise<CatalogSourceDto[]> {
    const { data } = await http.get<CatalogSourcesEnvelope>(endpoints.adminCatalogSources, { signal })
    return data.data
  },

  async updateSource(
    kind: string,
    patch: { enabled?: boolean, priority?: number, url?: string },
  ): Promise<void> {
    await http.patch(endpoints.adminCatalogSource(kind), patch)
  },
  // UNBIOCTIUM_V1 批5 U5-1(业主令⑦):目录同步触发迁往统一同步器
  // `modelSyncApi.run('catalog')`;本资源域只留目录事实/源治理。
}

export type { CatalogEntryDto }
