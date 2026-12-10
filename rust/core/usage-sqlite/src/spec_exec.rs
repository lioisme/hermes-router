//! SQLite execution for the host usage specifications in [`crate::spec`].
//!
//! The existing extension trait keeps query call sites unchanged.

use crate::call_logs::{CallLogRow, LogRowOps, UserCallLogRow};
use crate::raw_rows::{GroupRaw, ModelRaw, PointRaw, TotalsRow};
use crate::settings::{by_model_limit, group_summary_limit};
use crate::spec::fill_metrics;
use crate::spec::{
    format_bucket, Direction, Grain, GroupDim, GroupSummary, GroupUsersRow, ModelSummary,
    OutcomeScope, SeriesCell, Track, UsagePoint, UsageSourceRow, UsageSources, UsageSpec,
    UsageSummary, IDENTITY_TEMP_TABLE,
};
use crate::{ERROR_SOURCES, PROTECTION_REJECTION_CODES};
use hermes_core_data::PageWindow;
use hermes_core_primitives::money::micros_to_usd;

/// WO-152 令①:身份维读取期映射 —— 按本 spec 的过滤集取事实原串,经识别注册表
/// 归一出「事实 → 条目键」,写入同连接 TEMP 表供分组 SQL JOIN(池连接复用 ⇒
/// 每次执行前重建,防跨请求串读;零 schema 变更)。
impl UsageSpec {
    async fn prepare_identity_map(
        &self,
        conn: &mut sqlx::SqliteConnection,
        dim: GroupDim,
    ) -> Result<(), sqlx::Error> {
        let Some((fact_expr, join_sql)) = self.identity_fact(dim) else {
            return Ok(());
        };
        let f = self.where_terminal_detail();
        let sql = format!(
            "SELECT DISTINCT {fact_expr} AS fact FROM call_logs l {join_sql} {}",
            f.where_sql()
        );
        let facts: Vec<Option<String>> =
            hermes_core_data::bind_filter(sqlx::query_scalar::<_, Option<String>>(&sql), &f)
                .fetch_all(&mut *conn)
                .await?;
        let pairs: Vec<(String, String)> = facts
            .into_iter()
            .flatten()
            .filter(|fact| !fact.is_empty())
            .map(|fact| {
                let key = match dim {
                    GroupDim::Client => crate::client_registry::classify_historical(&fact),
                    GroupDim::ModelVendor => crate::vendor_registry::classify(&fact).to_string(),
                    _ => unreachable!("identity_fact 只覆盖 Client/ModelVendor"),
                };
                (fact, key)
            })
            .collect();
        sqlx::query(&format!(
            "CREATE TEMP TABLE IF NOT EXISTS {IDENTITY_TEMP_TABLE}\
             (fact TEXT PRIMARY KEY, key TEXT NOT NULL)"
        ))
        .execute(&mut *conn)
        .await?;
        sqlx::query(&format!("DELETE FROM {IDENTITY_TEMP_TABLE}"))
            .execute(&mut *conn)
            .await?;
        for chunk in pairs.chunks(200) {
            let holders = vec!["(?, ?)"; chunk.len()].join(", ");
            let insert_sql =
                format!("INSERT OR REPLACE INTO {IDENTITY_TEMP_TABLE}(fact, key) VALUES {holders}");
            let mut q = sqlx::query(&insert_sql);
            for (fact, key) in chunk {
                q = q.bind(fact).bind(key);
            }
            q.execute(&mut *conn).await?;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
pub trait UsageSpecExec {
    /// 最早一条用量的小时桶 epoch 秒(STRATUM_V1 D2:管理端「不设日期」= 全部历史 /// 的**左界**)。空库 → `None`。V2 时间单源:SQL 只做 `MIN(hour_ts)`, /// 日历字符串在 Rust 侧派生(SQL 内禁 strftime)。 async fn
    async fn oldest_bucket_epoch(pool: &sqlx::SqlitePool) -> Result<Option<i64>, sqlx::Error>;
    /// 明细分页(新→旧)。 /// /// 排序键 = `(started_at DESC, id DESC)`(迁移 151 索引族重建后的形态, /// 索引族统一为 `(dim, record_type, started_at, id)`,反向扫描即满足该序, /// LIMIT 首页零排序短路);CU-26 keyset 游标同为 `(started_at, id)`。 /// 日期筛选列保持 `created_at`(WO-123 N-8 取证裁决:**与报表轨 rollup /// 桶源 created_at/3600 逐字同源 = 跨轨一致性设计**;筛选×排序异列的 /// TEMP B-TREE 成本被 UI 恒带的日期窗有界,无界深翻页由 N-2 页深钳制 /// 封顶 —— EXPLAIN 计划形态由 curium_reconcile 的 never_full_scan 臂钉住)。 async fn
    async fn logs(
        &self,
        pool: &sqlx::SqlitePool,
        window: PageWindow,
    ) -> Result<(Vec<CallLogRow>, i64), sqlx::Error>;
    async fn logs_tx(
        &self,
        conn: &mut sqlx::SqliteConnection,
        window: PageWindow,
    ) -> Result<(Vec<CallLogRow>, i64), sqlx::Error>;
    /// 用户域明细分页(WO-147 D-T6:瘦行投影,列裁剪见 `detail_list_sql_user`;
    /// 排序/计数/时长回填与 `logs_tx` 同律)。
    async fn logs_tx_user(
        &self,
        conn: &mut sqlx::SqliteConnection,
        window: PageWindow,
    ) -> Result<(Vec<UserCallLogRow>, i64), sqlx::Error>;
    /// WO-123 N-1/N-8 计划取证面(curium_reconcile EXPLAIN 门禁消费;非业务 API): /// 返回 (count_sql, list_sql) 当前文本,钉住「明细计数/列表永不裸扫大表」。 fn
    fn detail_plan_audit_sqls(&self) -> (String, String);
    /// `by_model` top-N 上限 = settings 键 `by_model_limit`(D6.1 单源, /// 每请求读库即时生效;越界/损坏回内置缺省 50)。 async fn
    async fn summary(&self, pool: &sqlx::SqlitePool) -> Result<UsageSummary, sqlx::Error>;
    async fn series(
        &self,
        pool: &sqlx::SqlitePool,
        grain: Grain,
    ) -> Result<Vec<UsagePoint>, sqlx::Error>;
    /// 分组上限 = settings 键 `group_summary_limit`(D6.1 单源,每请求读库 /// 即时生效;越界/损坏回内置缺省 200)。 async fn
    async fn grouped(
        &self,
        pool: &sqlx::SqlitePool,
        dim: GroupDim,
    ) -> Result<Vec<GroupSummary>, sqlx::Error>;
    /// MOLYBDENUM_V1 D15(V-MB3):分组 × **日桶**两维聚合(公开 series 单源)。 /// /// 桶索引 = 偏移后**民用日**序数(`(ts + off*60)/86400`,与 [`Self::series`] /// 的 Day 轨逐字同式)⇒ 周/月归并只需在**日序数**上做整数算术(调用方),无需 /// 重解时区、天然跨夏令时正确。度量收窄为 calls/total_tokens(公开面最小披露面)。 /// MOLYBDENUM_V1 D15(V-MB3):分组 × **桶**两维聚合(公开 series 单源)。 /// /// YTTRIUM_V1 D3:桶序数 = `bucket_div` 粒度 —— `3600` = 小时序数、 /// `hermes_core_primitives::time::DAY_SECS` = 偏移后**民用日**序数(与 [`Self::series`] 的 Day 轨逐字同式)。 /// 日桶上做周/月归并只需整数算术(调用方),无需重解时区、天然跨夏令时正确; /// hour 桶由调用方直出(公开榜「今天/24h」档)。度量收窄为 calls/total_tokens /// (公开面最小披露面)。 async fn
    async fn grouped_series(
        &self,
        pool: &sqlx::SqlitePool,
        dim: GroupDim,
        bucket_div: i64,
    ) -> Result<Vec<SeriesCell>, sqlx::Error>;
    /// UNBIHEXIUM_V1 D4(业主令⑤):窗口级**去重使用人数**分组(公开榜 /// `metric=users` 的名次与 share 分母单源)。 /// /// 语义纪律:人数是**去重**计数,不可跨桶求和 —— 榜行/占比的分母必须吃本 /// 窗口查询(一次 `COUNT(DISTINCT user_id) GROUP BY 组键`),禁由桶级 /// [`SeriesCell::users`] 求和派生(跨桶重复计人)。两轨同构:rollup 轨 /// `''` 哨兵不计;明细轨 `user_id` 恒实值。`calls`/`total_tokens` 随行 /// 并出(呈现面 tooltip 两枚原值恒在,V223 口径属事实)。 async fn
    async fn grouped_users_window(
        &self,
        pool: &sqlx::SqlitePool,
        dim: GroupDim,
    ) -> Result<Vec<GroupUsersRow>, sqlx::Error>;
    /// 按主责域分诊失败行(明细轨 `COUNT GROUP BY error_source`;V4 唯一门面)。 /// /// **不**给 rollup 加 per-source 维/度量(ADR-G3:分组扇出与 V5 全量重算的 /// 成本高于明细轨 COUNT;分诊卡低频刷新,现量级明细扫描 ~75ms 可承受)。 /// 筛选维度与本 spec 一致,**但 `error_source` 维强制清零** —— 分诊本身就是 /// 按源拆分,预筛它 = 六行塌一行(防「筛了但没筛」的报表,同 with_error_source /// 的 builder 纪律反向)。 async fn
    async fn sources(&self, pool: &sqlx::SqlitePool) -> Result<UsageSources, sqlx::Error>;
    /// 生产方向汇总(FERRUM_V1 D8;`call_logs.producer_user_id` 明细轨聚合)。 /// /// 语义铁律:本向的 `cost` = **生产收入**(`producer_cost_micros` 合计, /// 生产者实得),不是消费侧应付 —— 「消费看支出、生产看收入」一名一值。 /// 比率/分母口径与报表轨同律(成功 1;分母 = calls − client_error − /// protection_rejected − billing_error,失败行按同一状态列计)。 async fn
    async fn summary_directional_detail(
        &self,
        pool: &sqlx::SqlitePool,
    ) -> Result<UsageSummary, sqlx::Error>;
    /// ASTATINE_V1 D8：方向序列的明细轨聚合（管理域 consumed/produced、用户域 produced）。 /// /// rollup 按**消费行**聚合，没有生产记录维 ⇒ 生产应收趋势无法从 rollup 推出。 /// 本方法用与 `where_detail` 同一谓词集，一次性 GROUP BY 出桶， /// 成本列 = 定价应结额(`quote_micros`;生产 = 应收)。 async fn
    async fn series_directional_detail(
        &self,
        pool: &sqlx::SqlitePool,
        grain: Grain,
    ) -> Result<Vec<UsagePoint>, sqlx::Error>;
}

/// 识别维轨的分诊读数(WO-153 令①):六值闭集 + 未归因从 `dim='error_source'`
/// 一次读出;保护拒绝/上游计费两枚从主 rollup 度量列直取(同一次状态判定)。
async fn sources_from_dim(
    spec: &UsageSpec,
    pool: &sqlx::SqlitePool,
) -> Result<UsageSources, sqlx::Error> {
    // WO-154 令①:分诊读面与聚合读面同尺 —— 缺省 `all` 只计调用侧事实。
    // 旧形直接用 `spec.where_dim` ⇒ dim 轨计入 production 失败行,而一旦带筛选
    // 回落明细轨又是 `consumption ∪ own` = 同端点按筛选切换基座(U1-06)。
    let spec = &spec.clone().call_side_if_all();
    // 六值 + 未归因:失败行才落非空 dim_key(成功行 = 空串)
    let f = spec.where_dim("error_source");
    let dtable = spec.dim_table();
    let rows: Vec<(String, i64)> = hermes_core_data::bind_filter(
        sqlx::query_as(&format!(
            "SELECT d.dim_key, COALESCE(SUM(d.calls),0) FROM {dtable} d{} \
                 GROUP BY d.dim_key",
            f.where_sql()
        )),
        &f,
    )
    .fetch_all(pool)
    .await?;
    let mut by_source = std::collections::HashMap::new();
    let mut unattributed = 0i64;
    for (key, calls) in rows {
        if key == "unattributed" {
            unattributed += calls;
        } else if !key.is_empty() {
            *by_source.entry(key).or_insert(0i64) += calls;
        }
    }
    let sources = ERROR_SOURCES
        .into_iter()
        .map(|source| UsageSourceRow {
            source,
            calls: by_source.remove(source).unwrap_or(0),
        })
        .collect();
    // 保护拒绝 / 上游计费:主 rollup 度量列(与写侧判定同一次状态计算)
    let mut rs = spec.clone().call_side_if_all();
    rs = rs.with_error_source(None);
    let rf = rs.where_rollup();
    let rtable = rs.rollup_table();
    let (protection_rejected, provider_billing): (i64, i64) = hermes_core_data::bind_filter(
        sqlx::query_as(&format!(
            "SELECT COALESCE(SUM(r.protection_rejected_calls),0), \
                        COALESCE(SUM(r.billing_error_calls),0) \
                 FROM {rtable} r{}",
            rf.where_sql()
        )),
        &rf,
    )
    .fetch_one(pool)
    .await?;
    Ok(UsageSources {
        sources,
        unattributed,
        protection_rejected,
        provider_billing,
    })
}

/// 明细分页泛型内核(WO-147 D-T6):计数 + 键集分页 + 行终态化单源;
/// 管理面(全列 `CallLogRow`)与用户面(瘦行 `UserCallLogRow`)仅投影不同。
async fn logs_page<R>(
    spec: &UsageSpec,
    conn: &mut sqlx::SqliteConnection,
    window: PageWindow,
    user_scope: bool,
) -> Result<(Vec<R>, i64), sqlx::Error>
where
    R: for<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow> + LogRowOps + Send + Unpin,
{
    let (count_sql, count_filter, _) = spec.count_source();
    let f = spec.where_detail();
    let list_sql = if user_scope {
        spec.detail_list_sql_user()
    } else {
        spec.detail_list_sql()
    };
    let total =
        hermes_core_data::bind_filter(sqlx::query_scalar::<_, i64>(&count_sql), &count_filter)
            .fetch_one(&mut *conn)
            .await?;
    let paged_sql = format!("{list_sql} LIMIT ? OFFSET ?");
    let mut items = hermes_core_data::bind_filter(sqlx::query_as::<_, R>(&paged_sql), &f)
        .bind(window.limit)
        .bind(window.offset)
        .fetch_all(&mut *conn)
        .await?;
    let now = hermes_core_primitives::time::now_epoch();
    for row in &mut items {
        row.finish_page_row(now);
    }
    Ok((items, total))
}

#[async_trait::async_trait]
impl UsageSpecExec for UsageSpec {
    /// 最早一条用量的小时桶 epoch 秒(STRATUM_V1 D2:管理端「不设日期」= 全部历史
    /// 的**左界**)。空库 → `None`。V2 时间单源:SQL 只做 `MIN(hour_ts)`,
    /// 日历字符串在 Rust 侧派生(SQL 内禁 strftime)。
    async fn oldest_bucket_epoch(pool: &sqlx::SqlitePool) -> Result<Option<i64>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT MIN(k) FROM (SELECT MIN(hour_ts) AS k FROM usage_call_rollup_hourly \
              UNION ALL SELECT MIN(hour_ts) FROM usage_rollup_hourly)",
        )
        .fetch_one(pool)
        .await
    }

    /// 明细分页(新→旧)。
    ///
    /// 排序键 = `(started_at DESC, id DESC)`(迁移 151 索引族重建后的形态,
    /// 索引族统一为 `(dim, record_type, started_at, id)`,反向扫描即满足该序,
    /// LIMIT 首页零排序短路);CU-26 keyset 游标同为 `(started_at, id)`。
    /// 日期筛选列保持 `created_at`(WO-123 N-8 取证裁决:**与报表轨 rollup
    /// 桶源 created_at/3600 逐字同源 = 跨轨一致性设计**;筛选×排序异列的
    /// TEMP B-TREE 成本被 UI 恒带的日期窗有界,无界深翻页由 N-2 页深钳制
    /// 封顶 —— EXPLAIN 计划形态由 curium_reconcile 的 never_full_scan 臂钉住)。
    async fn logs(
        &self,
        pool: &sqlx::SqlitePool,
        window: PageWindow,
    ) -> Result<(Vec<CallLogRow>, i64), sqlx::Error> {
        let mut tx = pool.begin().await?;
        let rows = self.logs_tx(&mut tx, window).await?;
        tx.commit().await?;
        Ok(rows)
    }

    async fn logs_tx(
        &self,
        conn: &mut sqlx::SqliteConnection,
        window: PageWindow,
    ) -> Result<(Vec<CallLogRow>, i64), sqlx::Error> {
        logs_page::<CallLogRow>(self, conn, window, false).await
    }

    async fn logs_tx_user(
        &self,
        conn: &mut sqlx::SqliteConnection,
        window: PageWindow,
    ) -> Result<(Vec<UserCallLogRow>, i64), sqlx::Error> {
        logs_page::<UserCallLogRow>(self, conn, window, true).await
    }

    /// WO-123 N-1/N-8 计划取证面(curium_reconcile EXPLAIN 门禁消费;非业务 API):
    /// 返回 (count_sql, list_sql) 当前文本,钉住「明细计数/列表永不裸扫大表」。
    fn detail_plan_audit_sqls(&self) -> (String, String) {
        (self.count_source().0, self.detail_list_sql())
    }

    /// `by_model` top-N 上限 = settings 键 `by_model_limit`(D6.1 单源,
    /// 每请求读库即时生效;越界/损坏回内置缺省 50)。
    async fn summary(&self, pool: &sqlx::SqlitePool) -> Result<UsageSummary, sqlx::Error> {
        // WO-151(业主令②):all 聚合 = 调用侧全量(消费 + own;见 call_side_if_all)。
        if self.direction() == Direction::All && !self.is_call_side() {
            return self.clone().call_side_if_all().summary(pool).await;
        }
        // WO-153 令①:预聚合表承载三型 + 方向谓词单点(`where_rollup`)⇒ 生产/调用/
        // 调用侧全量**一律走报表轨**,不再回落明细轨逐行扫描(请求内实时计算 = 攻击面)。
        // 等价性由 `tracks_agree_on_same_filter` / `produced_and_consumed_success_metrics_agree`
        // 的跨轨逐字段比对钉住(改载体不改口径)。
        let by_model_limit = by_model_limit(pool).await?;
        let f = self.where_rollup();
        let table = self.rollup_table();
        let off = self.tz().offset_sql("r.hour_ts");
        // CADMIUM_V1 R7:总量与比率一律吃 `AGG_METRICS` 单源(此前此处手抄一份
        // 同型表达式 ⇒ 成功率分母改一次要改两处,两处一旦不同源就是两名两值)。
        let totals_sql = format!(
            "SELECT {}, COUNT(DISTINCT (r.hour_ts + {off} * 60) / 86400) AS active_days \
             FROM {table} r LEFT JOIN users u ON u.id = r.user_id{}",
            fill_metrics("r"),
            f.where_sql()
        );
        let q = hermes_core_data::bind_filter(sqlx::query_as::<_, TotalsRow>(&totals_sql), &f);
        let t = q.fetch_one(pool).await?;

        // WO-141 令⑥⑦⑧:峰值 Token / 活跃人数 / 峰值活跃人数 —— 与 active_days
        // 同款**本地日桶**(tz offset 同源);人数纪律 = 窗口值 COUNT(DISTINCT)、
        // 峰值 = 逐桶 COUNT(DISTINCT) 的 MAX,禁跨桶求和(重复计人)。
        let peak_tokens = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COALESCE(MAX(bt),0) FROM (SELECT SUM(r.total_tokens) AS bt \
                 FROM {table} r LEFT JOIN users u ON u.id = r.user_id{} \
                 GROUP BY (r.hour_ts + {off} * 60) / 86400)",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let peak_requests = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COALESCE(MAX(dc),0) FROM (SELECT SUM(r.calls) AS dc \
                 FROM {table} r LEFT JOIN users u ON u.id = r.user_id{} \
                 GROUP BY (r.hour_ts + {off} * 60) / 86400)",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let active_users = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COUNT(DISTINCT CASE WHEN r.user_id = '' THEN NULL ELSE r.user_id END) \
                 FROM {table} r LEFT JOIN users u ON u.id = r.user_id{}",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let peak_active_users = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COALESCE(MAX(uc),0) FROM (SELECT COUNT(DISTINCT CASE WHEN r.user_id = '' THEN NULL ELSE r.user_id END) AS uc \
                 FROM {table} r LEFT JOIN users u ON u.id = r.user_id{} \
                 GROUP BY (r.hour_ts + {off} * 60) / 86400)",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;

        // by_model(报表轨;vm 归因非空组,0 = 未归因/已删不入)
        let mut fm = self.where_rollup();
        fm.cond("r.virtual_model_id <> 0", None);
        let by_model_sql = format!(
            "SELECT r.virtual_model_id, vm.name AS model, {} \
             FROM {table} r \
             JOIN virtual_models vm ON vm.id = r.virtual_model_id \
             LEFT JOIN users u ON u.id = r.user_id{} \
             GROUP BY r.virtual_model_id ORDER BY cost_micros DESC LIMIT ?",
            fill_metrics("r"),
            fm.where_sql()
        );
        let by_model_q =
            hermes_core_data::bind_filter(sqlx::query_as::<_, ModelRaw>(&by_model_sql), &fm)
                .bind(by_model_limit);
        let by_model = by_model_q
            .fetch_all(pool)
            .await?
            .into_iter()
            .map(ModelRaw::finish)
            .collect();

        Ok(UsageSummary {
            calls: t.calls,
            prompt_tokens: t.prompt_tokens,
            completion_tokens: t.completion_tokens,
            total_tokens: t.total_tokens,
            cached_tokens: t.cached_tokens,
            success_count: t.success_count,
            error_count: t.error_count,
            // GALLIUM_V1 D2:client_failure_count ≡ client_error_calls(rollup
            // 同列;显式字段让「可推导」变「明示」,用户面责任分解的契约源)
            client_failure_count: t.client_error_calls,
            // UNTRITRIUM 批4:扣除量并列可见(单源自产列直映射)
            protection_rejected_calls: t.protection_rejected_calls,
            billing_error_calls: t.billing_error_calls,
            // V154:派生比率在报表轨序列化边界单点(分母含 cached;0 分母 = 0.0)
            cache_hit_rate: if t.prompt_tokens > 0 {
                t.cached_tokens as f64 / t.prompt_tokens as f64
            } else {
                0.0
            },
            success_rate: t.success_rate,
            active_days: t.active_days,
            peak_requests,
            peak_tokens,
            active_users,
            peak_active_users,
            cost: micros_to_usd(t.cost_micros),
            // WO-149 T4(业主令③):真实流量字节(Σ 直映射)
            upstream_bytes: t.upstream_bytes,
            downstream_bytes: t.downstream_bytes,
            by_model,
        })
    }

    async fn series(
        &self,
        pool: &sqlx::SqlitePool,
        grain: Grain,
    ) -> Result<Vec<UsagePoint>, sqlx::Error> {
        // WO-151(业主令②):all 聚合 = 调用侧全量(消费 + own;见 call_side_if_all)。
        if self.direction() == Direction::All && !self.is_call_side() {
            return self.clone().call_side_if_all().series(pool, grain).await;
        }
        // FLEROVIUM D4:生产向走明细轨;消费吃 rollup(仅消费行)。
        // WO-153 令①:三型入预聚合 + 方向谓词单点 ⇒ 序列一律报表轨(明细轨只留
        // `usage/logs` 明细列表与显式下钻)。
        let f = self.where_rollup();
        let table = self.rollup_table();
        let off = self.tz().offset_sql("r.hour_ts");
        let bucket_expr = match grain {
            Grain::Day => format!("(r.hour_ts + {off} * 60) / 86400"),
            Grain::Hour => format!("(r.hour_ts + {off} * 60) / 3600"),
        };
        let sql = format!(
            "SELECT {bucket_expr} AS bucket_idx, {} \
             FROM {table} r LEFT JOIN users u ON u.id = r.user_id{} \
             GROUP BY bucket_idx ORDER BY bucket_idx",
            fill_metrics("r"),
            f.where_sql()
        );
        let q = hermes_core_data::bind_filter(sqlx::query_as::<_, PointRaw>(&sql), &f);
        let rows = q.fetch_all(pool).await?;
        Ok(rows
            .into_iter()
            .map(|p| UsagePoint {
                bucket: format_bucket(p.bucket_idx, grain, self.tz()),
                calls: p.calls,
                prompt_tokens: p.prompt_tokens,
                completion_tokens: p.completion_tokens,
                total_tokens: p.total_tokens,
                cached_tokens: p.cached_tokens,
                success_count: p.success_count,
                error_count: p.error_count,
                client_failure_count: p.client_error_calls,
                // UNTRITRIUM 批4:扣除量并列可见(单源自产列直映射)
                protection_rejected_calls: p.protection_rejected_calls,
                billing_error_calls: p.billing_error_calls,
                cache_hit_rate: if p.prompt_tokens > 0 {
                    p.cached_tokens as f64 / p.prompt_tokens as f64
                } else {
                    0.0
                },
                success_rate: p.success_rate,
                cost: micros_to_usd(p.cost_micros),
            })
            .collect())
    }

    /// 分组上限 = settings 键 `group_summary_limit`(D6.1 单源,每请求读库
    /// 即时生效;越界/损坏回内置缺省 200)。
    async fn grouped(
        &self,
        pool: &sqlx::SqlitePool,
        dim: GroupDim,
    ) -> Result<Vec<GroupSummary>, sqlx::Error> {
        // WO-151(业主令②):all 聚合 = 调用侧全量(消费 + own;见 call_side_if_all)。
        if self.direction() == Direction::All && !self.is_call_side() {
            return self.clone().call_side_if_all().grouped(pool, dim).await;
        }
        let limit = group_summary_limit(pool).await?;
        // FLEROVIUM D4:分组聚合 = 消费量口径;生产向显式传 produced。
        // 生产向无 rollup 维 ⇒ 强制明细轨(不靠 dim.track 猜)。
        // WO-151(业主令②):`all` 不再折成消费 —— 调用记录统计与类型无关,
        // all 走明细轨单查(方向谓词缺省 = 无,历史 own 行同轨可统计)。
        // W7:错误码维 = 失败诊断面 ⇒ 含噪音;其余维 = 有效调用。
        let spec = if matches!(dim, GroupDim::ErrorCode) {
            self.clone().with_outcome_scope(OutcomeScope::All)
        } else {
            self.clone()
        };
        // WO-153 令①:方向不再决定轨道(三型入预聚合,方向谓词住 `where_rollup`);
        // 轨道只由**维度**决定(`GroupDim::track`)。
        // WO-153 令①:识别维走 dim 轨(写入期归一,零 TEMP 表);带维度筛选时回落
        // 明细轨(维表无 vm/channel/credential/user 列 —— 见 `dim_track_usable`)。
        let dim_track = dim.track() == Track::Dim && self.dim_track_usable();
        let (inner, f) = match dim.track() {
            Track::Rollup => spec.rollup_grouped_sql(dim, None),
            Track::Dim if dim_track => spec.dim_grouped_sql(dim),
            Track::Dim | Track::Detail => spec.detail_grouped_sql(dim, None),
        };
        let sql = format!(
            "SELECT *, COALESCE(CAST(calls AS REAL) / NULLIF(SUM(calls) OVER (), 0), 0.0) AS share \
             FROM ({inner}) LIMIT ?"
        );
        let q = hermes_core_data::bind_filter(sqlx::query_as::<_, GroupRaw>(&sql), &f);
        let rows = match dim {
            _ if dim_track => q.bind(limit).fetch_all(pool).await?,
            // 回落明细轨的识别维仍需读取期映射(键归一)。
            GroupDim::Client | GroupDim::ModelVendor => {
                let mut conn = pool.acquire().await?;
                self.prepare_identity_map(&mut conn, dim).await?;
                q.bind(limit).fetch_all(&mut *conn).await?
            }
            _ => q.bind(limit).fetch_all(pool).await?,
        };
        // WO-152 令①:组键已是识别条目键 ⇒ 名称按键直取(不再二次 classify);
        // 哨兵桶 `other`/`unknown` 交前端 i18n 投影并入「其它」。
        Ok(rows
            .into_iter()
            .map(|r| {
                let mut g = GroupRaw::finish(r);
                if matches!(dim, GroupDim::Client | GroupDim::ModelVendor) {
                    let key = g.name.clone().unwrap_or_default();
                    let named = match dim {
                        GroupDim::Client => {
                            crate::client_registry::name_of(&key).map(|n| n.display_name)
                        }
                        GroupDim::ModelVendor => {
                            crate::vendor_registry::name_of(&key).map(|n| n.display_name)
                        }
                        _ => None,
                    };
                    if let Some(name) = named {
                        g.name = Some(name);
                    }
                }
                g
            })
            .collect())
    }

    /// MOLYBDENUM_V1 D15(V-MB3):分组 × **日桶**两维聚合(公开 series 单源)。
    ///
    /// 桶索引 = 偏移后**民用日**序数(`(ts + off*60)/86400`,与 [`Self::series`]
    /// 的 Day 轨逐字同式)⇒ 周/月归并只需在**日序数**上做整数算术(调用方),无需
    /// 重解时区、天然跨夏令时正确。度量收窄为 calls/total_tokens(公开面最小披露面)。
    /// MOLYBDENUM_V1 D15(V-MB3):分组 × **桶**两维聚合(公开 series 单源)。
    ///
    /// YTTRIUM_V1 D3:桶序数 = `bucket_div` 粒度 —— `3600` = 小时序数、
    /// `hermes_core_primitives::time::DAY_SECS` = 偏移后**民用日**序数(与 [`Self::series`] 的 Day 轨逐字同式)。
    /// 日桶上做周/月归并只需整数算术(调用方),无需重解时区、天然跨夏令时正确;
    /// hour 桶由调用方直出(公开榜「今天/24h」档)。度量收窄为 calls/total_tokens
    /// (公开面最小披露面)。
    async fn grouped_series(
        &self,
        pool: &sqlx::SqlitePool,
        dim: GroupDim,
        bucket_div: i64,
    ) -> Result<Vec<SeriesCell>, sqlx::Error> {
        // WO-151(业主令②):all 聚合 = 调用侧全量(消费 + own;见 call_side_if_all)。
        if self.direction() == Direction::All && !self.is_call_side() {
            return self
                .clone()
                .call_side_if_all()
                .grouped_series(pool, dim, bucket_div)
                .await;
        }
        // WO-153 令①:轨道只由维度决定(方向谓词已在两轨谓词构造器单点落位)。
        let dim_track = dim.track() == Track::Dim && self.dim_track_usable();
        let (sql, f) = match dim.track() {
            Track::Rollup => {
                let off = self.tz().offset_sql("r.hour_ts");
                self.rollup_grouped_sql(
                    dim,
                    Some(&format!("(r.hour_ts + {off} * 60) / {bucket_div}")),
                )
            }
            Track::Dim if dim_track => {
                let off = self.tz().offset_sql("d.hour_ts");
                self.dim_series_sql(dim, &format!("(d.hour_ts + {off} * 60) / {bucket_div}"))
            }
            Track::Dim | Track::Detail => {
                let off = self.tz().offset_sql("l.created_at");
                self.detail_grouped_sql(
                    dim,
                    Some(&format!("(l.created_at + {off} * 60) / {bucket_div}")),
                )
            }
        };
        let q = hermes_core_data::bind_filter(sqlx::query_as::<_, SeriesCell>(&sql), &f);
        match dim {
            _ if dim_track => q.fetch_all(pool).await,
            GroupDim::Client | GroupDim::ModelVendor => {
                let mut conn = pool.acquire().await?;
                self.prepare_identity_map(&mut conn, dim).await?;
                q.fetch_all(&mut *conn).await
            }
            _ => q.fetch_all(pool).await,
        }
    }

    /// UNBIHEXIUM_V1 D4(业主令⑤):窗口级**去重使用人数**分组(公开榜
    /// `metric=users` 的名次与 share 分母单源)。
    ///
    /// 语义纪律:人数是**去重**计数,不可跨桶求和 —— 榜行/占比的分母必须吃本
    /// 窗口查询(一次 `COUNT(DISTINCT user_id) GROUP BY 组键`),禁由桶级
    /// [`SeriesCell::users`] 求和派生(跨桶重复计人)。两轨同构:rollup 轨
    /// `''` 哨兵不计;明细轨 `user_id` 恒实值。`calls`/`total_tokens` 随行
    /// 并出(呈现面 tooltip 两枚原值恒在,V223 口径属事实)。
    async fn grouped_users_window(
        &self,
        pool: &sqlx::SqlitePool,
        dim: GroupDim,
    ) -> Result<Vec<GroupUsersRow>, sqlx::Error> {
        // WO-154 令①:窗口去重人数与桶段同尺 —— 缺省 `all` 只计调用侧事实。
        // 旧形未切 call_side ⇒ rank/share/calls/人数把 production 行(其 user_id
        // 是生产者)算进榜单,与同响应桶段(`grouped_series` 已自切)口径分裂(U1-05)。
        if self.direction() == Direction::All && !self.is_call_side() {
            return self
                .clone()
                .call_side_if_all()
                .grouped_users_window(pool, dim)
                .await;
        }
        let dim_track = dim.track() == Track::Dim && self.dim_track_usable();
        let (sql, f) = match dim.track() {
            Track::Rollup => self.rollup_grouped_sql(dim, None),
            Track::Dim if dim_track => self.dim_users_window_sql(dim),
            Track::Dim | Track::Detail => self.detail_grouped_sql(dim, None),
        };
        let q = hermes_core_data::bind_filter(sqlx::query_as::<_, GroupUsersRow>(&sql), &f);
        match dim {
            _ if dim_track => q.fetch_all(pool).await,
            GroupDim::Client | GroupDim::ModelVendor => {
                let mut conn = pool.acquire().await?;
                self.prepare_identity_map(&mut conn, dim).await?;
                q.fetch_all(&mut *conn).await
            }
            _ => q.fetch_all(pool).await,
        }
    }

    /// 按主责域分诊失败行(明细轨 `COUNT GROUP BY error_source`;V4 唯一门面)。
    ///
    /// **不**给 rollup 加 per-source 维/度量(ADR-G3:分组扇出与 V5 全量重算的
    /// 成本高于明细轨 COUNT;分诊卡低频刷新,现量级明细扫描 ~75ms 可承受)。
    /// 筛选维度与本 spec 一致,**但 `error_source` 维强制清零** —— 分诊本身就是
    /// 按源拆分,预筛它 = 六行塌一行(防「筛了但没筛」的报表,同 with_error_source
    /// 的 builder 纪律反向)。
    async fn sources(&self, pool: &sqlx::SqlitePool) -> Result<UsageSources, sqlx::Error> {
        let mut spec = self.clone();
        spec = spec.with_error_source(None);
        // WO-153 令①:零维度筛选时走识别维预聚合(`dim='error_source'`)——
        // 六路分诊 + 未归因从维表一次读出,免四条明细 COUNT 全扫。
        if spec.dim_track_usable() {
            return sources_from_dim(&spec, pool).await;
        }
        // 附加条件进 Filter 单源生成(空筛选集时裸拼 AND = SQL 语法错)
        let mut f = spec.where_terminal_detail();
        // FLEROVIUM D4:sources = 调用方侧分诊,生产行不参与(禁翻倍)。
        // WO-155 T3:事实行 = record_type='consumption'(归属 own/other 皆在此)。
        f.cond("l.record_type = 'consumption'", None);
        f.cond("l.error_source IS NOT NULL", None);
        // 六值恒六行:库内 GROUP BY 缺哪值,Rust 侧补零值行(闭集单源派生)
        let rows: Vec<(String, i64)> = hermes_core_data::bind_filter(
            sqlx::query_as(&format!(
                "SELECT l.error_source, COUNT(*) FROM call_logs l \
                 LEFT JOIN users u ON u.id = l.user_id{} GROUP BY l.error_source",
                f.where_sql()
            )),
            &f,
        )
        .fetch_all(pool)
        .await?;
        let mut by_source = std::collections::HashMap::new();
        for (source, calls) in rows {
            by_source.insert(source, calls);
        }
        let sources = ERROR_SOURCES
            .into_iter()
            .map(|source| UsageSourceRow {
                source,
                calls: by_source.remove(source).unwrap_or(0),
            })
            .collect();
        // UNPENTENNIUM D6(令⑥):未归因/保护拒/billing 三判据**一次扫描**条件聚合
        // (旧形态三条独立 COUNT = 同谓词集三次明细扫描;公共谓词 status=0 +
        // 同一筛选面,标准 SQL 条件聚合单遍产出,读数逐值等价)。
        let mut cf = spec.where_terminal_detail();
        cf.cond("l.status = 0", None);
        let slots = PROTECTION_REJECTION_CODES.map(|_| "?").join(", ");
        let counts: (i64, i64, i64) = hermes_core_data::bind_filter(
            sqlx::query_as(&format!(
                "SELECT COUNT(*), \
                 COALESCE(SUM(CASE WHEN l.error_source IS NULL THEN 1 ELSE 0 END), 0), \
                 COALESCE(SUM(CASE WHEN l.error_source = 'platform' \
                        AND l.error_code IN ({slots}) THEN 1 ELSE 0 END), 0), \
                 COALESCE(SUM(CASE WHEN l.error_source = 'upstream' \
                        AND l.error_code = 'upstream_billing' THEN 1 ELSE 0 END), 0) \
                 FROM call_logs l LEFT JOIN users u ON u.id = l.user_id{}",
                cf.where_sql()
            )),
            &cf,
        )
        .fetch_one(pool)
        .await?;
        let (unattributed, protection_rejected, provider_billing) = (counts.0, counts.1, counts.2);
        Ok(UsageSources {
            sources,
            unattributed,
            protection_rejected,
            provider_billing,
        })
    }

    /// 生产方向汇总(FERRUM_V1 D8;`call_logs.producer_user_id` 明细轨聚合)。
    ///
    /// 语义铁律:本向的 `cost` = **生产收入**(`producer_cost_micros` 合计,
    /// 生产者实得),不是消费侧应付 —— 「消费看支出、生产看收入」一名一值。
    /// 比率/分母口径与报表轨同律(成功 1;分母 = calls − client_error −
    /// protection_rejected − billing_error,失败行按同一状态列计)。
    async fn summary_directional_detail(
        &self,
        pool: &sqlx::SqlitePool,
    ) -> Result<UsageSummary, sqlx::Error> {
        let f = self.where_terminal_detail();
        // 方向谓词已由 where_detail 落入;成本列 = 定价应结额(生产 = 应收,
        // 消费 = 应扣),同一 `cost` 出参名(FLEROVIUM D4)。
        let cost_col = "l.quote_micros";
        let sql = format!(
            "SELECT COUNT(*) AS calls, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.prompt_tokens ELSE 0 END),0) AS prompt_tokens, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.completion_tokens ELSE 0 END),0) AS completion_tokens, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.total_tokens ELSE 0 END),0) AS total_tokens, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.cached_tokens ELSE 0 END),0) AS cached_tokens, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN 1 ELSE 0 END),0) AS success_count, \
                    COALESCE(SUM(CASE WHEN l.status = 0 AND (l.error_source IN ('client','offer','routing','driver') OR (l.error_source = 'upstream' AND l.upstream_status BETWEEN 400 AND 499 AND COALESCE(l.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END),0) AS client_error_calls, \
                    COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_source = 'platform' AND l.error_code IN ('rate_limit_exceeded', 'quota_exceeded', 'concurrency_limit_exceeded', 'provider_capacity_exhausted', 'provider_credential_cooling') THEN 1 ELSE 0 END),0) AS protection_rejected_calls,
                    COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_source = 'upstream' AND l.error_code = 'upstream_billing' THEN 1 ELSE 0 END),0) AS billing_error_calls, \
                    COALESCE(SUM({cost_col}),0) AS cost_micros, \
                    COALESCE(SUM(l.upstream_bytes),0) AS upstream_bytes, \
                    COALESCE(SUM(l.downstream_bytes),0) AS downstream_bytes \
             FROM call_logs l{}",
            f.where_sql()
        );
        #[derive(sqlx::FromRow)]
        struct ProducedRow {
            calls: i64,
            prompt_tokens: i64,
            completion_tokens: i64,
            total_tokens: i64,
            cached_tokens: i64,
            success_count: i64,
            client_error_calls: i64,
            protection_rejected_calls: i64,
            billing_error_calls: i64,
            cost_micros: i64,
            upstream_bytes: i64,
            downstream_bytes: i64,
        }
        let q = hermes_core_data::bind_filter(sqlx::query_as::<_, ProducedRow>(&sql), &f);
        let t = q.fetch_one(pool).await?;
        let denom =
            t.calls - t.client_error_calls - t.protection_rejected_calls - t.billing_error_calls;
        // WO-141 令⑥⑦⑧:明细轨同尺(本地日桶 = CAST((created_at + off*60)/86400);
        // 顺带补算 active_days —— 旧硬编码 0 是缺口)。人数纪律同 rollup 轨:
        // 窗口 = COUNT(DISTINCT),峰值 = 逐桶 MAX,禁跨桶求和。
        let d_off = self.tz().offset_sql("l.created_at");
        let day_expr = format!("CAST((l.created_at + {d_off} * 60) / 86400 AS INTEGER)");
        let peak_tokens = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COALESCE(MAX(bt),0) FROM (SELECT SUM(CASE WHEN l.status = 1 THEN l.total_tokens ELSE 0 END) AS bt \
                 FROM call_logs l LEFT JOIN users u ON u.id = l.user_id{} \
                 GROUP BY {day_expr})",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let peak_requests = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COALESCE(MAX(dc),0) FROM (SELECT COUNT(*) AS dc \
                 FROM call_logs l LEFT JOIN users u ON u.id = l.user_id{} \
                 GROUP BY {day_expr})",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let active_users = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COUNT(DISTINCT CASE WHEN l.user_id = '' THEN NULL ELSE l.user_id END) \
                 FROM call_logs l LEFT JOIN users u ON u.id = l.user_id{}",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let peak_active_users = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COALESCE(MAX(uc),0) FROM (SELECT COUNT(DISTINCT CASE WHEN l.user_id = '' THEN NULL ELSE l.user_id END) AS uc \
                 FROM call_logs l LEFT JOIN users u ON u.id = l.user_id{} \
                 GROUP BY {day_expr})",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let active_days = hermes_core_data::bind_filter(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT COUNT(DISTINCT {day_expr}) \
                 FROM call_logs l LEFT JOIN users u ON u.id = l.user_id{}",
                f.where_sql()
            )),
            &f,
        )
        .fetch_one(pool)
        .await?;
        let mut fm = self.where_terminal_detail();
        fm.cond("l.virtual_model_id IS NOT NULL", None);
        let by_model_sql = format!(
            "SELECT l.virtual_model_id AS virtual_model_id, vm.name AS model, \
                    COUNT(*) AS calls, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.prompt_tokens ELSE 0 END),0) AS prompt_tokens, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.completion_tokens ELSE 0 END),0) AS completion_tokens, \
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN 1 ELSE 0 END),0) AS success_count, \
                    COALESCE(SUM(CASE WHEN l.status = 0 AND (l.error_source IN ('client','offer','routing','driver') OR (l.error_source = 'upstream' AND l.upstream_status BETWEEN 400 AND 499 AND COALESCE(l.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END),0) AS client_error_calls, \
                    COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_source = 'platform' AND l.error_code IN ('rate_limit_exceeded', 'quota_exceeded', 'concurrency_limit_exceeded', 'provider_capacity_exhausted', 'provider_credential_cooling') THEN 1 ELSE 0 END),0) AS protection_rejected_calls,
                    COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_source = 'upstream' AND l.error_code = 'upstream_billing' THEN 1 ELSE 0 END),0) AS billing_error_calls, \
                    COALESCE(SUM({cost_col}),0) AS cost_micros \
             FROM call_logs l JOIN virtual_models vm ON vm.id = l.virtual_model_id{} \
             GROUP BY l.virtual_model_id ORDER BY cost_micros DESC LIMIT ?",
            fm.where_sql()
        );
        #[derive(sqlx::FromRow)]
        struct ProducedModelRow {
            virtual_model_id: i64,
            model: String,
            calls: i64,
            prompt_tokens: i64,
            completion_tokens: i64,
            success_count: i64,
            client_error_calls: i64,
            protection_rejected_calls: i64,
            billing_error_calls: i64,
            cost_micros: i64,
        }
        let by_model_limit = by_model_limit(pool).await?;
        let by_model_q = hermes_core_data::bind_filter(
            sqlx::query_as::<_, ProducedModelRow>(&by_model_sql),
            &fm,
        )
        .bind(by_model_limit);
        let by_model = by_model_q
            .fetch_all(pool)
            .await?
            .into_iter()
            .map(|m| {
                let denom = m.calls
                    - m.client_error_calls
                    - m.protection_rejected_calls
                    - m.billing_error_calls;
                ModelSummary {
                    virtual_model_id: m.virtual_model_id,
                    model: m.model,
                    calls: m.calls,
                    prompt_tokens: m.prompt_tokens,
                    completion_tokens: m.completion_tokens,
                    total_tokens: m.prompt_tokens + m.completion_tokens,
                    success_count: m.success_count,
                    error_count: denom - m.success_count,
                    // UNTRITRIUM 批4:分母 0 ⇒ null(报表轨同判,零第二把尺)
                    success_rate: if denom <= 0 {
                        None
                    } else {
                        Some(m.success_count as f64 / denom as f64)
                    },
                    cost: micros_to_usd(m.cost_micros),
                }
            })
            .collect();
        Ok(UsageSummary {
            calls: t.calls,
            prompt_tokens: t.prompt_tokens,
            completion_tokens: t.completion_tokens,
            total_tokens: t.total_tokens,
            cached_tokens: t.cached_tokens,
            success_count: t.success_count,
            error_count: denom - t.success_count,
            client_failure_count: t.client_error_calls,
            // UNTRITRIUM 批4:扣除量并列可见(明细轨同尺;判据 = 五码闭集)
            protection_rejected_calls: t.protection_rejected_calls,
            billing_error_calls: t.billing_error_calls,
            cache_hit_rate: if t.prompt_tokens > 0 {
                t.cached_tokens as f64 / t.prompt_tokens as f64
            } else {
                0.0
            },
            success_rate: if denom <= 0 {
                None
            } else {
                Some(t.success_count as f64 / denom as f64)
            },
            active_days,
            peak_requests,
            peak_tokens,
            active_users,
            peak_active_users,
            cost: micros_to_usd(t.cost_micros),
            // WO-149 T4(业主令③):真实流量字节(Σ 直映射)
            upstream_bytes: t.upstream_bytes,
            downstream_bytes: t.downstream_bytes,
            by_model,
        })
    }

    /// ASTATINE_V1 D8：方向序列的明细轨聚合（管理域 consumed/produced、用户域 produced）。
    ///
    /// rollup 按**消费行**聚合，没有生产记录维 ⇒ 生产应收趋势无法从 rollup 推出。
    /// 本方法用与 `where_detail` 同一谓词集，一次性 GROUP BY 出桶，
    /// 成本列 = 定价应结额(`quote_micros`;生产 = 应收)。
    async fn series_directional_detail(
        &self,
        pool: &sqlx::SqlitePool,
        grain: Grain,
    ) -> Result<Vec<UsagePoint>, sqlx::Error> {
        let f = self.where_terminal_detail();
        let off = self.tz().offset_sql("l.created_at");
        let bucket_expr = match grain {
            Grain::Day => format!("CAST((l.created_at + {off} * 60) / 86400 AS INTEGER)"),
            Grain::Hour => format!("CAST((l.created_at + {off} * 60) / 3600 AS INTEGER)"),
        };
        let cost_col = "l.quote_micros";
        let inner = format!(
            r#"SELECT {bucket_expr} AS bucket_idx, COUNT(*) AS calls,
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.prompt_tokens ELSE 0 END),0) AS prompt_tokens,
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.completion_tokens ELSE 0 END),0) AS completion_tokens,
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.total_tokens ELSE 0 END),0) AS total_tokens,
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN l.cached_tokens ELSE 0 END),0) AS cached_tokens,
                    COALESCE(SUM(CASE WHEN l.status = 1 THEN 1 ELSE 0 END),0) AS success_count,
                    COALESCE(SUM(CASE WHEN l.status = 0 AND (l.error_source IN ('client','offer','routing','driver') OR (l.error_source = 'upstream' AND l.upstream_status BETWEEN 400 AND 499 AND COALESCE(l.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END),0) AS client_error_calls,
                    COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_source = 'platform' AND l.error_code IN ('rate_limit_exceeded', 'quota_exceeded', 'concurrency_limit_exceeded', 'provider_capacity_exhausted', 'provider_credential_cooling') THEN 1 ELSE 0 END),0) AS protection_rejected_calls,
                    COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_source = 'upstream' AND l.error_code = 'upstream_billing' THEN 1 ELSE 0 END),0) AS billing_error_calls,
                    COALESCE(SUM({cost_col}),0) AS cost_micros
             FROM call_logs l LEFT JOIN users u ON u.id = l.user_id{}
             GROUP BY bucket_idx ORDER BY bucket_idx"#,
            f.where_sql()
        );
        let sql = format!(
            r#"SELECT bucket_idx, calls, prompt_tokens, completion_tokens, total_tokens,
                    cached_tokens, success_count, client_error_calls,
                    MAX(0, calls - success_count - client_error_calls - protection_rejected_calls - billing_error_calls) AS error_count,
                    CASE WHEN calls - client_error_calls - protection_rejected_calls - billing_error_calls > 0
                         THEN CAST(success_count AS REAL) / (calls - client_error_calls - protection_rejected_calls - billing_error_calls)
                         ELSE NULL END AS success_rate,
                    protection_rejected_calls, billing_error_calls,
                    cost_micros
             FROM ({inner})"#
        );
        let q = hermes_core_data::bind_filter(sqlx::query_as::<_, PointRaw>(&sql), &f);
        let rows = q.fetch_all(pool).await?;
        Ok(rows
            .into_iter()
            .map(|p| UsagePoint {
                bucket: format_bucket(p.bucket_idx, grain, self.tz()),
                calls: p.calls,
                prompt_tokens: p.prompt_tokens,
                completion_tokens: p.completion_tokens,
                total_tokens: p.total_tokens,
                cached_tokens: p.cached_tokens,
                success_count: p.success_count,
                error_count: p.error_count,
                client_failure_count: p.client_error_calls,
                // UNTRITRIUM 批4:扣除量并列可见(明细轨同尺)
                protection_rejected_calls: p.protection_rejected_calls,
                billing_error_calls: p.billing_error_calls,
                cache_hit_rate: if p.prompt_tokens > 0 {
                    p.cached_tokens as f64 / p.prompt_tokens as f64
                } else {
                    0.0
                },
                success_rate: p.success_rate,
                cost: micros_to_usd(p.cost_micros),
            })
            .collect())
    }
}
