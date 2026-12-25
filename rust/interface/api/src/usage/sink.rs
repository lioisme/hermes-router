//! Confirmed call lifecycle writes and settlement share one bounded writer.
use crate::router::inflight::{
    AttemptRef, InflightBegin, InflightState, MatchAttempt, MatchOutcome,
};
use crate::router::record::{
    DeliveredUsage, RequestGuard, UsageRecord, UsageResult, UsageSink, UsageStatus,
};
use crate::usage::SqliteUsageReporter;
use hermes_core_data::{Outcome, TimeStamp};
use hermes_router_commerce::billing::{BillingRates, PriceBook, PricingMode, TokenMetering};
use hermes_router_commerce::wallet::{settlement_payer, Payer};
use hermes_router_usage_sqlite::call_logs::{CallLog, CredentialOwnership, RecordType};
use hermes_router_usage_sqlite::call_matches::CallMatchRow;
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::sync::Arc;

enum Write {
    Finalize(Box<UsageRecord>),
}
struct ActiveCtx {
    user_id: String,
    api_key_id: Option<i64>,
    vm_id: Option<i64>,
    started_at: i64,
    client_ip: String,
    user_agent: String,
    stream: bool,
    request_path: String,
    reasoning_effort: Option<String>,
    upstream_path: Option<String>,
    hold_micros: i64,
    hold_expires_at: i64,
}

pub struct SqliteUsageSink {
    pool: SqlitePool,
    /// 请求存活期的尝试轨迹；终态一次写入 call_matches 后移除。
    attempts: Arc<parking_lot::Mutex<HashMap<String, Vec<MatchAttempt>>>>,
    /// 请求存活期的身份/模型上下文；不跨请求保留。
    active: Arc<parking_lot::Mutex<HashMap<String, ActiveCtx>>>,
    /// 兼容 /ready 的存活位；同步写路径没有后台 worker，恒为 true。
    writer_alive: Arc<std::sync::atomic::AtomicBool>,
    dropped: Arc<std::sync::atomic::AtomicU64>,
}
impl SqliteUsageSink {
    pub fn new(inner: Arc<SqliteUsageReporter>) -> Self {
        Self {
            pool: inner.pool.clone(),
            attempts: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            active: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            writer_alive: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            dropped: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }

    pub fn writer_alive(&self) -> Arc<std::sync::atomic::AtomicBool> {
        Arc::clone(&self.writer_alive)
    }

    async fn write(&self, write: Write) -> UsageResult {
        write_once(&self.pool, write)
            .await
            .map_err(|e| e.to_string())
    }
}
#[async_trait::async_trait]
impl UsageSink for SqliteUsageSink {
    async fn begin(&self, begin: InflightBegin) -> UsageResult<RequestGuard> {
        // 请求进行中不落任何跨请求行；终态 Finalize 才写不可变事实。
        let attempts = Arc::clone(&self.attempts);
        let active = Arc::clone(&self.active);
        let id = begin.request_id.clone();
        self.active.lock().insert(
            id.clone(),
            ActiveCtx {
                user_id: begin.user_id.clone(),
                api_key_id: begin.api_key_id,
                vm_id: None,
                started_at: begin.started_at,
                client_ip: begin.client_ip,
                user_agent: begin.user_agent,
                stream: begin.stream,
                request_path: begin.request_path,
                reasoning_effort: begin.reasoning_effort,
                upstream_path: None,
                hold_micros: 0,
                hold_expires_at: 0,
            },
        );
        Ok(RequestGuard::new(move || {
            attempts.lock().remove(&id);
            active.lock().remove(&id);
        }))
    }
    async fn transition(&self, id: &str, _phase: InflightState, vm: Option<i64>) -> UsageResult {
        if let Some(vm) = vm {
            if let Some(ctx) = self.active.lock().get_mut(id) {
                ctx.vm_id = Some(vm);
            }
        }
        Ok(())
    }
    async fn attempt(&self, id: &str, who: AttemptRef) -> UsageResult {
        if who.upstream_path.is_some() {
            if let Some(ctx) = self.active.lock().get_mut(id) {
                ctx.upstream_path = who.upstream_path;
            }
        }
        Ok(())
    }
    async fn attempt_outcome(
        &self,
        id: &str,
        who: AttemptRef,
        matched: bool,
        upstream_status: Option<i64>,
        _gateway_status: Option<i64>,
        failure: Option<String>,
        _client_message: Option<String>,
        detail: Option<String>,
        elapsed_ms: i64,
    ) -> UsageResult {
        let now = hermes_core_primitives::time::now_epoch();
        let mut map = self.attempts.lock();
        let list = map.entry(id.to_string()).or_default();
        let attempt_no = (list.len() as u32).saturating_add(1);
        list.push(MatchAttempt {
            attempt_no,
            physical_model_id: Some(who.physical_model_id),
            channel_id: Some(who.channel_id),
            endpoint_id: who.endpoint_id,
            credential_id: who.credential_id,
            producer_user_id: who.producer_user_id,
            upstream_status,
            outcome: if matched {
                MatchOutcome::Matched
            } else {
                MatchOutcome::Failed
            },
            failure_class: failure,
            error_detail: detail,
            started_at: now.saturating_sub(elapsed_ms / 1000),
            elapsed_ms,
        });
        Ok(())
    }
    async fn held_micros(&self, user_id: &str, excluding_request_id: &str, now: i64) -> i64 {
        let active = self.active.lock();
        active
            .iter()
            .filter(|(id, ctx)| {
                id.as_str() != excluding_request_id
                    && ctx.user_id == user_id
                    && ctx.hold_micros > 0
                    && ctx.hold_expires_at > now
            })
            .map(|(_, ctx)| ctx.hold_micros)
            .fold(0i64, i64::saturating_add)
    }

    async fn place_hold(&self, request_id: &str, micros: i64, expires_at: i64) {
        if let Some(ctx) = self.active.lock().get_mut(request_id) {
            ctx.hold_micros = micros.max(0);
            ctx.hold_expires_at = expires_at;
        }
    }

    async fn finalize(&self, mut record: UsageRecord) -> UsageResult {
        if record.upstream_path.is_none() {
            record.upstream_path = self
                .active
                .lock()
                .get(&record.request_id)
                .and_then(|ctx| ctx.upstream_path.clone());
        }
        self.active.lock().remove(&record.request_id);
        let mut trail = self
            .attempts
            .lock()
            .remove(&record.request_id)
            .unwrap_or_default();
        if !trail.is_empty() {
            trail.append(&mut record.matches);
            record.matches = trail;
        }
        self.write(Write::Finalize(Box::new(record))).await
    }
    async fn finalize_disconnect(&self, request_id: &str, usage: DeliveredUsage) -> UsageResult {
        let Some(ctx) = self.active.lock().remove(request_id) else {
            return Ok(());
        };
        let trail = self.attempts.lock().remove(request_id).unwrap_or_default();
        let last = trail.last();
        let own = last
            .and_then(|m| m.producer_user_id.as_ref())
            .is_some_and(|p| *p == ctx.user_id);
        let (book, tier, price_version_id) = if let Some(vm_id) = ctx.vm_id {
            let mut conn = self.pool.acquire().await.map_err(|e| e.to_string())?;
            let book = current_price_book(&mut conn, vm_id)
                .await
                .map_err(|e| e.to_string())?;
            let version: Option<i64> =
                sqlx::query_scalar("SELECT price_version_id FROM virtual_models WHERE id = ?")
                    .bind(vm_id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(|e| e.to_string())?
                    .flatten();
            match book {
                Some((book, tier)) => (Some(book), tier, version),
                None => (None, "standard".to_string(), version),
            }
        } else {
            (None, "standard".to_string(), None)
        };
        let now = hermes_core_primitives::time::now_epoch();
        let rates = book.as_ref().map(|b| b.base).unwrap_or(BillingRates {
            input_per_mtok: 0,
            output_per_mtok: 0,
            cache_per_mtok: 0,
            cache_write_per_mtok: 0,
            pricing_mode: PricingMode::default(),
            price_per_request_micros: 0,
        });
        let metering = TokenMetering {
            prompt: usage.prompt,
            completion: usage.completion,
            cached: 0,
            cache_write: 0,
            cache_write_1h: 0,
        };
        let quote = book.as_ref().map(|b| b.quote(&metering)).unwrap_or(
            hermes_router_commerce::billing::CallQuote {
                list_micros: 0,
                sale_micros: 0,
                purchase_micros: 0,
            },
        );
        let payer = if settlement_payer(&tier) == Payer::Platform {
            "platform"
        } else {
            "user"
        };
        let record = UsageRecord {
            request_id: request_id.to_string(),
            user_id: ctx.user_id.clone(),
            credential_ownership: if own {
                CredentialOwnership::Own
            } else {
                CredentialOwnership::Other
            },
            api_key_id: ctx.api_key_id,
            virtual_model_id: ctx.vm_id,
            physical_model_id: last.and_then(|m| m.physical_model_id),
            channel_id: last.and_then(|m| m.channel_id),
            credential_id: last.and_then(|m| m.credential_id),
            prompt_tokens: usage.prompt,
            completion_tokens: usage.completion,
            total_tokens: usage.prompt + usage.completion,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            list_micros: quote.list_micros,
            sale_quote_micros: quote.sale_micros,
            sale_multiplier_ppm: book.as_ref().map_or(1_000_000, |b| b.sale_multiplier_ppm),
            purchase_multiplier_ppm: book
                .as_ref()
                .map_or(1_000_000, |b| b.purchase_multiplier_ppm),
            production: None,
            payer_kind: if own { "none" } else { payer },
            payee_kind: if own { "none" } else { "platform" },
            settlement_status: if own { "zero_value" } else { "unsettled" },
            price_version_id,
            billing_mode: rates.pricing_mode.as_str(),
            rate_input_micros: rates.input_per_mtok,
            rate_output_micros: rates.output_per_mtok,
            rate_cache_read_micros: rates.cache_per_mtok,
            rate_cache_write_micros: rates.cache_write_per_mtok,
            conversion_json: None,
            latency_ms: None,
            ttft_ms: None,
            duration_ms: Some(now.saturating_sub(ctx.started_at) * 1000),
            usage_estimated: i64::from(usage.estimated),
            bill_estimated: true,
            status: UsageStatus::Error,
            error_message: Some("client disconnected mid-stream".into()),
            error_code: Some("client_disconnected".into()),
            error_source: Some("client"),
            upstream_status: None,
            http_status: Some(200),
            client_ip: ctx.client_ip,
            user_agent: ctx.user_agent,
            upstream_request_id: None,
            request_path: ctx.request_path,
            stream: Some(i64::from(ctx.stream)),
            reasoning_effort: ctx.reasoning_effort,
            upstream_detail: None,
            upstream_bytes: 0,
            downstream_bytes: 0,
            upstream_path: None,
            created_at: now,
            video_task: None,
            matches: trail,
        };
        self.finalize(record).await
    }
    fn cancel_with_usage(&self, _request_id: &str, _usage: DeliveredUsage) {
        // 字面 Drop 径不能 await；不留下后台任务或补偿队列。正常流终态由
        // Finalize 单事务收口，裸断连则无已确认交付事实可写。
    }
    async fn flush(&self) -> UsageResult {
        Ok(())
    }
    async fn shutdown(&self) -> UsageResult {
        Ok(())
    }
    fn queued_count(&self) -> u64 {
        0
    }
    fn dropped_count(&self) -> u64 {
        self.dropped.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// 旧行无 `price_version_id` 时的回退价格书（读取平台模型当前价）。
/// 生产新行始终带冻结快照；回退只服务迁移前/存量行，避免断连计费凭空清零。
async fn current_price_book(
    conn: &mut sqlx::SqliteConnection,
    id: i64,
) -> Result<Option<(PriceBook, String)>, sqlx::Error> {
    let Some(row) = sqlx::query(
        "SELECT pricing_mode, input_price, output_price, cache_price, \
                cache_write_price, price_per_request_micros, \
                sale_multiplier_ppm, purchase_multiplier_ppm, model_tier \
         FROM virtual_models WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let mode: String = row.try_get("pricing_mode")?;
    Ok(Some((
        PriceBook {
            base: BillingRates {
                input_per_mtok: row.try_get("input_price")?,
                output_per_mtok: row.try_get("output_price")?,
                cache_per_mtok: row.try_get("cache_price")?,
                cache_write_per_mtok: row.try_get("cache_write_price")?,
                pricing_mode: PricingMode::parse(&mode).unwrap_or_default(),
                price_per_request_micros: row.try_get("price_per_request_micros")?,
            },
            sale_multiplier_ppm: row.try_get("sale_multiplier_ppm")?,
            purchase_multiplier_ppm: row.try_get("purchase_multiplier_ppm")?,
        },
        row.try_get("model_tier")?,
    )))
}

async fn write_once(pool: &SqlitePool, write: Write) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let Write::Finalize(record) = write;
    let (logs, wallet_written) = finalize_tx(&mut tx, *record).await?;
    tx.commit().await?;
    for (user, inserted) in logs {
        if inserted {
            hermes_router_db::changes::calls(pool, &user);
        }
        if wallet_written && !user.is_empty() {
            hermes_router_db::changes::wallet(pool, &user);
        }
    }
    Ok(())
}

async fn finalize_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    mut record: UsageRecord,
) -> Result<(Vec<(String, bool)>, bool), sqlx::Error> {
    if let Some(task) = record.video_task.take() {
        crate::db::video_tasks::insert_tx(tx, &task).await?;
    }
    // 失败行若没有成功腿，按最后尝试的凭证提交者与调用者补定 own。
    if record.status == UsageStatus::Error
        && record.credential_ownership != CredentialOwnership::Own
    {
        if let Some(credential_id) = record.credential_id {
            let submitter: Option<String> = sqlx::query_scalar(
                "SELECT submitter_user_id FROM provider_credentials \
                 WHERE channel_credential_id = ?",
            )
            .bind(credential_id)
            .fetch_optional(&mut **tx)
            .await?;
            if submitter.as_deref() == Some(record.user_id.as_str()) {
                record.credential_ownership = CredentialOwnership::Own;
            }
        }
    }
    let own = record.credential_ownership == CredentialOwnership::Own;
    let client_disconnect = record.error_code.as_deref() == Some("client_disconnected");
    let billable = !own
        && (record.status == UsageStatus::Success || client_disconnect)
        && (record.billing_mode == "per_request"
            || record.usage_estimated == 0
            || record.bill_estimated);
    if !billable {
        record.list_micros = 0;
        record.sale_quote_micros = 0;
        if let Some(p) = record.production.as_mut() {
            p.list_micros = 0;
            p.quote_micros = 0;
        }
    }
    let cost = record.production.as_ref().map_or_else(
        || {
            hermes_router_commerce::billing::apply_multiplier(
                record.list_micros,
                record.purchase_multiplier_ppm,
            )
        },
        |p| p.quote_micros,
    );
    let mut wallet_written = false;
    if own {
        record.settlement_status = "zero_value";
        record.payer_kind = "none";
        record.payee_kind = "none";
    } else {
        let intent = crate::usage::settlement::ChargeIntent {
            request_id: record.request_id.clone(),
            user_id: record.user_id.clone(),
            virtual_model_id: record.virtual_model_id,
            total_tokens: record.total_tokens,
            sale_quote_micros: record.sale_quote_micros,
            payer_kind: record.payer_kind.to_string(),
            producer: record.production.as_ref().map(|p| {
                crate::usage::settlement::ProducerIntent {
                    user_id: p.user_id.clone(),
                    quote_micros: p.quote_micros,
                }
            }),
            producer_receivable_micros: cost,
            billable,
            created_at: record.created_at,
        };
        let projection = crate::usage::settlement::settle_charge_tx(&mut *tx, &intent).await?;
        wallet_written = projection.ledger_written;
        record.settlement_status = projection.status;
        record.payer_kind = projection.payer_kind;
        record.payee_kind = projection.payee_kind;
    }
    if !own && record.production.is_none() && record.physical_model_id.is_some() {
        // 平台自营/无提交者腿仍保留一条生产事实行（审计历史）；不参与结算。
        record.production = Some(crate::router::record::ProductionRecord {
            user_id: String::new(),
            list_micros: record.list_micros,
            multiplier_ppm: record.purchase_multiplier_ppm,
            quote_micros: cost,
        });
    }
    let (logs, matches) = map_record(record);
    let mut changed = Vec::with_capacity(logs.len());
    for log in logs {
        let inserted = hermes_router_usage_sqlite::call_logs::insert_row(
            tx,
            &log,
            &crate::usage::SqliteAttributionExistence,
        )
        .await?;
        changed.push((log.user_id, inserted));
    }
    hermes_router_usage_sqlite::call_matches::insert_matches_tx(tx, &matches).await?;
    Ok((changed, wallet_written))
}

fn map_record(record: UsageRecord) -> (Vec<CallLog>, Vec<CallMatchRow>) {
    let UsageRecord {
        request_id,
        user_id,
        credential_ownership,
        bill_estimated,
        video_task: _,
        api_key_id,
        virtual_model_id,
        physical_model_id,
        channel_id,
        credential_id,
        prompt_tokens,
        completion_tokens,
        total_tokens,
        cached_tokens,
        cache_write_tokens,
        cache_write_1h_tokens,
        reasoning_tokens,
        list_micros,
        sale_quote_micros,
        sale_multiplier_ppm,
        purchase_multiplier_ppm,
        production,
        payer_kind,
        payee_kind,
        settlement_status,
        price_version_id,
        billing_mode,
        rate_input_micros,
        rate_output_micros,
        rate_cache_read_micros,
        rate_cache_write_micros,
        conversion_json,
        latency_ms,
        ttft_ms,
        duration_ms,
        usage_estimated,
        status,
        error_message,
        error_code,
        error_source,
        upstream_status,
        http_status,
        client_ip,
        user_agent,
        upstream_request_id,
        request_path,
        upstream_path,
        stream,
        reasoning_effort,
        upstream_detail,
        upstream_bytes,
        downstream_bytes,
        created_at,
        matches,
    } = record;
    let status = match status {
        UsageStatus::Success => Outcome::SUCCESS,
        UsageStatus::Error => Outcome::ERROR,
    };
    // MOSCOVIUM_V1 D2:撮合轨迹 → 持久化行(ND-05 同源映射;原文截断 512;
    // 失败尝试零资金 —— 资金只在 call_logs 生产行)。
    let match_rows: Vec<CallMatchRow> = matches
        .into_iter()
        .map(|m| CallMatchRow {
            request_id: request_id.clone(),
            attempt_no: m.attempt_no,
            virtual_model_id,
            physical_model_id: m.physical_model_id,
            channel_id: m.channel_id,
            endpoint_id: m.endpoint_id,
            credential_id: m.credential_id,
            producer_user_id: m.producer_user_id,
            upstream_status: m.upstream_status,
            outcome: m.outcome.as_str(),
            failure_class: m.failure_class,
            error_detail: m.error_detail.map(|s| s.chars().take(512).collect()),
            started_at: m.started_at,
            elapsed_ms: m.elapsed_ms,
            created_at,
        })
        .collect();
    let billable_row = (status == Outcome::SUCCESS
        && (billing_mode == "per_request" || usage_estimated == 0 || bill_estimated))
        || (error_code.as_deref() == Some("client_disconnected")
            && (billing_mode == "per_request" || bill_estimated));
    let settlement_ref = (credential_ownership != CredentialOwnership::Own && billable_row)
        .then(|| request_id.clone());
    // 令③④:调用方(发起者)事实与受理锚点 —— 两行同源(生产行的行为人仍是
    // 凭证所有者,资金归属不变;调用方只表达「谁发起了这次调用」)。
    let caller_user_id = Some(user_id.clone());
    // 令④:受理锚点由落账时刻倒推(与 `duration_ms` 同一计时单源,零新采集)。
    let started_at = created_at - duration_ms.unwrap_or(0).max(0) / 1000;
    let consumption = CallLog {
        request_id: request_id.clone(),
        record_type: RecordType::Consumption,
        credential_ownership,
        attempt_no: Some(0),
        settlement_ref: settlement_ref.clone(),
        started_at_source: "captured".into(),
        user_id: user_id.clone(),
        caller_user_id: caller_user_id.clone(),
        caller_api_key_id: api_key_id,
        api_key_id,
        virtual_model_id,
        physical_model_id,
        channel_id,
        credential_id,
        prompt_tokens,
        completion_tokens,
        total_tokens,
        cached_tokens,
        cache_write_tokens,
        cache_write_1h_tokens,
        reasoning_tokens,
        list_micros,
        multiplier_ppm: sale_multiplier_ppm,
        quote_micros: sale_quote_micros,
        billing_mode: billing_mode.to_string(),
        rate_input_micros: Some(rate_input_micros),
        rate_output_micros: Some(rate_output_micros),
        rate_cache_read_micros: Some(rate_cache_read_micros),
        rate_cache_write_micros: Some(rate_cache_write_micros),
        conversion_json: conversion_json.clone(),
        latency_ms,
        ttft_ms,
        duration_ms,
        usage_estimated,
        status,
        error_message: error_message.clone(),
        started_at,
        // WO-149 T4(业主令③):真实流量两列(消费行携带;生产行同源镜像)
        upstream_bytes,
        downstream_bytes,
        error_code: error_code.clone(),
        error_source,
        upstream_status,
        http_status,
        client_ip: client_ip.clone(),
        user_agent: user_agent.clone(),
        upstream_request_id: upstream_request_id.clone(),
        request_path: request_path.clone(),
        upstream_path: upstream_path.clone(),
        stream,
        reasoning_effort: reasoning_effort.clone(),
        upstream_detail: upstream_detail.clone(),
        payer_kind: payer_kind.to_string(),
        payee_kind: payee_kind.to_string(),
        settlement_status: settlement_status.to_string(),
        price_version_id,
        created_at: TimeStamp(created_at),
    };
    // T3:own 调用零账务腿 —— 即便上报侧带生产腿,也不落账。
    if credential_ownership == CredentialOwnership::Own {
        return (vec![consumption], match_rows);
    }
    let Some(prod) = production else {
        return (vec![consumption], match_rows);
    };
    // 生产行:行为人 = 凭证所有者;密钥归因不属于生产记录(置空,避免把消费者
    // Key 挂到生产者账单)。金额 = 收购侧原价/倍率/应收。
    let production = CallLog {
        request_id: request_id.clone(),
        record_type: RecordType::Production,
        // 账务腿恒为 other(own 不产生生产行)。
        credential_ownership: CredentialOwnership::Other,
        attempt_no: Some(1),
        settlement_ref: settlement_ref.clone(),
        started_at_source: "captured".into(),
        user_id: prod.user_id,
        // 令③:生产行同样记录调用方(消费者)身份与 Key —— 旧形置空使「用户/Key」
        // 列在生产行结构性不可读;两型同列是令③的明文要求。
        caller_user_id,
        caller_api_key_id: api_key_id,
        api_key_id: None,
        virtual_model_id,
        physical_model_id,
        channel_id,
        credential_id,
        prompt_tokens,
        completion_tokens,
        total_tokens,
        cached_tokens,
        cache_write_tokens,
        cache_write_1h_tokens,
        reasoning_tokens,
        list_micros: prod.list_micros,
        multiplier_ppm: prod.multiplier_ppm,
        quote_micros: prod.quote_micros,
        billing_mode: billing_mode.to_string(),
        rate_input_micros: Some(rate_input_micros),
        rate_output_micros: Some(rate_output_micros),
        rate_cache_read_micros: Some(rate_cache_read_micros),
        rate_cache_write_micros: Some(rate_cache_write_micros),
        conversion_json,
        latency_ms,
        ttft_ms,
        duration_ms,
        usage_estimated,
        status,
        error_message: None,
        started_at,
        // WO-149 T4(业主令③):真实流量两列与消费行同源镜像(与 tokens 同律;
        // rollup 聚合仅计消费行,不重复累计)
        upstream_bytes,
        downstream_bytes,
        error_code,
        error_source,
        upstream_status,
        http_status,
        upstream_request_id,
        // WO-118 令⑩(业主 2026-11-08 拍板):记录层全部明文、不污染数据库 —— 生产行
        // 落端点与调用方 IP 真值(WO-113 的「生产行不带消费方身份」由记录层改判为
        // API 分层脱敏:管理端明文,用户面掩码;UA 维持退役,令文未点名)。
        request_path: request_path.clone(),
        upstream_path: upstream_path.clone(),
        stream,
        reasoning_effort,
        upstream_detail,
        client_ip: client_ip.clone(),
        user_agent: String::new(),
        // 令②③:生产者只与平台交易(平台付款、生产者收款)
        payer_kind: "platform".to_string(),
        payee_kind: payee_kind.to_string(),
        settlement_status: settlement_status.to_string(),
        price_version_id,
        created_at: TimeStamp(created_at),
    };
    // 收购倍率快照用于历史复算;生产行 quote 已由报价单点算好。
    debug_assert!(purchase_multiplier_ppm >= 0);
    (vec![consumption, production], match_rows)
}

#[cfg(test)]
mod direct_tests {
    use super::*;
    use hermes_router_db::changes::{subscribe, Scope, Topic};

    fn record(id: &str, user_id: &str) -> UsageRecord {
        UsageRecord {
            request_id: id.into(),
            user_id: user_id.into(),
            credential_ownership: CredentialOwnership::Other,
            api_key_id: None,
            virtual_model_id: None,
            physical_model_id: None,
            channel_id: None,
            credential_id: None,
            prompt_tokens: 10,
            completion_tokens: 8,
            total_tokens: 18,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            list_micros: 100,
            sale_quote_micros: 100,
            sale_multiplier_ppm: 1_000_000,
            purchase_multiplier_ppm: 1_000_000,
            production: None,
            payer_kind: "user",
            payee_kind: "platform",
            settlement_status: "unsettled",
            price_version_id: None,
            billing_mode: "per_token",
            rate_input_micros: 0,
            rate_output_micros: 0,
            rate_cache_read_micros: 0,
            rate_cache_write_micros: 0,
            conversion_json: None,
            latency_ms: Some(1),
            ttft_ms: None,
            duration_ms: Some(1),
            usage_estimated: 0,
            bill_estimated: true,
            status: UsageStatus::Success,
            error_message: None,
            error_code: None,
            error_source: None,
            upstream_status: None,
            http_status: Some(200),
            client_ip: String::new(),
            user_agent: String::new(),
            upstream_request_id: None,
            request_path: "/v1/chat/completions".into(),
            upstream_path: None,
            stream: Some(0),
            reasoning_effort: None,
            upstream_detail: None,
            upstream_bytes: 0,
            downstream_bytes: 0,
            created_at: hermes_core_primitives::time::now_epoch(),
            video_task: None,
            matches: Vec::new(),
        }
    }

    async fn fund(pool: &SqlitePool, user: &str, micros: i64) {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        hermes_router_commerce::wallet::adjust_tx(
            &mut tx,
            user,
            micros,
            "topup",
            "test funding",
            None,
            TimeStamp::now(),
        )
        .await
        .unwrap()
        .unwrap();
        tx.commit().await.unwrap();
    }

    fn video_task(id: &str, user: &str) -> crate::db::video_tasks::NewVideoTask {
        crate::db::video_tasks::NewVideoTask {
            id: format!("video_{id}"),
            user_id: user.into(),
            api_key_id: None,
            virtual_model_id: None,
            physical_model_id: None,
            channel_id: None,
            credential_id: None,
            endpoint_id: None,
            request_id: id.into(),
            upstream_task_id: "upstream-task-1".into(),
            upstream_request_id: None,
            model: "test-video".into(),
            status: "queued".into(),
            seconds: Some(4),
            size: None,
            quote_micros: 100,
            expires_at: 9_999_999_999,
        }
    }

    #[tokio::test]
    async fn video_task_and_settlement_commit_atomically() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        fund(&pool, &user, 1_000).await;
        sqlx::query("CREATE TRIGGER reject_video_task BEFORE INSERT ON video_tasks WHEN NEW.request_id='video-bad' BEGIN SELECT RAISE(ABORT,'test video rollback'); END")
            .execute(&pool).await.unwrap();
        let mut bad = record("video-bad", &user);
        bad.video_task = Some(video_task("video-bad", &user));
        assert!(write_once(&pool, Write::Finalize(Box::new(bad)))
            .await
            .is_err());
        let tasks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM video_tasks")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(tasks, 0);
        let charges: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE kind='usage'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(charges, 0);
        let rows: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE request_id='video-bad'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(rows, 0);

        let mut ok = record("video-ok", &user);
        ok.video_task = Some(video_task("video-ok", &user));
        write_once(&pool, Write::Finalize(Box::new(ok)))
            .await
            .unwrap();
        let task: (String, String, i64) = sqlx::query_as(
            "SELECT id,status,quote_micros FROM video_tasks WHERE request_id='video-ok'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(task, ("video_video-ok".into(), "queued".into(), 100));
        assert_eq!(
            hermes_router_commerce::wallet::balance(&pool, &user)
                .await
                .unwrap(),
            900
        );
        let charged: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE kind='usage'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(charged, 1);
    }

    #[tokio::test]
    async fn failed_finalize_rolls_back_only_its_call_and_money() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        fund(&pool, &user, 1_000).await;
        sqlx::query("CREATE TRIGGER reject_batch_finalize BEFORE INSERT ON call_logs WHEN NEW.request_id='rejected' AND NEW.status=1 BEGIN SELECT RAISE(ABORT,'test settlement isolation'); END")
            .execute(&pool).await.unwrap();
        let mut failure = record("failure", &user);
        failure.status = UsageStatus::Error;
        let mut estimated = record("estimated", &user);
        estimated.usage_estimated = 1;
        estimated.bill_estimated = false;
        for rec in [
            record("before", &user),
            record("rejected", &user),
            record("after", &user),
            failure,
            estimated,
        ] {
            let id = rec.request_id.clone();
            let calls = subscribe(&pool, Scope::User(Topic::Calls, user.clone()));
            let wallet = subscribe(&pool, Scope::User(Topic::Wallet, user.clone()));
            let result = write_once(&pool, Write::Finalize(Box::new(rec))).await;
            assert_eq!(result.is_ok(), id != "rejected");
            assert_eq!(calls.pending(), id != "rejected", "{id}");
            assert_eq!(
                wallet.pending(),
                matches!(id.as_str(), "before" | "after"),
                "{id}"
            );
        }
        assert_eq!(
            hermes_router_commerce::wallet::balance(&pool, &user)
                .await
                .unwrap(),
            800
        );
        let charges: Vec<(String, i64)> = sqlx::query_as("SELECT ref_id,amount_micros FROM wallet_transactions WHERE kind='usage' ORDER BY ref_id")
            .fetch_all(&pool).await.unwrap();
        assert_eq!(
            charges,
            vec![("after".into(), -100), ("before".into(), -100)]
        );
        let rejected: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE request_id='rejected'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(rejected, 0);
        let zero: Vec<(i64, i64, String, Option<String>)> = sqlx::query_as("SELECT list_micros,quote_micros,settlement_status,settlement_ref FROM call_logs WHERE record_type='consumption' AND request_id IN ('failure','estimated')")
            .fetch_all(&pool).await.unwrap();
        assert_eq!(zero, vec![(0, 0, "zero_value".into(), None); 2]);
        let calls: i64 = sqlx::query_scalar("SELECT SUM(calls) FROM usage_call_rollup_hourly")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(calls, 4);
    }

    #[tokio::test]
    async fn duplicate_finalize_is_idempotent() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        fund(&pool, &user, 1_000).await;
        write_once(&pool, Write::Finalize(Box::new(record("dup", &user))))
            .await
            .unwrap();
        let calls = subscribe(&pool, Scope::Admin(Topic::Calls));
        let wallet = subscribe(&pool, Scope::Admin(Topic::Wallet));
        write_once(&pool, Write::Finalize(Box::new(record("dup", &user))))
            .await
            .unwrap();
        assert!(!calls.pending() && !wallet.pending());
        assert_eq!(
            hermes_router_commerce::wallet::balance(&pool, &user)
                .await
                .unwrap(),
            900
        );
        let charges: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE kind='usage'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(charges, 1);
    }

    #[tokio::test]
    async fn request_scoped_holds_count_and_expire() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let sink = SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
            pool,
            Arc::new(crate::usage::SqliteAttributionExistence),
            100,
            1,
            1,
        )));
        let guard = sink
            .begin(InflightBegin {
                request_id: "hold-r1".into(),
                user_id: "u-hold".into(),
                api_key_id: None,
                started_at: 1,
                client_ip: String::new(),
                user_agent: String::new(),
                stream: false,
                request_path: "/v1/chat/completions".into(),
                reasoning_effort: None,
            })
            .await
            .unwrap();
        sink.place_hold("hold-r1", 300, 200).await;
        assert_eq!(sink.held_micros("u-hold", "other", 100).await, 300);
        assert_eq!(sink.held_micros("u-hold", "hold-r1", 100).await, 0);
        assert_eq!(sink.held_micros("u-hold", "other", 200).await, 0);
        drop(guard);
        assert_eq!(sink.held_micros("u-hold", "other", 100).await, 0);
    }
}
