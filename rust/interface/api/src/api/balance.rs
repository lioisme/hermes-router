//! 协议面余额查询(UNQUADUNIUM_V1 令⑮)。
//!
//! 业主令⑮:「实现 OpenAI 的余额查询接口,支持用户使用 API Key 查询自己的余额;
//! 其它协议若也有余额接口则一并支持;该接口属于各协议,而不是平台自有 REST API。」
//!
//! 落点(协议命名空间,均走 `GatewayAuth` —— Bearer / `x-api-key` /
//! `x-goog-api-key` 三种客户端形态都认):
//! * OpenAI:
//!   `GET /v1/dashboard/billing/subscription` /
//!   `GET /v1/dashboard/billing/credit_grants`(官方字段形状)
//! * Gemini: `GET /v1beta/dashboard/billing/subscription` / `credit_grants`
//! * Anthropic(官方无余额端点):`GET /v1/balance`(等价中性形状)
//!
//! 数据源 = 本地钱包(`commerce::wallet`),**只回本人**;与「按上游凭据查余额」
//! 的既有端点(E238/E341)是两回事:后者问上游,这里问本站账户。

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::auth::GatewayAuth;
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

const MICROS_PER_USD: f64 = 1_000_000.0;

fn usd(micros: i64) -> f64 {
    (micros as f64) / MICROS_PER_USD
}

async fn wallet_snapshot(
    app: &BusinessState,
    user_id: &str,
) -> Result<(i64, i64, i64), GatewayError> {
    let balance = hermes_router_commerce::wallet::balance(&app.pool, user_id).await?;
    let (granted, used) = hermes_router_commerce::wallet::grant_totals(&app.pool, user_id).await?;
    Ok((balance, granted, used))
}

/// `GET /v1|/v1beta/dashboard/billing/subscription` —— OpenAI 形状的订阅/额度视图。
pub async fn billing_subscription(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
) -> Result<Json<Value>, GatewayError> {
    let (balance, _, _) = wallet_snapshot(&app, &auth.user_id).await?;
    let available = usd(balance);
    Ok(Json(json!({
        "object": "billing_subscription",
        "has_payment_method": true,
        "canceled_at": null,
        "cancellation_reason": null,
        "delayed_cancellation": false,
        "cancellation_details": null,
        "days_until_due": null,
        // 站内余额无到期日;OpenAI 客户端只要求字段存在
        "access_until": null,
        "hard_limit_usd": available,
        "soft_limit_usd": available,
        "system_hard_limit_usd": available,
    })))
}

/// `GET /v1|/v1beta/dashboard/billing/credit_grants` —— OpenAI 形状的额度列表。
pub async fn billing_credit_grants(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
) -> Result<Json<Value>, GatewayError> {
    let (balance, granted, used) = wallet_snapshot(&app, &auth.user_id).await?;
    let available = usd(balance);
    Ok(Json(json!({
        "object": "list",
        "total_granted": usd(granted),
        "total_used": usd(used.max(0)),
        "total_available": available,
        "grants": [{
            "object": "credit.grant",
            "id": format!("grant_{}", auth.user_id),
            "grant_amount": usd(granted),
            "used_amount": usd(used.max(0)),
            "available_amount": available,
            "expires_at": null,
        }],
    })))
}

/// `GET /v1/balance` —— Anthropic 风格等价端点(官方无标准,形状自述且稳定)。
pub async fn balance(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
) -> Result<Json<Value>, GatewayError> {
    let (balance, granted, used) = wallet_snapshot(&app, &auth.user_id).await?;
    Ok(Json(json!({
        "object": "balance",
        "currency": "usd",
        "total_available": usd(balance),
        "total_granted": usd(granted),
        "total_used": usd(used.max(0)),
    })))
}

#[cfg(test)]
mod tests {
    use super::usd;

    #[test]
    fn micros_render_as_usd_float() {
        assert_eq!(usd(0), 0.0);
        assert_eq!(usd(1_500_000), 1.5);
        assert_eq!(usd(-2_000_000), -2.0);
    }
}
