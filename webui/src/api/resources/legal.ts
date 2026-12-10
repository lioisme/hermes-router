/**
 * WO-164 令⑦:法务页(隐私政策/服务条款)API。
 *
 * 公开面只读启用页;管理面读写启用开关 + 五语内容映射(缺失语言回落中文)。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { qs } from '../lib/request'
import type { LegalAdminState, LegalKind, LegalPublicDto } from '../types'

export const legalApi = {
  /** 公开只读(默认停用 ⇒ 404 `legal_not_enabled`;`lang` 缺失/未知回落 zh) */
  async publicLegal(kind: LegalKind, lang: string, signal?: AbortSignal): Promise<LegalPublicDto> {
    const { data } = await http.get<LegalPublicDto>(
      `${endpoints.publicLegal(kind)}${qs({ lang })}`,
      { signal },
    )
    return data
  },
  /** 管理面读数(两页启用态 + 五语内容映射) */
  async adminLegal(signal?: AbortSignal): Promise<LegalAdminState> {
    const { data } = await http.get<LegalAdminState>(endpoints.adminLegal, { signal })
    return data
  },
  /** 管理面写入(启用时要求 zh 内容非空;非法语言/超长 400) */
  async updateLegal(body: {
    privacy_enabled?: boolean
    terms_enabled?: boolean
    privacy_content?: Record<string, string>
    terms_content?: Record<string, string>
  }): Promise<LegalAdminState> {
    const { data } = await http.patch<LegalAdminState>(endpoints.adminLegal, body)
    return data
  },
}
