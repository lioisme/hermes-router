/**
 * 公共模型标签库:平台模型只存标签名,候选集/颜色/顺序/启停的唯一来源。
 * 管理面 CRUD + 公共目录筛选候选集(与 `/v1/catalog/models` 同吃 models_public 闸)。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type { ModelTagDto, ModelTagEnvelope, ModelTagList } from '../types'

export const modelTagsApi = {
  async list(signal?: AbortSignal): Promise<ModelTagDto[]> {
    const { data } = await http.get<ModelTagList>(endpoints.adminModelTags, { signal })
    return data.model_tags
  },
  async create(body: {
    name: string
    color?: string
    sort_order?: number
    is_active?: boolean
  }): Promise<ModelTagDto> {
    const { data } = await http.post<ModelTagEnvelope>(endpoints.adminModelTags, body)
    return data.model_tag
  },
  async update(id: number, body: {
    color?: string
    sort_order?: number
    is_active?: boolean
  }): Promise<ModelTagDto> {
    const { data } = await http.patch<ModelTagEnvelope>(endpoints.adminModelTag(id), body)
    return data.model_tag
  },
  async remove(id: number): Promise<void> {
    await http.delete(endpoints.adminModelTag(id))
  },
  /** 公共目录筛选候选集(启用标签;匿名可达性随 models_public)。 */
  async publicList(signal?: AbortSignal): Promise<ModelTagDto[]> {
    const { data } = await http.get<ModelTagList>(endpoints.publicCatalogTags, { signal })
    return data.model_tags
  },
}
