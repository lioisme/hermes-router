/**
 * 邀请域资源(VANADIUM_V1 D4 / V114):唯一形态 = 用户个人码。
 * 管理面只剩**只读关系台账**;铸码/列表/reveal/启停/删除五枚随系统码整链退役。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type { InviteRelationPageDto, MyInvitesDto } from '../types'

export const invitesApi = {
  /** 管理端只读台账(谁邀请了谁;倒序 + 服务端分页) */
  async inviteRelations(page = 1, pageSize = 20, signal?: AbortSignal): Promise<InviteRelationPageDto> {
    const { data } = await http.get<InviteRelationPageDto>(
      `${endpoints.adminInviteRelations}?page=${page}&page_size=${pageSize}`, { signal },
    )
    return data
  },
  /** 本人面:个人码惰性铸造(幂等)+ 受邀名单 */
  async myInvites(signal?: AbortSignal): Promise<MyInvitesDto> {
    const { data } = await http.get<MyInvitesDto>(endpoints.myInvites, { signal })
    return data
  },
}
