//! 邀请域 HTTP 面(RUTHENIUM_V1 D11/V95;AX 围栏:平台域端点,零业务符号)。
//!
//! 领域实现 = `hermes-router-invite`(关系事务域;奖励属消费方域,本面零奖励符号)。
//! VANADIUM_V1 D4(V114):系统码铸造面整域退役 —— 码只由用户个人码惰性铸造,
//! 管理端只剩**只读关系台账**(治理可见性),零铸码、零码面、零明码出口。
//! 单实体写照 ATLAS D3 `{entity}` 信封;分页 = settings `page_size_max` 单源。

use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::GatewayError;
use crate::state::PlatformState;
use hermes_router_http_auth::{AdminContext, AuthContext};

use hermes_router_invite::InviteError;

/// T10(2026-12-14 令⑩):用户面对方用户名掩码 —— 首尾各留 1 字符、中间
/// `***`(与 api 层 `mask_name` 同规则);≤2 字符全掩 `**`;空原样。
/// 管理面台账面不经本函数,全量可见。
fn mask_counterparty_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    match chars.len() {
        0 => String::new(),
        1 | 2 => "**".to_string(),
        _ => format!("{}***{}", chars[0], chars[chars.len() - 1]),
    }
}

/// 邀请码域错误 → 400(守卫族逐枚稳定码,禁合并呈现)。
/// 形态纪律 = 每臂一枚 `with_code("字面量")`:码必须以字面量出现在发射点,
/// `scripts/i18n_error_codes.mjs` 采集臂 ① 才看得见(iam 侧 `invite_gate_error` 同轨)。
fn invite_error(e: InviteError) -> GatewayError {
    match e {
        InviteError::Invalid => {
            GatewayError::bad_request("invite code is not valid").with_code("invite_invalid")
        }
        InviteError::Disabled => {
            GatewayError::bad_request("this invite code is disabled").with_code("invite_disabled")
        }
        InviteError::Expired => {
            GatewayError::bad_request("this invite code has expired").with_code("invite_expired")
        }
        InviteError::Exhausted => GatewayError::bad_request("this invite code has no uses left")
            .with_code("invite_exhausted"),
        InviteError::AlreadyUsed => {
            GatewayError::bad_request("this account already has an inviter")
                .with_code("invite_already_used")
        }
        InviteError::SelfInvite => {
            GatewayError::bad_request("you cannot redeem your own invite code")
                .with_code("invite_self")
        }
        InviteError::Db(e) => GatewayError::from(e),
    }
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    page: Option<i64>,
    page_size: Option<i64>,
}

async fn page_params(app: &PlatformState, q: &ListQuery) -> Result<(i64, i64, i64), GatewayError> {
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let page_size = crate::db::settings::clamp_page_size(&app.pool, q.page_size).await?;
    Ok((page, page_size, (page - 1) * page_size))
}

// ─── 管理面(只读台账;V114:无铸码、无码面)──────────────────────────────

pub fn routes() -> axum::Router<PlatformState> {
    axum::Router::new()
        .route(
            "/admin/invite-relations",
            axum::routing::get(list_invite_relations),
        )
        // 用户面(仅 JWT,同 /v1/wallet 口径)
        .route("/invites", axum::routing::get(my_invites))
}

/// GET /admin/invite-relations:邀请关系台账(谁邀请了谁)。
/// 用户名解析 = 单批 IN 查询(inviter ∪ invitee,零 N+1、零跨域 JOIN ⇒ V95 不破)。
async fn list_invite_relations(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (page, page_size, offset) = page_params(&app, &q).await?;
    let (rows, total) =
        hermes_router_invite::list_relations_paged(&app.pool, page_size, offset).await?;
    let mut ids: Vec<String> = Vec::with_capacity(rows.len() * 2);
    for r in &rows {
        ids.push(r.invitee_user_id.clone());
        if let Some(inviter) = &r.inviter_user_id {
            ids.push(inviter.clone());
        }
    }
    let names = hermes_router_account::store::usernames_for_ids(&app.pool, &ids).await?;
    let view = |id: &Option<String>| -> Value {
        id.as_ref()
            .and_then(|i| names.get(i))
            .cloned()
            .unwrap_or_else(|| String::from("（已删除）"))
            .into()
    };
    Ok(Json(json!({
        "relations": rows.iter().map(|r| json!({
            "inviter_user_id": r.inviter_user_id,
            "inviter_username": view(&r.inviter_user_id),
            "invitee_user_id": r.invitee_user_id,
            "invitee_username": names.get(&r.invitee_user_id)
                .cloned()
                .unwrap_or_else(|| String::from("（已删除）")),
            // V2:出参 RFC3339 派生,零裸 epoch
            "created_at": hermes_core_primitives::time::format_epoch(r.created_at),
        })).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

// ─── 用户面(仅 JWT)────────────────────────────────────────────────────────

/// GET /v1/invites:本人个人码(惰性铸造,幂等 = V96)+ 受邀名单(时间倒序;
/// 邀请域零 users SQL ⇒ 用户名解析在本面完成,查无 = `null` 呈现「已删除」)。
async fn my_invites(
    State(app): State<PlatformState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    // 连接作用域收窄:SQLite 池默认 1 连接,铸造期持连接即归还
    // (否则后续查询 PoolTimedOut —— 实测)。
    let personal = {
        let mut conn = app.pool.acquire().await?;
        hermes_router_invite::ensure_personal_code(
            &mut conn,
            &auth.user_id,
            hermes_core_primitives::time::now_epoch(),
        )
        .await
        .map_err(invite_error)?
    };
    let relations = hermes_router_invite::relations_of_inviter(&app.pool, &auth.user_id).await?;
    // 用户名解析单批 IN 查询(VANTAGE VO-09 同纪律;逐行 find_by_id = N+1)。
    // 邀请域零 users SQL ⇒ 呈现层解析,查无 = `null`(「已删除」呈现)。
    let names = hermes_router_account::store::usernames_for_ids(
        &app.pool,
        &relations
            .iter()
            .map(|r| r.invitee_user_id.clone())
            .collect::<Vec<_>>(),
    )
    .await?;
    let relation_views = relations
        .iter()
        .map(|r| {
            json!({
                "invitee_user_id": r.invitee_user_id,
                // T10:用户面对方用户名掩码(管理面台账面全量,见上)。
                "username": names
                    .get(&r.invitee_user_id)
                    .map(|n| mask_counterparty_name(n)),
                // V2:出参 RFC3339 派生
                "created_at": hermes_core_primitives::time::format_epoch(r.created_at),
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "invite": {
            "code": hermes_core_primitives::crockford::format_groups(&personal.code),
            "used_count": personal.used_count,
            "is_enabled": personal.is_enabled(),
        },
        "relations": relation_views,
    })))
}
