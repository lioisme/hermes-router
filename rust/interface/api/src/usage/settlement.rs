//! Async settlement worker (CALL_LEDGER_DECOUPLE_V1).
//!
//! `finalize_tx` only writes call facts and a durable intent; this worker owns
//! every wallet/ledger write and the once-only call-log projection.

use hermes_router_commerce::settlement as outbox;
use hermes_router_commerce::wallet::{self, Payee, Payer, SettlementRequest};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::time::Duration;

const CLAIM_BATCH: i64 = 64;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ChargeIntent {
    pub request_id: String,
    pub user_id: String,
    pub virtual_model_id: Option<i64>,
    pub total_tokens: i64,
    pub sale_quote_micros: i64,
    /// Snapshot at finalize time; the worker may upgrade it to platform when a
    /// quota card covers the call.
    pub payer_kind: String,
    pub payee_kind: String,
    pub producer: Option<ProducerIntent>,
    pub producer_receivable_micros: i64,
    pub billable: bool,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ProducerIntent {
    pub user_id: String,
    pub quote_micros: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReleaseIntent {
    request_id: String,
}

pub(crate) enum Intent {
    Charge(ChargeIntent),
    Release(String),
}

impl Intent {
    pub(crate) fn from_row(event_type: &str, event_id: &str, payload: &str) -> Option<Self> {
        match event_type {
            "usage_release" => Some(Intent::Release(
                serde_json::from_str::<ReleaseIntent>(payload)
                    .map(|r| r.request_id)
                    .unwrap_or_else(|_| event_id.to_string()),
            )),
            _ => serde_json::from_str(payload).ok().map(Intent::Charge),
        }
    }
}

struct Projection {
    request_id: String,
    status: &'static str,
    payer_kind: &'static str,
    payee_kind: &'static str,
}

/// Drain all currently due intents synchronously. Used by `flush`/`shutdown`
/// and by tests that need a deterministic settled state; production traffic
/// still settles asynchronously.
pub async fn drain(pool: &SqlitePool) -> Result<u64, String> {
    let mut settled = 0u64;
    for _ in 0..100 {
        let now = hermes_core_primitives::time::now_epoch();
        let rows = outbox::claim_batch(pool, now, 256)
            .await
            .map_err(|e| e.to_string())?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            settle_one(pool, row).await;
            settled += 1;
        }
    }
    Ok(settled)
}

/// Spawn the single settlement worker. It is intentionally one task: SQLite
/// has one writer, so batching here is cheaper than concurrent claimers.
pub fn spawn(pool: SqlitePool) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_recover = 0i64;
        loop {
            let now = hermes_core_primitives::time::now_epoch();
            if now - last_recover >= 60 {
                match outbox::recover_stuck(&pool, now - 300, now).await {
                    Ok(0) => {}
                    Ok(n) => tracing::warn!(
                        recovered = n,
                        "settlement intents recovered from a dead worker"
                    ),
                    Err(e) => tracing::error!(error = %e, "settlement recovery failed"),
                }
                last_recover = now;
            }
            let mut worked = false;
            let claimed = match outbox::claim_batch(&pool, now, CLAIM_BATCH).await {
                Ok(rows) => rows,
                Err(e) => {
                    tracing::error!(error = %e, "settlement claim failed");
                    Vec::new()
                }
            };
            for intent in claimed {
                worked = true;
                settle_one(&pool, intent).await;
            }
            if !worked {
                match outbox::claim_unprojected(&pool, now, CLAIM_BATCH).await {
                    Ok(rows) => {
                        for intent in rows {
                            worked = true;
                            settle_one(&pool, intent).await;
                        }
                    }
                    Err(e) => tracing::error!(error = %e, "settlement projection claim failed"),
                }
            }
            if !worked {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    })
}

async fn settle_one(pool: &SqlitePool, claimed: outbox::ClaimedIntent) {
    let now = hermes_core_primitives::time::now_epoch();
    match settle_in_tx(pool, &claimed, now).await {
        Ok(projection) => {
            if let Some(p) = projection {
                let projected = hermes_router_usage_sqlite::call_logs::project_settlement(
                    pool,
                    &p.request_id,
                    p.status,
                    p.payer_kind,
                    p.payee_kind,
                )
                .await;
                match projected {
                    Ok(0) => {
                        // Row already terminal or already projected; nothing to heal.
                        let _ = outbox::mark_projected(pool, claimed.id, now).await;
                    }
                    Ok(_) => {
                        let _ = outbox::mark_projected(pool, claimed.id, now).await;
                    }
                    Err(e) => {
                        tracing::error!(error = %e, request_id = %p.request_id, "settlement projection failed; will retry");
                        let _ = outbox::release_unprojected(pool, claimed.id, now).await;
                    }
                }
            } else {
                let _ = outbox::mark_projected(pool, claimed.id, now).await;
            }
        }
        Err(error) => {
            let status = outbox::retry(pool, claimed.id, claimed.attempts, &error, now).await;
            match status {
                Ok("dead") => tracing::error!(
                    request_id = %claimed.event_id,
                    error = %error,
                    "settlement intent parked as dead"
                ),
                Ok(_) => tracing::warn!(
                    request_id = %claimed.event_id,
                    attempts = claimed.attempts,
                    error = %error,
                    "settlement intent retry scheduled"
                ),
                Err(e) => tracing::error!(error = %e, "settlement retry bookkeeping failed"),
            }
        }
    }
}

async fn settle_in_tx(
    pool: &SqlitePool,
    claimed: &outbox::ClaimedIntent,
    now: i64,
) -> Result<Option<Projection>, String> {
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| e.to_string())?;
    let projection =
        match Intent::from_row(&claimed.event_type, &claimed.event_id, &claimed.payload) {
            Some(Intent::Release(request_id)) => {
                wallet::settle_hold_tx(&mut tx, &request_id, 0)
                    .await
                    .map_err(|e| e.to_string())?;
                None
            }
            Some(Intent::Charge(p)) => settle_charge(&mut tx, &p, now).await?,
            None => return Err("malformed settlement intent".into()),
        };
    outbox::complete_tx(&mut tx, claimed.id, now)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(projection)
}

async fn settle_charge(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    p: &ChargeIntent,
    now: i64,
) -> Result<Option<Projection>, String> {
    if !p.billable {
        wallet::settle_hold_tx(&mut *tx, &p.request_id, 0)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(Some(Projection {
            request_id: p.request_id.clone(),
            status: "zero_value",
            payer_kind: "user",
            payee_kind: "platform",
        }));
    }
    // Replays must not consume a second quota card; the money movement itself
    // is idempotent inside settle_usage_tx.
    let already_settled: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM wallet_transactions \
         WHERE kind = 'usage' AND ref_id = ? AND user_id = ?)",
    )
    .bind(&p.request_id)
    .bind(&p.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    // Full card coverage makes the platform the payer; the ledger does not
    // retain that flag on replay, so read the card ledger's covered amount.
    let card_covered: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT covered_micros FROM quota_card_usage WHERE request_id = ?), 0)",
    )
    .bind(&p.request_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    let mut covered_micros = 0i64;
    let mut card_payer = false;
    if !already_settled && p.payer_kind == "user" && p.sale_quote_micros > 0 && p.total_tokens > 0 {
        if let Some(vm_id) = p.virtual_model_id.filter(|id| *id > 0) {
            if let Some(pick) =
                hermes_router_reward::eligible_card_tx(&mut *tx, &p.user_id, vm_id, p.created_at)
                    .await
                    .map_err(|e| e.to_string())?
            {
                let tokens = pick.remaining.min(p.total_tokens);
                let covered =
                    (p.sale_quote_micros as i128 * tokens as i128 / p.total_tokens as i128) as i64;
                let covered = covered.clamp(0, p.sale_quote_micros);
                if covered > 0
                    && hermes_router_reward::consume_tx(
                        &mut *tx,
                        pick,
                        &p.request_id,
                        vm_id,
                        tokens,
                        covered,
                        p.created_at,
                    )
                    .await
                    .map_err(|e| e.to_string())?
                {
                    covered_micros = covered;
                    card_payer = covered == p.sale_quote_micros;
                }
            }
        }
    }
    let payer = if card_payer || p.payer_kind == "platform" {
        Payer::Platform
    } else {
        Payer::User
    };
    let platform_covered = if payer == Payer::User {
        covered_micros
    } else {
        0
    };
    let payee = if p.producer.is_some() {
        Payee::Producer
    } else {
        Payee::Platform
    };
    let producer_cost = p
        .producer
        .as_ref()
        .map(|producer| producer.quote_micros)
        .unwrap_or(p.producer_receivable_micros)
        .max(0);
    let out = wallet::settle_usage_tx(
        &mut *tx,
        SettlementRequest {
            user_id: &p.user_id,
            request_id: &p.request_id,
            chargeable_micros: p.sale_quote_micros,
            payer,
            payee,
            producer_user_id: p
                .producer
                .as_ref()
                .map(|producer| producer.user_id.as_str()),
            producer_receivable_micros: producer_cost,
            platform_covered_micros: platform_covered,
            now: hermes_core_data::TimeStamp(p.created_at),
        },
    )
    .await
    .map_err(|e| e.to_string())?;
    wallet::settle_hold_tx(&mut *tx, &p.request_id, out.charged_micros.max(0))
        .await
        .map_err(|e| e.to_string())?;
    // Replays derive the original payer from the ledger outcome: a platform
    // subsidy or full card coverage means the platform paid.
    let paid_by_platform = payer == Payer::Platform
        || out.subsidy_micros > 0
        || (p.sale_quote_micros > 0
            && (out.covered_micros >= p.sale_quote_micros || card_covered >= p.sale_quote_micros));
    let final_payer = if paid_by_platform {
        Payer::Platform
    } else {
        Payer::User
    };
    let status =
        wallet::settlement_status(final_payer, payee, p.sale_quote_micros, out.unbilled_micros);
    let _ = now;
    Ok(Some(Projection {
        request_id: p.request_id.clone(),
        status,
        payer_kind: if final_payer == Payer::Platform {
            "platform"
        } else {
            "user"
        },
        payee_kind: if p.producer.is_some() {
            "user"
        } else {
            "platform"
        },
    }))
}
