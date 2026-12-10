/**
 * 令②(第一百一十九次):公告通知资源域。
 *
 * 两套面:
 *  * 用户面 `/api/v1/announcements*` —— 列表(含未读数)/浏览(首次展示)/已读/全部已读;
 *  * 管理面 `/api/v1/admin/announcements*` —— CRUD + 发布/撤回 + 浏览与已读统计。
 */
import { http } from '../http'
import type {
  AnnouncementDto,
  AnnouncementEnvelope,
  AnnouncementsEnvelope,
  AnnouncementReadAllDto,
  AnnouncementStatsDto,
  AnnouncementUpsertBody,
  BatchResult,
} from '../types'

export const announcementsApi = {
  async listMine(): Promise<AnnouncementsEnvelope> {
    const { data } = await http.get<AnnouncementsEnvelope>('/api/v1/announcements')
    return data
  },
  async markViewed(id: string): Promise<void> {
    await http.post(`/api/v1/announcements/${id}/view`)
  },
  async markRead(id: string): Promise<void> {
    await http.post(`/api/v1/announcements/${id}/read`)
  },
  async readAll(): Promise<AnnouncementReadAllDto> {
    const { data } = await http.post<AnnouncementReadAllDto>('/api/v1/announcements/read-all')
    return data
  },
  async listAdmin(): Promise<AnnouncementsEnvelope> {
    const { data } = await http.get<AnnouncementsEnvelope>('/api/v1/admin/announcements')
    return data
  },
  async create(body: AnnouncementUpsertBody): Promise<AnnouncementDto> {
    const { data } = await http.post<AnnouncementEnvelope>('/api/v1/admin/announcements', body)
    return data.announcement
  },
  async update(id: string, body: AnnouncementUpsertBody): Promise<AnnouncementDto> {
    const { data } = await http.patch<AnnouncementEnvelope>(`/api/v1/admin/announcements/${id}`, body)
    return data.announcement
  },
  async publish(id: string): Promise<AnnouncementDto> {
    const { data } = await http.post<AnnouncementEnvelope>(`/api/v1/admin/announcements/${id}/publish`)
    return data.announcement
  },
  async withdraw(id: string): Promise<AnnouncementDto> {
    const { data } = await http.post<AnnouncementEnvelope>(`/api/v1/admin/announcements/${id}/withdraw`)
    return data.announcement
  },
  async remove(id: string): Promise<void> {
    await http.delete(`/api/v1/admin/announcements/${id}`)
  },
  /** 原生批量删除(uid 文本;部分成功契约)。 */
  async batchRemove(ids: string[]): Promise<BatchResult> {
    const { data } = await http.post<BatchResult>('/api/v1/admin/announcements/batch', { ids, op: 'delete' })
    return data
  },
  async stats(id: string): Promise<AnnouncementStatsDto> {
    const { data } = await http.get<AnnouncementStatsDto>(`/api/v1/admin/announcements/${id}/stats`)
    return data
  },
}