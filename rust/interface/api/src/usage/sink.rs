//! Confirmed call lifecycle writes and settlement share one bounded writer.
use crate::router::inflight::{AttemptRef, InflightBegin, InflightState};
use crate::router::record::{
    DeliveredUsage, RequestGuard, UsageRecord, UsageResult, UsageSink, UsageStatus,
};
use crate::usage::SqliteUsageReporter;
use hermes_core_data::{Outcome, TimeStamp};
use hermes_router_commerce::billing::{BillingRates, PriceBook, PricingMode, TokenMetering};
use hermes_router_commerce::wallet::{settlement_payer, Payer};
use hermes_router_usage_sqlite::call_logs::{CallLog, CredentialOwnership, RecordType};
use hermes_router_usage_sqlite::call_matches::CallMatchRow;
use sqlx::{Acquire, Row, SqlitePool};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, Mutex};

enum Write {
    Begin(InflightBegin),
    Transition(String, InflightState, Option<i64>),
    Attempt(String, AttemptRef),
    Outcome(
        String,
        AttemptRef,
        bool,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        i64,
    ),
    Finalize(Box<UsageRecord>),
    Cancel(String),
    // 2026-12-12 业主令②:断连径按已交付上游用量收站（实际 usage 槽优先，
    // 否则请求体/已透传字节估算）。尽力而为入队；与裸 Cancel 同幂等律。
    CancelUsage(String, DeliveredUsage),
    Flush,
    Shutdown,
}
struct Message {
    write: Write,
    ack: Option<oneshot::Sender<UsageResult>>,
}

pub struct SqliteUsageSink {
    tx: mpsc::Sender<Message>,
    worker: Mutex<Option<tokio::task::JoinHandle<UsageResult>>>,
    pool: SqlitePool,
    /// UNHEXUNIUM D2(业主 P0 工单):writer 存活位 —— worker 终止(启动补偿失败/
    /// 写循环失败/正常停机)即 false;/ready 以此判健康( writer 死 = 账务不可写 =
    /// not ready)。装配层经 [`Self::writer_alive`] 共享同一 Arc 给 PlatformState。
    writer_alive: Arc<std::sync::atomic::AtomicBool>,
    /// PHOSPHORUS_V1:遥测/断连兜底写丢弃计数(主写路径已走 reserve 背压,
    /// 理论恒 0;>0 = 观测缺陷,暴露 /metrics 的 `usage_dropped`)。
    dropped: Arc<std::sync::atomic::AtomicU64>,
}
impl SqliteUsageSink {
    pub fn new(inner: Arc<SqliteUsageReporter>) -> Self {
        let pool = inner.pool.clone();
        // UNTRIBIUM_V1 F4:20_000 → 2_048。PHOSPHORUS_V1:2_048 → 16_384 ——
        // 3000 在飞 × (begin/attempt/finalize + transition/outcome) 的深度下,
        // 8_192 仍会在写入窗口打满;16_384 配合 reserve 背压,零丢弃。
        let (tx, mut rx) = mpsc::channel::<Message>(16_384);
        let writer_alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let worker_pool = pool.clone();
        let worker = tokio::spawn({
            let writer_alive = Arc::clone(&writer_alive);
            async move {
                // UNHEXUNIUM D2:内层块收集终态(启动补偿失败/写循环失败都从这里出),
                // 外层统一置存活位并留根因日志 —— 事故 WO-158 的「错误被吞」病灶。
                let outcome = async {
                    let mut tx = worker_pool
                        .begin_with("BEGIN IMMEDIATE")
                        .await
                        .map_err(|e| e.to_string())?;
                    interrupt(&mut tx, None, "interrupted", None)
                        .await
                        .map_err(|e| e.to_string())?;
                    tx.commit().await.map_err(|e| e.to_string())?;
                    let mut stopping = false;
                    while let Some(msg) = rx.recv().await {
                        let mut batch = Vec::with_capacity(BATCH_LIMIT);
                        batch.push(msg);
                        while batch.len() < BATCH_LIMIT
                            && !matches!(
                                batch.last().unwrap().write,
                                Write::Flush | Write::Shutdown
                            )
                        {
                            match rx.try_recv() {
                                Ok(msg) => batch.push(msg),
                                Err(_) => break,
                            }
                        }
                        if matches!(batch.last().unwrap().write, Write::Shutdown) {
                            stopping = true;
                            rx.close();
                        }
                        write_batch(&worker_pool, batch).await;
                        // Reserved cancellation permits may outlive shutdown; they cannot create active rows.
                        if stopping && rx.is_empty() {
                            break;
                        }
                    }
                    if stopping {
                        write_once(&worker_pool, Write::Shutdown)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Ok(())
                }
                .await;
                writer_alive.store(false, std::sync::atomic::Ordering::Relaxed);
                if let Err(error) = &outcome {
                    tracing::error!(
                        %error,
                        "usage writer terminated; call writes are rejected (see /ready usage_writer_alive);                          startup recovery may hit terminal-frozen constraints (WO-158)"
                    );
                }
                outcome
            }
        });
        Self {
            tx,
            worker: Mutex::new(Some(worker)),
            pool,
            writer_alive,
            dropped: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }

    /// UNHEXUNIUM D2:存活位句柄(装配层共享给 PlatformState;/ready 判据源)。
    pub fn writer_alive(&self) -> Arc<std::sync::atomic::AtomicBool> {
        Arc::clone(&self.writer_alive)
    }
    /// UNQUADPENTIUM_V1 令⑥:遥测类写(transition/outcome)**尽力而为**入队 ——
    /// 不等确认;计费关键的 begin/attempt/finalize 仍阻塞确认。
    /// PHOSPHORUS_V1:队列满不再丢弃/报错,改为 `reserve().await` 背压 ——
    /// 高并发下遥测队列满被上层映射成 500 是实测 P0(1000 并发全 500);
    /// 遥测行也必须零丢失,宁可让请求等容量。
    async fn send_detached(&self, write: Write) -> UsageResult {
        match self.tx.try_send(Message { write, ack: None }) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Full(msg)) => {
                let permit = self
                    .tx
                    .reserve()
                    .await
                    .map_err(|_| "call writer closed".to_string())?;
                permit.send(msg);
                Ok(())
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                // writer 关闭 = 行不可落(真实丢弃面;/ready 同步置不健康)。
                self.dropped
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Err("call writer closed".to_string())
            }
        }
    }
    async fn send(&self, write: Write) -> UsageResult {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Message {
                write,
                ack: Some(tx),
            })
            .await
            .map_err(|_| "call writer closed".to_string())?;
        rx.await
            .map_err(|_| "call writer acknowledgement lost".to_string())?
    }
}
#[async_trait::async_trait]
impl UsageSink for SqliteUsageSink {
    async fn begin(&self, begin: InflightBegin) -> UsageResult<RequestGuard> {
        // Reserve Drop delivery before accepting; cancellation never spawns a task or money write.
        // PHOSPHORUS_V1:一次预留只投递 Begin(旧形先 reserve 再 try_send 需两枚
        // 许可,3000 并发饱和时 `try_send` 必失败 ⇒ 500 call_lifecycle_failed)。
        // Drop 径的 Cancel 改为尽力而为 try_send;Begin 行已由预留许可保证,
        // 终态另有 finalize / cancel_with_usage 幂等兜底,严格零丢行不变。
        let id = begin.request_id.clone();
        let tx_for_guard = self.tx.clone();
        let guard = RequestGuard::new(move || {
            // 终态更新(非行)尽力而为;丢失不构成行丢失,不计入 usage_dropped。
            let _ = tx_for_guard.try_send(Message {
                write: Write::Cancel(id),
                ack: None,
            });
        });
        let (ack, rx) = oneshot::channel();
        self.tx
            .clone()
            .reserve_owned()
            .await
            .map_err(|_| "call writer closed".to_string())?
            .send(Message {
                write: Write::Begin(begin),
                ack: Some(ack),
            });
        rx.await
            .map_err(|_| "call writer acknowledgement lost".to_string())??;
        Ok(guard)
    }
    async fn transition(&self, id: &str, phase: InflightState, vm: Option<i64>) -> UsageResult {
        self.send_detached(Write::Transition(id.into(), phase, vm))
            .await
    }
    async fn attempt(&self, id: &str, who: AttemptRef) -> UsageResult {
        // 尝试行不需要请求等待确认:队列 FIFO 保证 Attempt 先于 Outcome 落,
        // 失败由 writer 日志 + /ready 暴露;finalize(资金/终态)仍阻塞确认。
        self.send_detached(Write::Attempt(id.into(), who)).await
    }
    async fn attempt_outcome(
        &self,
        id: &str,
        who: AttemptRef,
        matched: bool,
        upstream_status: Option<i64>,
        gateway_status: Option<i64>,
        failure: Option<String>,
        client_message: Option<String>,
        detail: Option<String>,
        elapsed_ms: i64,
    ) -> UsageResult {
        self.send_detached(Write::Outcome(
            id.into(),
            who,
            matched,
            upstream_status,
            gateway_status,
            failure,
            client_message,
            detail,
            elapsed_ms,
        ))
        .await
    }
    async fn finalize(&self, record: UsageRecord) -> UsageResult {
        self.send(Write::Finalize(Box::new(record))).await
    }
    fn cancel_with_usage(&self, request_id: &str, usage: DeliveredUsage) {
        // 尽力而为(try_send,禁在 Drop 径 await/生成任务);终态更新幂等,
        // 丢失不丢行,不计入 usage_dropped。
        let _ = self.tx.try_send(Message {
            write: Write::CancelUsage(request_id.into(), usage),
            ack: None,
        });
    }
    async fn flush(&self) -> UsageResult {
        self.send(Write::Flush).await?;
        crate::usage::settlement::drain(&self.pool)
            .await
            .map(|_| ())
    }
    async fn shutdown(&self) -> UsageResult {
        self.send(Write::Shutdown).await?;
        if let Some(worker) = self.worker.lock().await.take() {
            worker.await.map_err(|e| e.to_string())??;
        }
        crate::usage::settlement::drain(&self.pool)
            .await
            .map(|_| ())
    }
    fn queued_count(&self) -> u64 {
        (self.tx.max_capacity() - self.tx.capacity()) as u64
    }
    fn dropped_count(&self) -> u64 {
        self.dropped.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// `price_versions.price_json` → 冻结价格书 + 模型档位。缺字段 = 0（与旧
/// 台账默认同义）；非法 JSON = None（宁可不收，不凭空造钱）。
fn price_book_from_snapshot(raw: &str) -> Option<(PriceBook, String)> {
    #[derive(serde::Deserialize)]
    struct Snapshot {
        #[serde(default)]
        pricing_mode: String,
        #[serde(default)]
        input_price: i64,
        #[serde(default)]
        output_price: i64,
        #[serde(default)]
        cache_price: i64,
        #[serde(default)]
        cache_write_price: i64,
        #[serde(default)]
        price_per_request_micros: i64,
        #[serde(default = "one_ppm")]
        sale_multiplier_ppm: i64,
        #[serde(default = "one_ppm")]
        purchase_multiplier_ppm: i64,
        #[serde(default)]
        model_tier: String,
    }
    fn one_ppm() -> i64 {
        1_000_000
    }
    let s: Snapshot = serde_json::from_str(raw).ok()?;
    let rates = BillingRates {
        input_per_mtok: s.input_price,
        output_per_mtok: s.output_price,
        cache_per_mtok: s.cache_price,
        cache_write_per_mtok: s.cache_write_price,
        pricing_mode: PricingMode::parse(&s.pricing_mode).unwrap_or_default(),
        price_per_request_micros: s.price_per_request_micros,
    };
    Some((
        PriceBook {
            base: rates,
            sale_multiplier_ppm: s.sale_multiplier_ppm,
            purchase_multiplier_ppm: s.purchase_multiplier_ppm,
        },
        s.model_tier,
    ))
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

async fn interrupt(
    conn: &mut sqlx::SqliteConnection,
    id: Option<&str>,
    code: &str,
    delivered: Option<DeliveredUsage>,
) -> Result<(), sqlx::Error> {
    let now = hermes_core_primitives::time::now_epoch();
    sqlx::query("INSERT INTO call_matches(request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,producer_user_id,upstream_status,outcome,failure_class,error_detail,started_at,elapsed_ms,created_at) SELECT request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,user_id,upstream_status,'failed',?,NULL,started_at,MAX(0,?-started_at)*1000,? FROM call_logs WHERE record_type='production' AND status IS NULL AND (? IS NULL OR request_id=?) ON CONFLICT(request_id,attempt_no) DO NOTHING")
        .bind(code).bind(now).bind(now).bind(id).bind(id).execute(&mut *conn).await?;
    let cancelled = code == "client_disconnected";
    let source = if cancelled { "client" } else { "platform" };
    let message = if cancelled {
        "client disconnected mid-stream"
    } else {
        "request interrupted by gateway shutdown"
    };
    // UNQUADQUADIUM 令④⑤:终态行必须带明确 HTTP 码 —— 客户端断连 = 200
    // (流式行「200 已建立」的落定码语义,record.rs 流式边界判例);平台关停
    // 清扫 = 503。
    let http_status: i64 = if cancelled { 200 } else { 503 };
    // WO-150 T1/T2(业主令②③⑦):own 单行化 + 改判先于终态 —— 凭证提交者==
    // 调用者(经 provider_credentials 回查)判 own:消费行改判 `own`,该请求的
    // 生产行(只可能是更早的失败尝试)删除,轨迹已在 call_matches。改判必须
    // **先于**终态 UPDATE(rollup 终态触发器仅计 consumption;先改判则被中断的
    // own 调用不进 rollup,summary ⇄ 明细不漂移 —— WO-149 只修了 finalize 半边)。
    sqlx::query("INSERT INTO call_matches(request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,producer_user_id,upstream_status,outcome,failure_class,error_detail,started_at,elapsed_ms,created_at) SELECT c.request_id,(SELECT COALESCE(MAX(m.attempt_no),-1)+1 FROM call_matches m WHERE m.request_id=c.request_id),c.virtual_model_id,c.physical_model_id,c.channel_id,c.endpoint_id,c.credential_id,c.caller_user_id,c.upstream_status,'failed',?,NULL,c.started_at,MAX(0,?-c.started_at)*1000,? FROM call_logs c WHERE c.record_type='consumption' AND c.status IS NULL AND (? IS NULL OR c.request_id=?) AND EXISTS (SELECT 1 FROM provider_credentials pc WHERE pc.channel_credential_id=c.credential_id AND pc.submitter_user_id=c.caller_user_id) AND NOT EXISTS (SELECT 1 FROM call_logs p WHERE p.request_id=c.request_id AND p.record_type='production') ON CONFLICT(request_id,attempt_no) DO NOTHING")
        .bind(code).bind(now).bind(now).bind(id).bind(id).execute(&mut *conn).await?;
    // WO-155 T3:归属改由列承载(类型不再改判)——中断径同样按凭证提交者定型；
    // own 请求只留单行(残留生产行 = 更早失败尝试，轨迹已在 call_matches)。
    // UNHEXUNIUM D1(业主 P0 工单):本条是全函数唯一改写归属列的语句 —— **只修正
    // 开放行(`status IS NULL`)**;终态行归属 = 已定型事实(`trg_call_logs_terminal_frozen`
    // 对终态行该列不可变,baseline:3436,触碰即 RAISE 1811)。id=None 的启动/关停
    // 广播尤其必须带此谓词 —— 缺失 = 生产 writer 死亡全站 500(WO-158 事故)。
    // 契约钉 = tests/unhexunium.rs(归属回填 × 终态触发器)。
    sqlx::query("UPDATE call_logs SET credential_ownership='own' WHERE record_type='consumption' AND status IS NULL AND (? IS NULL OR request_id=?) AND EXISTS (SELECT 1 FROM provider_credentials pc WHERE pc.channel_credential_id=call_logs.credential_id AND pc.submitter_user_id=call_logs.caller_user_id)")
        .bind(id).bind(id).execute(&mut *conn).await?;
    sqlx::query("DELETE FROM call_logs WHERE record_type='production' AND (? IS NULL OR request_id=?) AND EXISTS (SELECT 1 FROM call_logs c WHERE c.request_id=call_logs.request_id AND c.record_type='consumption' AND EXISTS (SELECT 1 FROM provider_credentials pc WHERE pc.channel_credential_id=c.credential_id AND pc.submitter_user_id=c.caller_user_id))")
        .bind(id).bind(id).execute(&mut *conn).await?;

    // 2026-12-12 业主令②:成功响应已建立、客户端中途断开 ⇒ 已交付的上游用量
    // 仍产生支出与生产者收入。实际 usage 槽优先；否则 prompt/completion 由网关
    // 估算并标 `usage_estimated=1`。裸 Cancel/关停/own/无冻结价格书 = 零计费。
    if cancelled {
        if let (Some(request_id), Some(usage)) = (id, delivered.filter(DeliveredUsage::is_billable))
        {
            let row = sqlx::query(
                "SELECT user_id, virtual_model_id, price_version_id, credential_ownership \
                 FROM call_logs WHERE request_id=? AND record_type='consumption' \
                 AND status IS NULL LIMIT 1",
            )
            .bind(request_id)
            .fetch_optional(&mut *conn)
            .await?;
            if let Some(row) = row {
                let own = row
                    .try_get::<Option<String>, _>("credential_ownership")?
                    .as_deref()
                    == Some("own");
                let price_version_id = row.try_get::<Option<i64>, _>("price_version_id")?;
                let virtual_model_id: Option<i64> = row.try_get("virtual_model_id")?;
                let snapshot: Option<String> = match price_version_id {
                    Some(vid) => {
                        sqlx::query_scalar("SELECT price_json FROM price_versions WHERE id=?")
                            .bind(vid)
                            .fetch_optional(&mut *conn)
                            .await?
                    }
                    None => None,
                };
                let quote = match snapshot.as_deref().and_then(price_book_from_snapshot) {
                    Some(q) => Some(q),
                    None => match virtual_model_id {
                        Some(vm_id) => current_price_book(conn, vm_id).await?,
                        None => None,
                    },
                };
                if !own {
                    if let Some((book, tier)) = quote {
                        let metering = TokenMetering {
                            prompt: usage.prompt,
                            completion: usage.completion,
                            cached: 0,
                            cache_write: 0,
                            cache_write_1h: 0,
                        };
                        let q = hermes_router_commerce::billing::quote_micros(&metering, &book);
                        let user_id: String = row
                            .try_get::<Option<String>, _>("user_id")?
                            .unwrap_or_default();
                        let producer = sqlx::query(
                            "SELECT user_id FROM call_logs WHERE request_id=? \
                             AND record_type='production' AND status IS NULL \
                             ORDER BY attempt_no DESC LIMIT 1",
                        )
                        .bind(request_id)
                        .fetch_optional(&mut *conn)
                        .await?
                        .and_then(|p| p.try_get::<Option<String>, _>("user_id").ok().flatten())
                        .filter(|u| !u.is_empty());
                        let payer = match settlement_payer(&tier) {
                            Payer::User => "user",
                            Payer::Platform => "platform",
                        };
                        let payee = if producer.is_some() {
                            "user"
                        } else {
                            "platform"
                        };
                        let estimated: i64 = i64::from(usage.estimated);
                        sqlx::query(
                            "UPDATE call_logs SET phase=NULL,status=0,finished_at=?,created_at=?, \
                             duration_ms=MAX(0,?-started_at)*1000,error_code=?,error_message=?, \
                             error_source=?,usage_estimated=?,prompt_tokens=MAX(prompt_tokens,?), \
                             completion_tokens=MAX(completion_tokens,?), \
                             total_tokens=MAX(total_tokens,?),http_status=?, \
                             list_micros=?,quote_micros=?,settlement_status='unsettled', \
                             payer_kind=?,payee_kind=? \
                             WHERE request_id=? AND record_type='consumption' AND status IS NULL",
                        )
                        .bind(now)
                        .bind(now)
                        .bind(now)
                        .bind(code)
                        .bind(message)
                        .bind(source)
                        .bind(estimated)
                        .bind(usage.prompt)
                        .bind(usage.completion)
                        .bind(usage.prompt + usage.completion)
                        .bind(http_status)
                        .bind(q.list_micros)
                        .bind(q.sale_micros)
                        .bind(payer)
                        .bind(payee)
                        .bind(request_id)
                        .execute(&mut *conn)
                        .await?;
                        sqlx::query(
                            "UPDATE call_logs SET phase=NULL,status=0,finished_at=?,created_at=?, \
                             duration_ms=MAX(0,?-started_at)*1000,error_code=?,error_message=?, \
                             error_source=?,usage_estimated=?,prompt_tokens=MAX(prompt_tokens,?), \
                             completion_tokens=MAX(completion_tokens,?), \
                             total_tokens=MAX(total_tokens,?),http_status=?, \
                             list_micros=?,quote_micros=?,settlement_status='unsettled', \
                             payer_kind='platform',payee_kind=? \
                             WHERE request_id=? AND record_type='production' AND status IS NULL",
                        )
                        .bind(now)
                        .bind(now)
                        .bind(now)
                        .bind(code)
                        .bind(message)
                        .bind(source)
                        .bind(estimated)
                        .bind(usage.prompt)
                        .bind(usage.completion)
                        .bind(usage.prompt + usage.completion)
                        .bind(http_status)
                        .bind(q.list_micros)
                        .bind(q.purchase_micros)
                        .bind(payee)
                        .bind(request_id)
                        .execute(&mut *conn)
                        .await?;
                        let intent = crate::usage::settlement::ChargeIntent {
                            request_id: request_id.to_string(),
                            user_id,
                            virtual_model_id,
                            total_tokens: usage.prompt + usage.completion,
                            sale_quote_micros: q.sale_micros,
                            payer_kind: payer.to_string(),
                            payee_kind: payee.to_string(),
                            producer: producer.map(|user_id| {
                                crate::usage::settlement::ProducerIntent {
                                    user_id,
                                    quote_micros: q.purchase_micros,
                                }
                            }),
                            producer_receivable_micros: q.purchase_micros,
                            billable: true,
                            created_at: now,
                        };
                        let payload = serde_json::to_string(&intent).map_err(|e| {
                            sqlx::Error::Protocol(format!("charge intent encode failed: {e}"))
                        })?;
                        hermes_router_commerce::settlement::enqueue_tx(
                            &mut *conn,
                            hermes_router_commerce::settlement::NewIntent {
                                event_id: request_id,
                                event_type: "usage_charge",
                                subject_user_id: &intent.user_id,
                                amount_micros: q.sale_micros.max(0),
                                payload: &payload,
                                now,
                            },
                        )
                        .await?;
                        return Ok(());
                    }
                    tracing::warn!(
                        request_id,
                        "client disconnect has delivered usage but no frozen price book; recording zero value"
                    );
                }
            }
        }
    }

    // CALL_LEDGER_DECOUPLE_V1: interruption releases the hold through the same
    // durable intent lane as normal settlement; the call writer touches no
    // wallet table. `INSERT OR IGNORE` keeps a previously enqueued charge
    // intent authoritative.
    sqlx::query("INSERT OR IGNORE INTO settlement_outbox \
        (event_id,event_type,payload,status,attempts,next_attempt_at,subject_user_id,amount_micros,created_at,updated_at) \
        SELECT request_id,'usage_release',json_object('request_id',request_id),'pending',0,?,COALESCE(user_id,''),0,?,? \
        FROM call_logs WHERE record_type='consumption' AND credential_ownership='other' AND status IS NULL AND (? IS NULL OR request_id=?)")
        .bind(now).bind(now).bind(now).bind(id).bind(id).execute(&mut *conn).await?;
    let completion = delivered.map_or(0, |u| u.completion);
    sqlx::query("UPDATE call_logs SET phase=NULL,status=0,finished_at=?,created_at=?,duration_ms=MAX(0,?-started_at)*1000,error_code=?,error_message=?,error_source=?,usage_estimated=1,completion_tokens=MAX(completion_tokens,?),total_tokens=MAX(total_tokens,?),http_status=?,list_micros=0,quote_micros=0,settlement_status='zero_value',payer_kind=CASE WHEN credential_ownership='own' THEN 'none' ELSE payer_kind END,payee_kind=CASE WHEN credential_ownership='own' THEN 'none' ELSE payee_kind END WHERE status IS NULL AND (? IS NULL OR request_id=?)")
        .bind(now).bind(now).bind(now).bind(code).bind(message).bind(source).bind(completion).bind(completion).bind(http_status).bind(id).bind(id).execute(&mut *conn).await?;
    Ok(())
}

// PHOSPHORUS_V1:16 → 128。FNOS 实测每批一次提交,16 条/批在 3000 在飞下
// 提交次数成为吞吐瓶颈;128 条摊薄提交与 savepoint 开销,队列深 16_384。
const BATCH_LIMIT: usize = 128;

async fn write_batch(pool: &SqlitePool, batch: Vec<Message>) {
    let (mut writes, acks): (Vec<_>, Vec<_>) =
        batch.into_iter().map(|msg| (msg.write, msg.ack)).unzip();
    let mut results = Vec::with_capacity(writes.len());
    let committed = async {
        if writes.len() == 1 {
            write_once(pool, writes.pop().unwrap()).await?;
            results.push(Ok(()));
            return Ok(());
        }
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        for write in writes {
            let mut savepoint = tx.begin().await?;
            let result = write_tx(&mut savepoint, write).await;
            if result.is_ok() {
                savepoint.commit().await?;
            } else {
                savepoint.rollback().await?;
            }
            results.push(result.map_err(|e| e.to_string()));
        }
        tx.commit().await
    }
    .await
    .map_err(|e: sqlx::Error| e.to_string());
    let mut results = results.into_iter();
    for ack in acks {
        // A savepoint release is not durable; every acknowledgement waits for the outer commit.
        let result = match &committed {
            Ok(()) => results.next().unwrap(),
            Err(error) => Err(error.clone()),
        };
        if let Some(ack) = ack {
            let _ = ack.send(result);
        } else if let Err(error) = result {
            tracing::error!(%error, "call cancellation write failed; startup recovery retains the accepted row");
        }
    }
}

async fn write_once(pool: &SqlitePool, write: Write) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    write_tx(&mut tx, write).await?;
    tx.commit().await
}

async fn write_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    write: Write,
) -> Result<(), sqlx::Error> {
    match write {
        Write::Begin(b) => {
            // WO-150 T4(业主令①):client_key 名称键退役 —— UA 原串即事实源。
            // 业主令③：受理 = 请求中（不是排队中）；queued 只在真实容量等待时写。
            sqlx::query("INSERT INTO call_logs(request_id,record_type,attempt_no,phase,status,started_at,started_at_source,created_at,user_id,caller_user_id,api_key_id,caller_api_key_id,stream,request_path,client_ip,user_agent,reasoning_effort) VALUES(?,'consumption',0,'requesting',NULL,?,'captured',?,?,?,?,?,?,?,?,?,?)")
                .bind(&b.request_id).bind(b.started_at).bind(b.started_at).bind(&b.user_id).bind(&b.user_id).bind(b.api_key_id).bind(b.api_key_id).bind(i64::from(b.stream)).bind(b.request_path).bind(b.client_ip).bind(&b.user_agent).bind(b.reasoning_effort)
                .execute(&mut **tx).await?;
        }
        Write::Transition(id, phase, vm) => {
            let n = sqlx::query("UPDATE call_logs SET phase=?,virtual_model_id=COALESCE(?,virtual_model_id) WHERE request_id=? AND status IS NULL")
                .bind(phase.as_str()).bind(vm).bind(&id).execute(&mut **tx).await?.rows_affected();
            if let Some(vm) = vm {
                sqlx::query("UPDATE call_logs SET billing_mode=(SELECT pricing_mode FROM virtual_models WHERE id=?1),multiplier_ppm=(SELECT sale_multiplier_ppm FROM virtual_models WHERE id=?1),price_version_id=(SELECT price_version_id FROM virtual_models WHERE id=?1),rate_input_micros=(SELECT input_price FROM virtual_models WHERE id=?1),rate_output_micros=(SELECT output_price FROM virtual_models WHERE id=?1),rate_cache_read_micros=(SELECT cache_price FROM virtual_models WHERE id=?1),rate_cache_write_micros=(SELECT cache_write_price FROM virtual_models WHERE id=?1) WHERE request_id=?2 AND record_type='consumption' AND status IS NULL")
                    .bind(vm).bind(&id).execute(&mut **tx).await?;
            }
            if n == 0 {
                return Err(sqlx::Error::Protocol("request no longer active".into()));
            }
        }
        Write::Attempt(id, who) => {
            // UNTRITRIUM 批3R(Q7):upstream_path 随尝试开站与 endpoint_id 同批落库
            // (出站端点路径真值;None = 未出站/解析失败,禁伪造)。
            let n = sqlx::query("UPDATE call_logs SET phase='requesting',physical_model_id=?,channel_id=?,credential_id=?,endpoint_id=?,upstream_path=? WHERE request_id=? AND record_type='consumption' AND status IS NULL")
                .bind(who.physical_model_id).bind(who.channel_id).bind(who.credential_id).bind(who.endpoint_id).bind(&who.upstream_path).bind(&id).execute(&mut **tx).await?.rows_affected();
            if n != 1 {
                return Err(sqlx::Error::Protocol("request no longer active".into()));
            }
            let now = hermes_core_primitives::time::now_epoch();
            // WO-150 T1(业主令②③):own 判定前移到选腿时刻 —— 凭证提交者 ==
            // 调用者 ⇒ 自有凭证直呼**不插生产行**(不参与消费/生产交易环节,
            // 终态单行 own);非 own 才落生产行(旧形无条件插入 = 双行根因)。
            let caller: Option<String> =
                sqlx::query_scalar::<_, Option<String>>(
                    "SELECT user_id FROM call_logs WHERE request_id=? AND record_type='consumption' AND status IS NULL",
                )
                .bind(&id)
                .fetch_optional(&mut **tx)
                .await?
                .flatten();
            let own = who.producer_user_id.is_some() && who.producer_user_id == caller;
            // WO-156 D11:归属在**选腿时刻**即定型(进行时列表同刻可见)——
            // 旧形态等到结算才写列,进行时恒 consumed,完成后才变 called = 本末倒置。
            // 每次尝试按当次凭证提交者改判;终态仍由结算值覆盖(幂等)。
            sqlx::query(
                "UPDATE call_logs SET credential_ownership = ? \
                 WHERE request_id = ? AND record_type = 'consumption' AND status IS NULL",
            )
            .bind(if own { "own" } else { "other" })
            .bind(&id)
            .execute(&mut **tx)
            .await?;
            if !own {
                sqlx::query("INSERT INTO call_logs(request_id,record_type,attempt_no,phase,status,started_at,started_at_source,created_at,user_id,caller_user_id,caller_api_key_id,virtual_model_id,physical_model_id,channel_id,credential_id,endpoint_id,upstream_path,stream,request_path,client_ip,user_agent,reasoning_effort,billing_mode,multiplier_ppm,price_version_id,rate_input_micros,rate_output_micros,rate_cache_read_micros,rate_cache_write_micros,payer_kind,payee_kind) SELECT request_id,'production',(SELECT COALESCE(MAX(attempt_no),0)+1 FROM call_logs WHERE request_id=? AND record_type='production'),'requesting',NULL,?,'captured',?,?,caller_user_id,caller_api_key_id,virtual_model_id,?,?,?,?,upstream_path,stream,request_path,client_ip,user_agent,reasoning_effort,billing_mode,multiplier_ppm,price_version_id,rate_input_micros,rate_output_micros,rate_cache_read_micros,rate_cache_write_micros,'platform',? FROM call_logs WHERE request_id=? AND record_type='consumption' AND status IS NULL")
                .bind(&id).bind(now).bind(now).bind(&who.producer_user_id)
                .bind(who.physical_model_id).bind(who.channel_id).bind(who.credential_id).bind(who.endpoint_id)
                .bind(if who.producer_user_id.is_some() { "user" } else { "platform" }).bind(&id).execute(&mut **tx).await?;
            }
        }
        Write::Outcome(
            id,
            _who,
            matched,
            up_status,
            gw_status,
            failure,
            client_message,
            detail,
            elapsed_ms,
        ) => {
            // Successful stream attempts remain active until a protocol terminal is proven.
            if matched {
                sqlx::query("UPDATE call_logs SET upstream_status=?,http_status=? WHERE request_id=? AND record_type='production' AND status IS NULL").bind(up_status).bind(gw_status).bind(&id).execute(&mut **tx).await?;
                let now = hermes_core_primitives::time::now_epoch();
                // 撮合 = 请求 ↔ 响应，与方向/凭证所有者无关。成功的非 own 腿从
                // production 行落 matched；own 腿没有 production 行，从 consumption
                // 行续号落 matched。两臂均幂等，finalize 的补行不会重复。
                sqlx::query("INSERT INTO call_matches(request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,producer_user_id,upstream_status,outcome,failure_class,error_detail,started_at,elapsed_ms,created_at) SELECT request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,user_id,?,'matched',NULL,NULL,started_at,?,? FROM call_logs WHERE request_id=? AND record_type='production' AND status IS NULL ON CONFLICT(request_id,attempt_no) DO NOTHING")
                    .bind(up_status).bind(elapsed_ms).bind(now).bind(&id).execute(&mut **tx).await?;
                sqlx::query("INSERT INTO call_matches(request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,producer_user_id,upstream_status,outcome,failure_class,error_detail,started_at,elapsed_ms,created_at) SELECT c.request_id,(SELECT COALESCE(MAX(m.attempt_no),-1)+1 FROM call_matches m WHERE m.request_id=c.request_id),c.virtual_model_id,c.physical_model_id,c.channel_id,c.endpoint_id,c.credential_id,c.caller_user_id,?,'matched',NULL,NULL,c.started_at,?,? FROM call_logs c WHERE c.request_id=? AND c.record_type='consumption' AND c.status IS NULL AND c.credential_ownership='own' AND NOT EXISTS (SELECT 1 FROM call_logs p WHERE p.request_id=c.request_id AND p.record_type='production') ON CONFLICT(request_id,attempt_no) DO NOTHING")
                    .bind(up_status).bind(elapsed_ms).bind(now).bind(&id).execute(&mut **tx).await?;
            } else {
                let now = hermes_core_primitives::time::now_epoch();
                sqlx::query("INSERT INTO call_matches(request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,producer_user_id,upstream_status,outcome,failure_class,error_detail,started_at,elapsed_ms,created_at) SELECT request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,user_id,?,'failed',?,?,started_at,?,? FROM call_logs WHERE request_id=? AND record_type='production' AND status IS NULL")
                    .bind(up_status).bind(&failure).bind(detail.as_ref().map(|s| s.chars().take(512).collect::<String>())).bind(elapsed_ms).bind(now).bind(&id).execute(&mut **tx).await?;
                let error_code = match failure.as_deref() {
                    Some("envelope_unrecognized") => "upstream_envelope_unrecognized",
                    Some("transport") => "upstream_transport",
                    Some("parse") => "upstream_parse",
                    Some("build_request") => "driver_build_request",
                    Some("unsupported") => "driver_unsupported",
                    // UNBITRIUM_V1 D4(业主令⑨):billing 单列码(成功率分母扣除位)。
                    Some("billing") => "upstream_billing",
                    // UNTRIHEXIUM_V1 令⑬:quota 单列码(取证 2026-11-19:匿名档
                    // 上游免费额度失败全桶 = 429 FreeUsageLimitError,旧泛码
                    // 不可读,业主误读为「非官方客户端」)。
                    Some("quota") => "upstream_quota_exhausted",
                    Some("upstream_rejected") | Some("unknown") => "upstream_error",
                    _ => "upstream_error",
                };
                let source = match failure.as_deref() {
                    Some("build_request" | "unsupported") => "driver",
                    Some("transport") => "platform",
                    _ => "upstream",
                };
                let upstream_detail = detail
                    .as_ref()
                    .map(|message| serde_json::json!({ "detail": message }).to_string());
                // UNBITRIUM_V1 D4(业主令⑥):`http_status` = 网关自有状态,
                // `upstream_status` = 上游真实(两列分义,TERMS §25 同律);
                // `error_message` = 网关固定文案(用户面可见),上游原文只住
                // `upstream_detail`(管理端)。
                sqlx::query("UPDATE call_logs SET phase=NULL,status=0,finished_at=?,created_at=?,upstream_status=?,http_status=?,error_code=?,error_message=?,error_source=?,upstream_detail=?,usage_estimated=1,list_micros=0,quote_micros=0,settlement_status='zero_value' WHERE request_id=? AND record_type='production' AND status IS NULL")
                    .bind(now).bind(now).bind(up_status).bind(gw_status).bind(error_code).bind(client_message).bind(source).bind(upstream_detail).bind(&id).execute(&mut **tx).await?;
                sqlx::query("UPDATE call_logs SET phase='retrying' WHERE request_id=? AND record_type='consumption' AND status IS NULL").bind(&id).execute(&mut **tx).await?;
                // WO-150 T1(业主令②③):own 单行形的失败尝试轨迹 —— 消费行即尝试行
                // (凭证提交者==调用者判 own);生产行不存在。NOT EXISTS 防旧形双轨;
                // attempt_no 取轨迹流水续号(多腿 own 失败不撞 UNIQUE)。
                sqlx::query("INSERT INTO call_matches(request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,producer_user_id,upstream_status,outcome,failure_class,error_detail,started_at,elapsed_ms,created_at) SELECT c.request_id,(SELECT COALESCE(MAX(m.attempt_no),-1)+1 FROM call_matches m WHERE m.request_id=c.request_id),c.virtual_model_id,c.physical_model_id,c.channel_id,c.endpoint_id,c.credential_id,c.caller_user_id,?,'failed',?,?,c.started_at,?,? FROM call_logs c WHERE c.request_id=? AND c.record_type='consumption' AND c.status IS NULL AND EXISTS (SELECT 1 FROM provider_credentials pc WHERE pc.channel_credential_id=c.credential_id AND pc.submitter_user_id=c.caller_user_id) AND NOT EXISTS (SELECT 1 FROM call_logs p WHERE p.request_id=c.request_id AND p.record_type='production')")
                    .bind(up_status).bind(&failure).bind(detail.as_ref().map(|s| s.chars().take(512).collect::<String>())).bind(elapsed_ms).bind(now).bind(&id).execute(&mut **tx).await?;
            }
        }
        Write::Finalize(record) => {
            finalize_tx(tx, *record).await?;
        }
        Write::Cancel(id) => {
            interrupt(tx, Some(&id), "client_disconnected", None).await?;
        }
        Write::CancelUsage(id, usage) => {
            interrupt(tx, Some(&id), "client_disconnected", Some(usage)).await?;
        }
        Write::Shutdown => {
            interrupt(tx, None, "interrupted", None).await?;
        }
        Write::Flush => {}
    }
    Ok(())
}

async fn finalize_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    mut record: UsageRecord,
) -> Result<(), sqlx::Error> {
    let start: Option<i64> = sqlx::query_scalar("SELECT started_at FROM call_logs WHERE request_id=? AND record_type='consumption' AND status IS NULL").bind(&record.request_id).fetch_optional(&mut **tx).await?;
    let Some(start) = start else {
        // UNTRIHEXIUM 令⑪:无在途消费记录 = 请求半途夭折 ⇒ 冻结零额释放
        // (幂等:已消费/无冻结皆零作用)
        hermes_router_commerce::wallet::settle_hold_tx(tx, &record.request_id, 0).await?;
        return Ok(());
    };
    // ALLMODAL/TELLURIUM H1.1:视频建单与扣款同事务 —— 插入失败则整单回滚,
    // 不会出现「有任务无账」或「有账无任务」。
    if let Some(task) = record.video_task.take() {
        crate::db::video_tasks::insert_tx(tx, &task).await?;
    }
    let attempt = sqlx::query("SELECT attempt_no,started_at,endpoint_id,user_id,upstream_status FROM call_logs WHERE request_id=? AND record_type='production' AND status IS NULL ORDER BY attempt_no DESC LIMIT 1")
        .bind(&record.request_id).fetch_optional(&mut **tx).await?;
    // UNPENTSEPTIUM_V1(WO-155 D4/T3):归属由受理链定型(`credential_ownership`)。
    // 失败终态经 `error_record` 构造时没有任何成功腿，旧形态硬编码 other，UPSERT
    // 又会覆盖选腿时写入的 own ⇒「调用模型」失败被归入消费模型。这里用最后尝试
    // 的凭证提交者与调用者比对，仅对错误行补定归属。
    if record.status == UsageStatus::Error
        && record.credential_ownership != hermes_router_usage_sqlite::CredentialOwnership::Own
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
                record.credential_ownership = hermes_router_usage_sqlite::CredentialOwnership::Own;
            }
        }
    }
    // own = 自有凭证直呼，零账务腿/零计费。
    let own = record.credential_ownership == hermes_router_usage_sqlite::CredentialOwnership::Own;
    let billable = !own
        && record.status == UsageStatus::Success
        && (record.billing_mode == "per_request"
            || record.usage_estimated == 0
            // UNQUADPENTIUM_V1 令⑤(业主裁决):估算用量计费开关(缺省开)。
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
    // 业主令②③：自有凭证直呼**只是调用模型**——不产生结算意图、不投影
    // 任何账务归属；金额为零，payer/payee 均为 none（零值状态仅作闭集占位，
    // 不新增 DB CHECK 值，避免重建 call_logs 表）。
    if own {
        record.settlement_status = "zero_value";
        record.payer_kind = "none";
        record.payee_kind = "none";
    } else {
        // CALL_LEDGER_DECOUPLE_V1: the request transaction never touches the
        // wallet/ledger. It writes one durable intent; the settlement worker owns
        // every money movement in its own transaction.
        let intent = crate::usage::settlement::ChargeIntent {
            request_id: record.request_id.clone(),
            user_id: record.user_id.clone(),
            virtual_model_id: record.virtual_model_id,
            total_tokens: record.total_tokens,
            sale_quote_micros: record.sale_quote_micros,
            payer_kind: record.payer_kind.to_string(),
            payee_kind: record.payee_kind.to_string(),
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
        let payload = serde_json::to_string(&intent)
            .map_err(|e| sqlx::Error::Protocol(format!("settlement intent encode failed: {e}")))?;
        hermes_router_commerce::settlement::enqueue_tx(
            tx,
            hermes_router_commerce::settlement::NewIntent {
                event_id: &record.request_id,
                event_type: "usage_charge",
                subject_user_id: &record.user_id,
                amount_micros: if billable {
                    record.sale_quote_micros.max(0)
                } else {
                    0
                },
                payload: &payload,
                now: record.created_at,
            },
        )
        .await?;
        record.settlement_status = "unsettled";
    }
    let id = record.request_id.clone();
    let purchase_multiplier = record.purchase_multiplier_ppm;
    let finished = record.created_at;
    if own {
        // WO-150 T1 + T3:own 请求**只留一条调用记录** —— 残留的生产行只可能是
        // 更早的失败尝试(零资金、轨迹已在 call_matches),随单行化删除
        //(混合 failover(他人腿失败→own 腿成功)也收敛为单行)。
        // 类型不再改判:own 行自受理起就是 consumption + 归属 own。
        sqlx::query("DELETE FROM call_logs WHERE request_id=? AND record_type='production'")
            .bind(&id)
            .execute(&mut **tx)
            .await?;
    }
    let (mut logs, matches) = map_record(record);
    logs[0].started_at = start;
    logs[0].started_at_source = "captured".into();
    if let Some(a) = attempt.as_ref().filter(|_| !own) {
        let mut prod = logs.get(1).cloned().unwrap_or_else(|| logs[0].clone());
        // WO-155 T3:尝试行恒为账务腿(production);own 单行化后本块不执行。
        prod.record_type = RecordType::Production;
        prod.attempt_no = Some(a.try_get("attempt_no")?);
        prod.started_at = a.try_get("started_at")?;
        prod.user_id = a
            .try_get::<Option<String>, _>("user_id")?
            .unwrap_or_default();
        prod.api_key_id = None;
        prod.list_micros = logs[0].list_micros;
        prod.multiplier_ppm = purchase_multiplier;
        prod.quote_micros = cost;
        prod.upstream_status = a.try_get("upstream_status")?;
        // UNBITRIUM_V1 D4(业主令⑥):生产行 `http_status` = 网关自有状态
        // (与消费行同源),`upstream_status` = 上游真实 —— 两列分义不回退。
        prod.http_status = logs[0].http_status;
        prod.payer_kind = "platform".into();
        if logs.len() > 1 {
            logs[1] = prod;
        } else {
            logs.push(prod);
        }
    } else {
        logs.truncate(1);
    }
    for log in &logs {
        hermes_router_usage_sqlite::call_logs::insert_row(
            tx,
            log,
            &crate::usage::SqliteAttributionExistence,
        )
        .await?;
    }
    hermes_router_usage_sqlite::call_matches::insert_matches_tx(tx, &matches).await?;
    sqlx::query("INSERT INTO call_matches(request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,producer_user_id,upstream_status,outcome,failure_class,error_detail,started_at,elapsed_ms,created_at) SELECT request_id,attempt_no,virtual_model_id,physical_model_id,channel_id,endpoint_id,credential_id,user_id,upstream_status,CASE WHEN status=1 THEN 'matched' ELSE 'failed' END,error_code,error_message,started_at,COALESCE(latency_ms,MAX(0,?-started_at)*1000),? FROM call_logs WHERE request_id=? AND (record_type='production' OR (record_type='consumption' AND credential_ownership='own')) AND attempt_no=? ON CONFLICT(request_id,attempt_no) DO NOTHING")
        .bind(finished).bind(finished).bind(id).bind(attempt.as_ref().map(|a|a.get::<i64,_>("attempt_no")).unwrap_or(0)).execute(&mut **tx).await?;
    Ok(())
}

fn map_record(record: UsageRecord) -> (Vec<CallLog>, Vec<CallMatchRow>) {
    let UsageRecord {
        request_id,
        user_id,
        credential_ownership,
        bill_estimated: _,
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
        settlement_status: _,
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
        settlement_ref: None,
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
        stream,
        reasoning_effort: reasoning_effort.clone(),
        upstream_detail: upstream_detail.clone(),
        payer_kind: payer_kind.to_string(),
        payee_kind: payee_kind.to_string(),
        settlement_status: "unsettled".into(),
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
        settlement_ref: None,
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
        http_status: if status == Outcome::SUCCESS {
            Some(200)
        } else {
            upstream_status
        },
        upstream_request_id,
        // WO-118 令⑩(业主 2026-11-08 拍板):记录层全部明文、不污染数据库 —— 生产行
        // 落端点与调用方 IP 真值(WO-113 的「生产行不带消费方身份」由记录层改判为
        // API 分层脱敏:管理端明文,用户面掩码;UA 维持退役,令文未点名)。
        request_path: request_path.clone(),
        stream,
        reasoning_effort,
        upstream_detail,
        client_ip: client_ip.clone(),
        user_agent: String::new(),
        // 令②③:生产者只与平台交易(平台付款、生产者收款)
        payer_kind: "platform".to_string(),
        payee_kind: "user".to_string(),
        settlement_status: "unsettled".into(),
        price_version_id,
        created_at: TimeStamp(created_at),
    };
    // 收购倍率快照用于历史复算;生产行 quote 已由报价单点算好。
    debug_assert!(purchase_multiplier_ppm >= 0);
    (vec![consumption, production], match_rows)
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use std::time::Duration;

    fn begin(id: &str, user_id: &str) -> Write {
        Write::Begin(InflightBegin {
            request_id: id.into(),
            user_id: user_id.into(),
            api_key_id: None,
            started_at: hermes_core_primitives::time::now_epoch(),
            client_ip: String::new(),
            user_agent: String::new(),
            stream: false,
            request_path: "/v1/chat/completions".into(),
            reasoning_effort: None,
        })
    }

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

    fn message(write: Write) -> (Message, oneshot::Receiver<UsageResult>) {
        let (ack, rx) = oneshot::channel();
        (
            Message {
                write,
                ack: Some(ack),
            },
            rx,
        )
    }

    fn sink(pool: &SqlitePool) -> SqliteUsageSink {
        SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
            pool.clone(),
            Arc::new(crate::usage::SqliteAttributionExistence),
            100,
            1,
            1,
        )))
    }

    /// 夹具注资:用户钱包 + 账本 USER_WALLET 腿(平台无独立钱包)。
    async fn fund(pool: &SqlitePool, user: &str, micros: i64) {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        hermes_router_commerce::wallet::adjust_with_ledger_tx(
            &mut tx,
            user,
            micros,
            "topup",
            "batch test funding",
            None,
            hermes_router_commerce::wallet::LedgerTxnType::Adjustment,
            "wallet_adjust",
            "PLATFORM_EQUITY",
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
        for id in ["video-ok", "video-bad"] {
            write_once(&pool, begin(id, &user)).await.unwrap();
            assert!(
                hermes_router_commerce::wallet::place_hold(
                    &pool,
                    &user,
                    id,
                    100,
                    900,
                    TimeStamp::now(),
                )
                .await
                .unwrap()
                .placed
            );
        }

        // 反例:任务行插入失败 ⇒ 扣款/终态/冻结释放全部回滚。
        sqlx::query("CREATE TRIGGER reject_video_task BEFORE INSERT ON video_tasks WHEN NEW.request_id='video-bad' BEGIN SELECT RAISE(ABORT,'test video rollback'); END")
            .execute(&pool).await.unwrap();
        let mut bad = record("video-bad", &user);
        bad.video_task = Some(video_task("video-bad", &user));
        let (msg, ack) = message(Write::Finalize(Box::new(bad)));
        write_batch(&pool, vec![msg]).await;
        assert!(ack.await.unwrap().is_err());
        let tasks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM video_tasks")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(tasks, 0, "failed task insert must roll back with the bill");
        let charges: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE kind='usage'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(charges, 0, "failed task insert must roll back the charge");
        let state: String =
            sqlx::query_scalar("SELECT state FROM wallet_holds WHERE request_id='video-bad'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(state, "held");
        let status: (Option<i64>, String) =
            sqlx::query_as("SELECT status,phase FROM call_logs WHERE request_id='video-bad'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, (None, "requesting".into()));

        // 正例:任务行先与调用事实同事务提交,结算由异步 worker 在后续事务完成。
        let mut ok = record("video-ok", &user);
        ok.video_task = Some(video_task("video-ok", &user));
        let (msg, ack) = message(Write::Finalize(Box::new(ok)));
        write_batch(&pool, vec![msg]).await;
        ack.await.unwrap().unwrap();
        crate::usage::settlement::drain(&pool).await.unwrap();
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
    async fn failed_finalize_rolls_back_only_its_intent_and_logs() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        // UNTRITRIUM_V1 D1:夹具注资不破坏守恒 —— 平台先收注资再出账给用户。
        fund(&pool, &user, 1_000).await;
        for id in ["before", "rejected", "after", "failure", "estimated"] {
            write_once(&pool, begin(id, &user)).await.unwrap();
            assert!(
                hermes_router_commerce::wallet::place_hold(
                    &pool,
                    &user,
                    id,
                    100,
                    900,
                    TimeStamp::now(),
                )
                .await
                .unwrap()
                .placed
            );
        }
        sqlx::query("CREATE TRIGGER reject_batch_finalize BEFORE UPDATE ON call_logs WHEN NEW.request_id='rejected' AND NEW.status=1 BEGIN SELECT RAISE(ABORT,'test settlement isolation'); END")
            .execute(&pool).await.unwrap();
        let mut failure = record("failure", &user);
        failure.status = UsageStatus::Error;
        let mut estimated = record("estimated", &user);
        estimated.usage_estimated = 1;
        // UNQUADPENTIUM_V1 令⑤:本夹具钉「估算不计费」关态语义(缺省已改计费)。
        estimated.bill_estimated = false;
        let records = [
            record("before", &user),
            record("rejected", &user),
            record("after", &user),
            failure,
            estimated,
        ];
        let (batch, acks): (Vec<_>, Vec<_>) = records
            .into_iter()
            .map(|r| message(Write::Finalize(Box::new(r))))
            .unzip();
        write_batch(&pool, batch).await;
        for (i, ack) in acks.into_iter().enumerate() {
            assert_eq!(ack.await.unwrap().is_ok(), i != 1);
        }
        // CALL_LEDGER_DECOUPLE_V1: the batch wrote intents; drain them before
        // asserting the economy outcome.
        crate::usage::settlement::drain(&pool).await.unwrap();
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
        let rejected: (Option<i64>, String) =
            sqlx::query_as("SELECT status,phase FROM call_logs WHERE request_id='rejected'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(rejected, (None, "requesting".into()));
        let zero: Vec<(i64, i64, String, Option<String>)> = sqlx::query_as("SELECT list_micros,quote_micros,settlement_status,settlement_ref FROM call_logs WHERE request_id IN ('failure','estimated')")
            .fetch_all(&pool).await.unwrap();
        assert_eq!(zero, vec![(0, 0, "zero_value".into(), None); 2]);
        let calls: i64 = sqlx::query_scalar("SELECT SUM(calls) FROM usage_call_rollup_hourly")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(calls, 4);
        let holds: Vec<(String, String, i64, i64)> = sqlx::query_as(
            "SELECT request_id, state, settled_micros, refund_micros FROM wallet_holds ORDER BY request_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            holds,
            vec![
                ("after".into(), "settled".into(), 100, 0),
                ("before".into(), "settled".into(), 100, 0),
                ("estimated".into(), "settled".into(), 0, 100),
                ("failure".into(), "settled".into(), 0, 100),
                ("rejected".into(), "held".into(), 0, 0),
            ],
            "failed finalize must roll back its hold release with its money and call facts"
        );
    }

    #[tokio::test]
    async fn commit_failure_never_acknowledges_released_savepoints() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        sqlx::raw_sql("CREATE TABLE batch_parent(id INTEGER PRIMARY KEY); CREATE TABLE batch_child(parent_id INTEGER REFERENCES batch_parent(id) DEFERRABLE INITIALLY DEFERRED); CREATE TRIGGER defer_batch_failure AFTER INSERT ON call_logs WHEN NEW.request_id='bad-commit' BEGIN INSERT INTO batch_child VALUES (1); END;")
            .execute(&pool).await.unwrap();
        let (batch, acks): (Vec<_>, Vec<_>) = [
            begin("before-commit", &user),
            begin("bad-commit", &user),
            Write::Flush,
        ]
        .into_iter()
        .map(message)
        .unzip();
        write_batch(&pool, batch).await;
        for ack in acks {
            let error = ack.await.unwrap().unwrap_err();
            assert!(error.contains("FOREIGN KEY"), "{error}");
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
        let (single, ack) = message(begin("bad-commit", &user));
        write_batch(&pool, vec![single]).await;
        let error = ack.await.unwrap().unwrap_err();
        assert!(error.contains("FOREIGN KEY"), "{error}");
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            count, 0,
            "the single-message fast path must also roll back a failed commit"
        );
        sqlx::query("CREATE TRIGGER repair_batch_commit AFTER INSERT ON call_logs WHEN NEW.request_id='recovered' BEGIN INSERT INTO batch_parent VALUES (1); END;")
            .execute(&pool).await.unwrap();
        let (batch, acks): (Vec<_>, Vec<_>) = [
            begin("bad-commit", &user),
            begin("recovered", &user),
            Write::Flush,
        ]
        .into_iter()
        .map(message)
        .unzip();
        // The later message repairs the deferred constraint only if both writes share a commit.
        write_batch(&pool, batch).await;
        for ack in acks {
            ack.await.unwrap().unwrap();
        }
        let committed: Vec<String> =
            sqlx::query_scalar("SELECT request_id FROM call_logs ORDER BY request_id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(committed, ["bad-commit", "recovered"]);
    }

    #[tokio::test]
    async fn queued_fifo_flush_and_shutdown_drain_with_outstanding_permit() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        // Hold the sole connection so the full queue is ready before startup recovery completes.
        let connection = pool.acquire().await.unwrap();
        let sink = sink(&pool);
        let permit = sink.tx.clone().reserve_owned().await.unwrap();
        let mut acks = Vec::new();
        let mut writes: Vec<_> = (0..BATCH_LIMIT + 2)
            .map(|i| begin(&format!("active-{i}"), &user))
            .collect();
        writes.extend([
            begin("cancelled", &user),
            Write::Cancel("cancelled".into()),
            Write::Transition("cancelled".into(), InflightState::Matching, None),
            Write::Flush,
            Write::Shutdown,
            begin("late-accepted", &user),
            Write::Flush,
        ]);
        let failed_index = BATCH_LIMIT + 4;
        for write in writes {
            let (msg, ack) = message(write);
            assert!(sink.tx.try_send(msg).is_ok());
            acks.push(ack);
        }
        drop(connection);
        for (i, ack) in acks.into_iter().enumerate() {
            let result = tokio::time::timeout(Duration::from_secs(5), ack)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(result.is_err(), i == failed_index);
        }
        let worker = sink.worker.lock().await.take().unwrap();
        tokio::time::timeout(Duration::from_secs(5), worker)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        drop(permit);
        let cancelled: (i64, String) =
            sqlx::query_as("SELECT status,error_code FROM call_logs WHERE request_id='cancelled'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(cancelled, (0, "client_disconnected".into()));
        let active: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE status IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(active, 0);
        let late: String =
            sqlx::query_scalar("SELECT error_code FROM call_logs WHERE request_id='late-accepted'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(late, "interrupted");
        assert!(sink.flush().await.is_err());
    }

    // UNQUADQUADIUM 令④⑤:终态行必须带明确 HTTP 码;断连径带估算 completion。
    #[tokio::test]
    async fn cancel_usage_writes_http_status_200_and_estimated_completion() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        let (batch, acks): (Vec<_>, Vec<_>) = [
            begin("disc-est", &user),
            Write::CancelUsage(
                "disc-est".into(),
                DeliveredUsage {
                    prompt: 0,
                    completion: 512,
                    estimated: true,
                },
            ),
            Write::Flush,
        ]
        .into_iter()
        .map(message)
        .unzip();
        write_batch(&pool, batch).await;
        for ack in acks {
            ack.await.unwrap().unwrap();
        }
        let row: (i64, Option<i64>, String, i64, i64, i64, String) = sqlx::query_as(
            "SELECT status,http_status,error_code,completion_tokens,total_tokens,usage_estimated,settlement_status FROM call_logs WHERE request_id='disc-est'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row.0, 0, "disconnected row is a failure row");
        assert_eq!(
            row.1,
            Some(200),
            "client disconnect records 200 (established)"
        );
        assert_eq!(row.2, "client_disconnected");
        assert_eq!(row.3, 512, "estimated completion tokens are recorded");
        assert_eq!(row.4, 512, "total = prompt(0) + completion estimate");
        assert_eq!(row.5, 1, "estimate honesty bit");
        assert_eq!(
            row.6, "zero_value",
            "disconnect settles at zero (unchanged)"
        );
    }

    /// 2026-12-12 业主令②:成功响应已建立后客户端断开 ⇒ 已交付用量仍产生
    /// 用户支出（charge intent）与台账金额，不再一刀切 zero_value。
    #[tokio::test]
    async fn cancel_usage_bills_delivered_usage_with_frozen_price_book() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        let (batch, acks): (Vec<_>, Vec<_>) = [begin("disc-billed", &user), Write::Flush]
            .into_iter()
            .map(message)
            .unzip();
        write_batch(&pool, batch).await;
        for ack in acks {
            ack.await.unwrap().unwrap();
        }
        let price_json = r#"{
            "pricing_mode":"per_token",
            "input_price":1000000,
            "output_price":2000000,
            "cache_price":0,
            "cache_write_price":0,
            "price_per_request_micros":0,
            "sale_multiplier_ppm":1000000,
            "purchase_multiplier_ppm":1000000,
            "model_tier":"standard"
        }"#;
        let vid: i64 = sqlx::query_scalar(
            "INSERT INTO price_versions \
             (scope,scope_id,version,price_json,effective_at,created_by,reason,created_at) \
             VALUES ('platform_model',42,1,?,? ,NULL,'test',?) RETURNING id",
        )
        .bind(price_json)
        .bind(0_i64)
        .bind(0_i64)
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE call_logs SET price_version_id=? \
             WHERE request_id='disc-billed'",
        )
        .bind(vid)
        .execute(&pool)
        .await
        .unwrap();

        let (batch, acks): (Vec<_>, Vec<_>) = [
            Write::CancelUsage(
                "disc-billed".into(),
                DeliveredUsage {
                    prompt: 100,
                    completion: 200,
                    estimated: false,
                },
            ),
            Write::Flush,
        ]
        .into_iter()
        .map(message)
        .unzip();
        write_batch(&pool, batch).await;
        for ack in acks {
            ack.await.unwrap().unwrap();
        }
        let row: (i64, i64, i64, String, i64, i64) = sqlx::query_as(
            "SELECT status,list_micros,quote_micros,settlement_status, \
                    prompt_tokens,completion_tokens \
             FROM call_logs WHERE request_id='disc-billed'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row.0, 0, "client disconnect remains a failure row");
        assert!(row.1 > 0, "delivered usage keeps list price");
        assert!(row.2 > 0, "delivered usage keeps sale quote");
        assert_eq!(row.3, "unsettled", "charge intent owns settlement");
        assert_eq!((row.4, row.5), (100, 200));
        let outbox: (String, i64) = sqlx::query_as(
            "SELECT event_type,amount_micros FROM settlement_outbox \
             WHERE event_id='disc-billed'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(outbox.0, "usage_charge");
        assert!(outbox.1 > 0, "charge amount follows the frozen sale quote");
    }

    #[tokio::test]
    async fn bare_cancel_writes_http_status_200() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        let (batch, acks): (Vec<_>, Vec<_>) = [
            begin("disc-bare", &user),
            Write::Cancel("disc-bare".into()),
            Write::Flush,
        ]
        .into_iter()
        .map(message)
        .unzip();
        write_batch(&pool, batch).await;
        for ack in acks {
            ack.await.unwrap().unwrap();
        }
        let row: (Option<i64>, String, i64, i64) = sqlx::query_as(
            "SELECT http_status,error_code,completion_tokens,total_tokens FROM call_logs WHERE request_id='disc-bare'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row.0, Some(200), "bare cancel also records 200");
        assert_eq!(row.1, "client_disconnected");
        assert_eq!(row.2, 0, "no estimate delivered → zero stays (honest bit)");
        assert_eq!(row.3, 0);
    }

    #[tokio::test]
    async fn shutdown_sweep_writes_http_status_503() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        let (batch, acks): (Vec<_>, Vec<_>) =
            [begin("swept", &user), Write::Shutdown, Write::Flush]
                .into_iter()
                .map(message)
                .unzip();
        write_batch(&pool, batch).await;
        for ack in acks {
            ack.await.unwrap().unwrap();
        }
        let row: (Option<i64>, String) =
            sqlx::query_as("SELECT http_status,error_code FROM call_logs WHERE request_id='swept'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(row.0, Some(503), "platform shutdown sweep records 503");
        assert_eq!(row.1, "interrupted");
    }

    #[tokio::test]
    async fn shutdown_returns_while_request_guard_is_still_alive() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let user = crate::tests_support::seed_user(&pool).await;
        let sink = sink(&pool);
        let Write::Begin(begin) = begin("guarded", &user) else {
            unreachable!()
        };
        let guard = sink.begin(begin).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), sink.shutdown())
            .await
            .unwrap()
            .unwrap();
        drop(guard);
        let row: (i64, String, i64) = sqlx::query_as(
            "SELECT status,error_code,quote_micros FROM call_logs WHERE request_id='guarded'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row, (0, "interrupted".into(), 0));
    }
}
