/**
 * STACK_V1 SD-01:`maintenanceApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type {
  RestoreDto,
  BackupFileDto,
  SecretRotationDto,
  ArchiveStatusDto,
  ArchiveRunNowDto,
  ArchiveRunsDto,
  ArchiveFileDto,
} from '../types'

export const maintenanceApi = {

  // ── PINNACLE_V1 D6·F11:备份/恢复门面(卡内直 http 旁路收编;文件名随头)──
  // STACK_V1 SD-04:两请求必须 `timeout: 0` —— 实例缺省 30s,而备份是 ≤512MB 字节流往返
  // (TRUNCATE checkpoint + VACUUM INTO),大库在 30s 处**必断**;上限的权威位是服务端
  // `body_limit_mb_*`,前端不另立第二份数字。
  /** 在线一致性快照(.db 字节流;文件名随 Content-Disposition) */
  async backup(): Promise<BackupFileDto> {
    const resp = await http.post<Blob>(endpoints.adminBackup, null, { responseType: 'blob', timeout: 0 })
    const cd = (resp.headers['content-disposition'] as string | undefined) ?? ''
    const m = /filename="([^"]+)"/.exec(cd)
    return { blob: resp.data, filename: m?.[1] ?? null }
  },
  /** 上传 .db → 服务端校验 → 暂存 pending(重启生效) */
  async restore(file: File): Promise<RestoreDto> {
    const { data } = await http.post<RestoreDto>(
      endpoints.adminRestore,
      file,
      { headers: { 'Content-Type': 'application/octet-stream' }, timeout: 0 },
    )
    return data
  },

  // ── T13:归档状态(每表阈值/热行数/水位/最近清单)──
  async archiveStatus(): Promise<ArchiveStatusDto> {
    const { data } = await http.get<ArchiveStatusDto>(endpoints.adminArchive)
    return data
  },
  /** T13:立即触发一趟有界归档(不等待小时闸;逐表结果) */
  async runArchive(): Promise<ArchiveRunNowDto> {
    const { data } = await http.post<ArchiveRunNowDto>(endpoints.adminArchiveRun, null)
    return data
  },
  /** T7:归档文件清单(分页 + 表/状态筛选) */
  async archiveRuns(
    params: { page: number, page_size: number, table?: string, status?: string },
    signal?: AbortSignal,
  ): Promise<ArchiveRunsDto> {
    const { data } = await http.get<ArchiveRunsDto>(endpoints.adminArchiveRuns, { params, signal })
    return data
  },
  /** T7:单文件下载(blob + 随头文件名;part=companion 取 call_matches 伴生文件) */
  async archiveDownload(id: number, part?: 'companion'): Promise<ArchiveFileDto> {
    const resp = await http.get<Blob>(endpoints.adminArchiveRunDownload(id), {
      params: part ? { part } : undefined,
      responseType: 'blob',
      timeout: 0,
    })
    const cd = (resp.headers['content-disposition'] as string | undefined) ?? ''
    const m = /filename="([^"]+)"/.exec(cd)
    return { blob: resp.data, filename: m?.[1] ?? null }
  },
  /** T7:批量删除归档文件 + 行(op 固定 delete;逐项结果) */
  async archiveBatchDelete(ids: number[]): Promise<{
    results: Array<{ id: string, ok: boolean, error?: string }>
    succeeded: number
    failed: number
  }> {
    const { data } = await http.post(endpoints.adminArchiveBatch, { ids, op: 'delete' })
    return data
  },

  // ── PINNACLE_V1 D0:主密钥轮换(仅初始管理员;四密文域事务内重密封)──
  async rotateMasterSecret(oldSecret: string, newSecret: string): Promise<SecretRotationDto> {
    const { data } = await http.post(endpoints.adminRotateSecret, { old_secret: oldSecret, new_secret: newSecret })
    return data
  },
}
