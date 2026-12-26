//! Request-final settlement: the only money write for a model call.
//!
//! `finalize_tx` calls this inside the same transaction as the immutable call
//! facts. There is no queue, worker, hold, projection, retry or replay state.

use hermes_router_commerce::wallet::{self, Payee, Payer, SettlementRequest};
use sqlx::SqliteConnection;

#[derive(Debug)]
pub(crate) struct ChargeIntent {
    pub request_id: String,
    pub user_id: String,
    pub virtual_model_id: Option<i64>,
    pub total_tokens: i64,
    pub sale_quote_micros: i64,
    pub payer_kind: String,
    pub producer: Option<ProducerIntent>,
    pub producer_receivable_micros: i64,
    pub billable: bool,
    pub created_at: i64,
}

#[derive(Debug)]
pub(crate) struct ProducerIntent {
    pub user_id: String,
    pub quote_micros: i64,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Projection {
    pub status: &'static str,
    pub ledger_written: bool,
    pub payer_kind: &'static str,
    pub payee_kind: &'static str,
}

/// Settle one call inside the caller's transaction. Re-running for the same
/// `request_id` returns the existing wallet outcome and never charges twice.
pub(crate) async fn settle_charge_tx(
    conn: &mut SqliteConnection,
    p: &ChargeIntent,
) -> Result<Projection, sqlx::Error> {
    if !p.billable {
        return Ok(Projection {
            status: "zero_value",
            ledger_written: false,
            payer_kind: "user",
            payee_kind: "platform",
        });
    }

    let already_settled: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM wallet_transactions \
         WHERE kind = 'usage' AND ref_id = ? AND user_id = ?)",
    )
    .bind(&p.request_id)
    .bind(&p.user_id)
    .fetch_one(&mut *conn)
    .await?;

    let card_covered: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT covered_micros FROM quota_card_usage WHERE request_id = ?), 0)",
    )
    .bind(&p.request_id)
    .fetch_one(&mut *conn)
    .await?;

    let mut covered_micros = 0i64;
    let mut card_payer = false;
    if !already_settled && p.payer_kind == "user" && p.sale_quote_micros > 0 && p.total_tokens > 0 {
        if let Some(vm_id) = p.virtual_model_id.filter(|id| *id > 0) {
            if let Some(pick) =
                hermes_router_reward::eligible_card_tx(&mut *conn, &p.user_id, vm_id, p.created_at)
                    .await?
            {
                let tokens = pick.remaining.min(p.total_tokens);
                let covered =
                    (p.sale_quote_micros as i128 * tokens as i128 / p.total_tokens as i128) as i64;
                let covered = covered.clamp(0, p.sale_quote_micros);
                if covered > 0
                    && hermes_router_reward::consume_tx(
                        &mut *conn,
                        pick,
                        &p.request_id,
                        vm_id,
                        tokens,
                        covered,
                        p.created_at,
                    )
                    .await?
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
        &mut *conn,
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
    .await?;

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
    Ok(Projection {
        status,
        ledger_written: out.ledger_written,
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
    })
}
