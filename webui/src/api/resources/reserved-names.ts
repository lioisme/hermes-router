/**
 * STACK_V1 SD-01:`reservedNamesApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import { toBool } from '../lib/snapshot'
import type { ReservedGroupDto, ReservedGroupsEnvelope, ReservedGroupEnvelope, ReservedGroupSeedDto, ReservedRestoreDto } from '../types'

export const reservedNamesApi = {

  // ── AURUM_V1 D6/D7:保留名群组(群组 = 管理维度,名单 = 强制维度)──
  async reservedGroups(signal?: AbortSignal): Promise<ReservedGroupDto[]> {
    const { data } = await http.get<ReservedGroupsEnvelope>(endpoints.adminReservedGroups, { signal })
    return data.groups
  },
  async createReservedGroup(name: string): Promise<ReservedGroupDto> {
    const { data } = await http.post<ReservedGroupEnvelope>(endpoints.adminReservedGroups, { name })
    return { ...data.group, is_builtin: toBool(data.group.is_builtin) }
  },
  async renameReservedGroup(id: number, name: string): Promise<ReservedGroupDto> {
    const { data } = await http.patch<ReservedGroupEnvelope>(endpoints.adminReservedGroup(id), { name })
    return { ...data.group, is_builtin: toBool(data.group.is_builtin) }
  },
  async deleteReservedGroup(id: number): Promise<void> {
    await http.delete(endpoints.adminReservedGroup(id))
  },
  /** 逐组「一键添加内置」(按组名定位目录成员,幂等补缺) */
  async seedReservedGroup(id: number): Promise<number> {
    const { data } = await http.post<ReservedGroupSeedDto>(endpoints.adminReservedGroupSeed(id))
    return data.added
  },
  /** 全局「一键恢复内置」(幂等重播目录,已删名重现) */
  async restoreReservedBuiltin(): Promise<ReservedRestoreDto> {
    const { data } = await http.post<ReservedRestoreDto>(endpoints.adminReservedGroupsRestore)
    return data
  },
  async addReservedName(name: string, groupId: number, reason?: string): Promise<void> {
    await http.post(endpoints.adminReservedNames, { name, group_id: groupId, reason })
  },
  async removeReservedName(name: string): Promise<void> {
    await http.delete(endpoints.adminReservedName(name))
  },
}
