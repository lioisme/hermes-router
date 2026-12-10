/**
 * STACK_V1 SD-01:`usageAdminApi` —— 资源域模块(自门面 `adminApi` 拆出,SD-01)。方法名与旧同名方法逐字一致。
 *
 * 迁移只换对象名不改方法名:漏改的调用点由 `vue-tsc` 直接判错,
 * 无需人工比对 252 处调用面。
 */
import { http } from '../http'
import { endpoints } from '../endpoints'
import type { LogEnvelope} from '../lib/request';
import { qs, toPaged } from '../lib/request'
import type {
  CallLogDto,
  CallMatchesDto,
  UsageSummary,
  UsageSummaryEnvelope,
  Paged,
  UsageDaily,
  UsageSeries,
  UsageModelSeries,
  UsageRange,
  UsageSourcesDto,
  UsageSpeedDto,
  DebugCaptureStatus,
  DebugCaptureList,
  DebugCaptureDetail,
  DebugCleanupDto,
} from '../types'

export const usageAdminApi = {

  // ---- usage ----
  /** MOSCOVIUM_V1 D5(令①):请求撮合轨迹全量(详情抽屉懒取;归因位管理面) */
  async usageMatches(requestId: string, signal?: AbortSignal): Promise<CallMatchesDto> {
    const { data } = await http.get<CallMatchesDto>(
      endpoints.adminUsageMatches(requestId),
      { signal },
    )
    return data
  },
  /** ZENITH D9:管理端用量筛选全集(KPI/明细同界) */
  async usageLogs(filters: {
    user_id?: number | string
    username?: string
    from?: number
    to?: number
    virtual_model?: string
    status?: 'success' | 'error'
    channel_id?: number
    physical_model_id?: number
    credential_id?: number
    /** GALLIUM_V1 D5:主责域筛选(闭集校验在后端,非法 400) */
    error_source?: string
    tz_offset_minutes?: number
    /** DA-04:区间内切换点日程(缺省 = 恒定偏移 = 旧契约) */
    tz_transitions?: string
    /** ZINC_V1 D2b(令②):`consumed` | `produced` | `all` —— 方向轴(缺省全量) */
    direction?: 'consumed' | 'produced' | 'called' | 'all'
    /** WO-141 令⑫:模型档位(类型) */
    model_tier?: string
    page?: number
    page_size?: number
  }, signal?: AbortSignal): Promise<Paged<CallLogDto>> {
    const { data } = await http.get<LogEnvelope>(
      `${endpoints.adminUsageLogs}${qs({
        user_id: filters.user_id,
        username: filters.username,
        from: filters.from,
        to: filters.to,
        virtual_model: filters.virtual_model,
        status: filters.status,
        channel_id: filters.channel_id,
        physical_model_id: filters.physical_model_id,
        credential_id: filters.credential_id,
        error_source: filters.error_source,
        tz_offset_minutes: filters.tz_offset_minutes,
        tz_transitions: filters.tz_transitions,
        direction: filters.direction,
        model_tier: filters.model_tier,
        page: filters.page,
        page_size: filters.page_size,
      })}`,
      { signal },
    )
    return toPaged(data)
  },
  /** ZENITH D9:KPI 汇总与明细同界(全套维度筛选下推;INDIUM D10 起与 grouped 共用此形)。
   *  WO-151(业主令②):direction 闭集扩 `all`;all(含缺省)= 三向 + total 信封。 */
  async usageSummary(filters: UsageSummaryFilters & { direction?: 'consumed' | 'produced' | 'called' | 'all' } = {}, signal?: AbortSignal): Promise<UsageSummary | UsageSummaryEnvelope> {
    return this.usageSummaryRaw(filters, signal)
  },


  /** PLATINUM_V2 D6:速度 / 首字中位数(UNBIOCTIUM 批5 令⑧:统计口径随筛选器 ——
   *  user/username/model/channel/from/to 与 summary 同名同义;窗口缺省仍近 7 天)。 */
  async usageSpeed(
    filters: {
      user_id?: number | string
      username?: string
      virtual_model?: string
      channel_id?: number
      from?: number
      to?: number
      tz_offset_minutes?: number
      tz_transitions?: string
    } = {},
    signal?: AbortSignal,
  ): Promise<UsageSpeedDto> {
    const { data } = await http.get<UsageSpeedDto>(
      `${endpoints.adminUsageSpeed}${qs({
        user_id: filters.user_id,
        username: filters.username,
        virtual_model: filters.virtual_model,
        channel_id: filters.channel_id,
        from: filters.from,
        to: filters.to,
        tz_offset_minutes: filters.tz_offset_minutes,
        tz_transitions: filters.tz_transitions,
      })}`,
      { signal },
    )
    return data
  },

  async usageSummaryRaw(filters: {
    /** APEX_V1 D2:users.id 为 UUIDv7 文本(后端 Option<String>);number 兼容旧调用点 */
    user_id?: number | string
    username?: string
    from?: number
    to?: number
    virtual_model?: string
    status?: 'success' | 'error'
    channel_id?: number
    physical_model_id?: number
    credential_id?: number
    tz_offset_minutes?: number
    tz_transitions?: string
    /** WO-151(业主令②):闭集含 all(三向 + total 信封;缺省 all)。 */
    direction?: 'consumed' | 'produced' | 'called' | 'all'
    /** WO-141 令⑫:模型档位(类型) */
    model_tier?: string
  } = {}, signal?: AbortSignal): Promise<UsageSummary | UsageSummaryEnvelope> {
    const { data } = await http.get<UsageSummary | UsageSummaryEnvelope>(`${endpoints.adminUsageSummary}${qs({
      user_id: filters.user_id,
      username: filters.username,
      from: filters.from,
      to: filters.to,
      virtual_model: filters.virtual_model,
      status: filters.status,
      channel_id: filters.channel_id,
      physical_model_id: filters.physical_model_id,
      credential_id: filters.credential_id,
      tz_offset_minutes: filters.tz_offset_minutes,
      tz_transitions: filters.tz_transitions,
      // WO-151(业主令②):缺省 all(统计所有调用;旧的强制 consumed 会压过后端新缺省)。
      direction: filters.direction ?? 'all',
      model_tier: filters.model_tier,
    })}`, { signal })
    return data
  },
  /** APEX_V1 D4:管理端时序新形态(区间+粒度+全套筛选;兼容 days 旧形态另备) */
  async usageTimeseriesRange(opts: {
    granularity: 'day' | 'hour'
    from?: number
    to?: number
    tzOffsetMinutes?: number
    tzTransitions?: string
    userId?: number | string
    channelId?: number
    physicalModelId?: number
    credentialId?: number
    username?: string
    virtualModel?: string
    status?: 'success' | 'error'
    direction?: 'consumed' | 'produced' | 'called' | 'all'
    /** WO-141 令⑨:趋势分组维(model = 桶×模型两维) */
    groupBy?: 'model'
    /** WO-141 令⑫:模型档位(类型) */
    modelTier?: string
    signal?: AbortSignal
  }): Promise<UsageSeries | UsageModelSeries> {
    const { data } = await http.get<UsageSeries | UsageModelSeries>(
      `${endpoints.adminUsageTimeseries}${qs({
        granularity: opts.granularity,
        from: opts.from,
        to: opts.to,
        tz_offset_minutes: opts.tzOffsetMinutes,
        tz_transitions: opts.tzTransitions,
        user_id: opts.userId,
        channel_id: opts.channelId,
        physical_model_id: opts.physicalModelId,
        credential_id: opts.credentialId,
        username: opts.username,
        virtual_model: opts.virtualModel,
        status: opts.status,
        direction: opts.direction,
        group_by: opts.groupBy,
        model_tier: opts.modelTier,
      })}`,
      { signal: opts.signal },
    )
    return data
  },
  /** 日粒度用量明细(PORTAL_V1 §8.6;user_id 缺省=全局;ZENITH D9 全套筛选下推) */
  async usageDaily(range: UsageRange & {
    user_id?: number | string
    username?: string
    virtual_model?: string
    status?: 'success' | 'error'
    channel_id?: number
    physical_model_id?: number
    credential_id?: number
    direction?: 'consumed' | 'produced' | 'called' | 'all'
    /** WO-141 令⑫:模型档位(类型) */
    model_tier?: string
  }, signal?: AbortSignal): Promise<UsageDaily> {
    const { data } = await http.get<UsageDaily>(
      `${endpoints.adminUsageDaily}${qs({
        user_id: range.user_id,
        username: range.username,
        virtual_model: range.virtual_model,
        status: range.status,
        from: range.from,
        to: range.to,
        tz_offset_minutes: range.tz_offset_minutes,
        tz_transitions: range.tz_transitions,
        channel_id: range.channel_id,
        physical_model_id: range.physical_model_id,
        credential_id: range.credential_id,
        direction: range.direction,
        model_tier: range.model_tier,
      })}`,
      { signal },
    )
    return data
  },
  /** GALLIUM_V1 D6:失败分诊聚合(六值恒六行 + unattributed + protection_rejected;
   *  筛选族与明细同源,error_source 维由后端强制清零 —— 分诊本身按源拆分) */
  async usageSources(filters: {
    user_id?: number | string
    username?: string
    from?: number
    to?: number
    virtual_model?: string
    status?: 'success' | 'error'
    channel_id?: number
    physical_model_id?: number
    credential_id?: number
    tz_offset_minutes?: number
    tz_transitions?: string
    /** WO-141 令⑫:模型档位(类型) */
    model_tier?: string
  } = {}, signal?: AbortSignal): Promise<UsageSourcesDto> {
    const { data } = await http.get<UsageSourcesDto>(`${endpoints.adminUsageSources}${qs({
      user_id: filters.user_id,
      username: filters.username,
      from: filters.from,
      to: filters.to,
      virtual_model: filters.virtual_model,
      status: filters.status,
      channel_id: filters.channel_id,
      physical_model_id: filters.physical_model_id,
      credential_id: filters.credential_id,
      tz_offset_minutes: filters.tz_offset_minutes,
      tz_transitions: filters.tz_transitions,
      model_tier: filters.model_tier,
    })}`, { signal })
    return data
  },
  /** WO-164 令③:调试模式状态(设置 + 已存用量) */
  async debugStatus(signal?: AbortSignal): Promise<DebugCaptureStatus> {
    const { data } = await http.get<DebugCaptureStatus>(endpoints.adminDebugStatus, { signal })
    return data
  },
  /** WO-164 令③:调试模式设置(四键;写后快照热换,无需重启) */
  async debugSettings(body: {
    enabled?: boolean
    limit?: number
    body_max_kb?: number
    total_mb?: number
  }): Promise<DebugCaptureStatus> {
    const { data } = await http.patch<DebugCaptureStatus>(endpoints.adminDebugSettings, body)
    return data
  },
  /** WO-164 令③:已存报文列表(仅元数据) */
  async debugCaptures(
    opts: { limit?: number, before_id?: number } = {},
    signal?: AbortSignal,
  ): Promise<DebugCaptureList> {
    const { data } = await http.get<DebugCaptureList>(
      `${endpoints.adminDebugCaptures}${qs({ limit: opts.limit ?? 50, before_id: opts.before_id })}`,
      { signal },
    )
    return data
  },
  /** WO-164 令③:单条报文原文(管理员;请求/响应头体) */
  async debugCapture(requestId: string, signal?: AbortSignal): Promise<DebugCaptureDetail> {
    const { data } = await http.get<DebugCaptureDetail>(
      endpoints.adminDebugCapture(requestId),
      { signal },
    )
    return data
  },
  /** WO-164 令③:清空全部报文 */
  async debugCleanup(): Promise<DebugCleanupDto> {
    const { data } = await http.post<DebugCleanupDto>(endpoints.adminDebugCleanup)
    return data
  },
}

/** ZENITH D9 的 summary 筛选集(与 usageSummary 逐键一致;INDIUM D10 起命名复用) */
export type UsageSummaryFilters = {
  user_id?: number | string
  username?: string
  from?: number
  to?: number
  virtual_model?: string
  status?: 'success' | 'error'
  channel_id?: number
  physical_model_id?: number
  credential_id?: number
  tz_offset_minutes?: number
  tz_transitions?: string
  direction?: 'consumed' | 'produced' | 'called' | 'all'
  /** WO-141 令⑫:模型档位(类型) */
  model_tier?: string
}

/** INDIUM_V1 D10:分组维闭集(= 后端 `GroupDim`;轨道声明在后端单源)。
 *  FERRUM_V1 D3:`vendor` 维随 vendors 名表退役(后端 parse = None)。 */
export type DistributionDim =
  | 'channel'
  | 'physical_model'
  | 'credential'
  | 'api_key'
  | 'model'
  | 'user'
  | 'client'
  | 'endpoint'
  | 'stream'
  | 'error_code'
