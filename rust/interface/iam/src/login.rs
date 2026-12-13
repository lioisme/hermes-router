//! `POST /auth/login` + `POST /auth/refresh`(TERRA_V1 D7:逐字节平移)。

use crate::state::{
    ensure_auth_rate, err, find_by_identifier, issue_tokens, IamError, IamResult, IamState,
    TokenPair,
};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::Json;
use hermes_router_account::password;
use hermes_router_account::settings;
use hermes_router_account::store;
use hermes_router_account::AccountError;
use serde::Deserialize;

/// 并发刷新宽限窗口:同一会话的旧 jti 在轮换后该时长内仍可换新对(多标签/多端)。
const REFRESH_REUSE_GRACE_SECS: i64 = 30;

#[derive(Debug, Deserialize)]
pub(crate) struct LoginRequest {
    /// 用户名或邮箱(两者皆唯一)
    username: String,
    password: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RefreshRequest {
    refresh_token: String,
}

/// POST /auth/login:验证凭证,签发 access + refresh。
/// 门禁顺序:定位(未知烧 dummy)→ 密码 → is_active → 登录开关(admin 豁免)
/// → 邮箱验证门(admin 豁免)。
pub(crate) async fn login(
    State(iam): State<IamState>,
    ip: crate::client_ip::ClientIp,
    peer: crate::client_ip::PeerIp,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> IamResult<Json<TokenPair>> {
    // MEITNERIUM_V1 D2:执行面键(节流/限流)与记录面值(auth_events)分离 ——
    // 治理值 `unknown`(受信代理且链不可解析)时执行面回退 socket 对端,
    // 禁把多客户端折叠进一个 unknown 桶。三函数(throttle/failure/clear)同键。
    let ek = ip.enforcement_key(&peer.0);
    ensure_auth_rate(&iam, ek).await?;
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    // TUNGSTEN_V1 D3:账户级渐进延迟(历史审计 B-01 —— 分布式 IP 可对
    // 单账户慢速撞库,per-IP 节流挡不住;失败次数达阈值后拒绝窗指数增长封顶,
    // 成功清零。**延迟式而非硬锁** = 攻击者无法把受害者锁在门外;恒 401 同码
    // = 与密码错误不可区分,零枚举增量)。
    let throttle_now = hermes_core_primitives::time::now_epoch();
    let throttle_fails = settings::login_throttle_max_fails(&iam.pool).await?;
    let throttle_delay = settings::login_throttle_max_delay_secs(&iam.pool).await?;
    // SILICON_V1 D7/V272:步长基数同走设置键(旧形态 = 本 crate 外的裸常量)
    let throttle_base = settings::login_throttle_base_delay_secs(&iam.pool).await?;
    let throttle_wait = hermes_router_account::session_guard::login_throttle_delay_secs(
        &iam.pool,
        &body.username,
        ek,
        throttle_fails,
        throttle_delay,
        throttle_base,
        throttle_now,
    )
    .await?;
    if throttle_wait > 0 {
        store::record_auth_event(
            &iam.pool,
            None,
            body.username.trim(),
            "login_failed",
            &ip.0,
            ua,
            "throttled",
        )
        .await;
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Invalid username or password.",
        ));
    }
    let user = find_by_identifier(&iam.pool, body.username.trim()).await?;
    // 时序侧信道防护:未知账号同样执行一次 Argon2 验证
    let Some(user) = user else {
        let _ = password::verify_password(&body.password, password::dummy_password_hash());
        hermes_router_account::session_guard::record_login_failure(
            &iam.pool,
            &body.username,
            ek,
            throttle_now,
        )
        .await
        .ok();
        store::record_auth_event(
            &iam.pool,
            None,
            body.username.trim(),
            "login_failed",
            &ip.0,
            ua,
            "unknown account",
        )
        .await;
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Invalid username or password.",
        ));
    };
    // IRIDIUM_V1 D1.6(IR-A07):OAuth-only 账号(`password_hash` 为空)没有密码
    // 登录能力 —— 这是**能力不可用**,不是**凭据错误**。旧形把它并入
    // `ok = false` 并 `record_login_failure`,5 次即锁 600s,把「忘记登录方式」
    // 放大成「十分钟锁死」。现改为稳定码直返,零节流副作用。
    if user.password_hash.is_empty() {
        store::record_auth_event(
            &iam.pool,
            Some(&user.id),
            &user.username,
            "login_failed",
            &ip.0,
            ua,
            "password login unavailable (OAuth-only account)",
        )
        .await;
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "password_login_unavailable",
            "This account was created with a third-party sign-in and has no password. Please sign in with OAuth.",
        ));
    }
    let ok = password::verify_password(&body.password, &user.password_hash)
        .map_err(|_| IamError::from(AccountError::Password))?;
    if !ok {
        hermes_router_account::session_guard::record_login_failure(
            &iam.pool,
            &body.username,
            ek,
            throttle_now,
        )
        .await
        .ok();
        store::record_auth_event(
            &iam.pool,
            Some(&user.id),
            &user.username,
            "login_failed",
            &ip.0,
            ua,
            "",
        )
        .await;
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Invalid username or password.",
        ));
    }
    if user.is_active == 0 {
        return Err(err(
            StatusCode::FORBIDDEN,
            "account_disabled",
            "account disabled; contact your administrator",
        ));
    }
    // 登录开关:is_admin=1 豁免(密码验证之后判定,不泄漏开关状态)
    if user.is_admin == 0 && !settings::login_password_enabled(&iam.pool).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "login_disabled",
            "password login is disabled by the administrator",
        ));
    }
    // 邮箱验证门:is_admin=1 豁免;ATLAS_V1 D4:无邮箱用户豁免(无处可验证)
    if user.is_admin == 0
        && user.email.is_some()
        && user.email_verified == 0
        && settings::email_verification_enabled(&iam.pool).await?
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "email_not_verified",
            "email not verified; check your inbox for the verification code",
        ));
    }
    // TUNGSTEN_V1 D3:成功登录清零防爆破计数(正常用户一次输错不累积惩罚)
    hermes_router_account::session_guard::clear_login_failures(&iam.pool, &body.username, ek)
        .await
        .ok();
    // GRANITE_V1 D11:登录成功事件 + 用户快照(审计旁路)
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "login",
        &ip.0,
        ua,
        "",
    )
    .await;
    store::touch_login_snapshot(&iam.pool, &user.id, &ip.0).await;
    issue_tokens(&iam, &user, ua, &ip.0).await.map(Json)
}

/// POST /auth/refresh:验签 → 账户事实校验 → 签发新对。
///
/// IRIDIUM_V1 D1.1/D1.2(令①③;ADR-IR-01/02):**无状态会话** —— 服务端不持有
/// 逐会话状态。refresh token 自包含(sub/ver/jti/exp),有效期由管理员配置,
/// 多端登录天然并存;吊销 = `token_version` 全域自增(改密/禁用/批量撤销)。
///
/// 旧形(jti 单次消费)的两个结构性缺陷已根除:
/// ① 先消费后校验 ⇒ 校验期任何失败(用户已删/ver 失配/邮箱门/DB 瞬态)都会
///    永久烧毁该 refresh token,客户端重试恒得 `refresh_reused` = 不可再登录;
/// ② 单次消费在多标签页并发刷新下必然互相踩踏。
/// 代价是 refresh token 在被盗后可用至过期 —— 与「多端长期有效」的令③语义
/// 权衡后接受;盗用面由 ① TLS + HttpOnly/内存存储 ② 改密即全域吊销 覆盖。
///
/// 门禁顺序:先完成**全部**只读校验,再签发;任何一步都不产生副作用。
///
/// 刻意**不接** per-IP 限流(IRIDIUM_V1 裁决):续签是每个客户端每 access TTL
/// 一次的常规动作,共享出口 IP(NAT/反代)下按 IP 限流会退化为全站互相挤占
/// —— 正是本次要根除的可用性病灶。refresh 令牌是 HMAC 签名的 256-bit 材料,
/// 暴力枚举不可行;真正需要限流的是登录(凭据猜测)面。
pub(crate) async fn refresh(
    State(iam): State<IamState>,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    Json(body): Json<RefreshRequest>,
) -> IamResult<Json<TokenPair>> {
    let now = hermes_core_primitives::time::now_epoch();
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let verdict = iam.jwt.verify_refresh(&body.refresh_token)?;
    // IRIDIUM_V1 D1.3(IR-A03):DB 瞬态(锁等待超时/短故障)是**服务问题**,
    // 不是会话失效。旧形经 `?` 变 500 `internal_error`,前端无法与「令牌坏了」
    // 区分 ⇒ 一次抖动就把用户踢下线。现返 503 + `refresh_transient`,
    // 客户端据此保留令牌并退避重试。
    let user = store::find_by_id(&iam.pool, &verdict.user_id)
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, user_id = %verdict.user_id, "refresh lookup transient failure");
            err(
                StatusCode::SERVICE_UNAVAILABLE,
                "refresh_transient",
                "temporary failure while refreshing session; retry shortly",
            )
        })?
        .ok_or_else(|| {
            err(
                StatusCode::UNAUTHORIZED,
                "session_revoked",
                "user not found",
            )
        })?;
    if verdict.token_version != user.token_version {
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "session_revoked",
            "session revoked; please login again",
        ));
    }
    if user.is_active == 0 {
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "account_disabled",
            "account disabled; contact your administrator",
        ));
    }
    // Session row + jti single-use. A replay (old jti, revoked row, expired
    // row) revokes the session and forces a fresh login.
    let session = hermes_router_identity_types::session_store::find(&iam.pool, &verdict.sid)
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, sid = %verdict.sid, "refresh session lookup failed");
            err(
                StatusCode::SERVICE_UNAVAILABLE,
                "refresh_transient",
                "temporary failure while refreshing session; retry shortly",
            )
        })?
        .ok_or_else(|| {
            err(
                StatusCode::UNAUTHORIZED,
                "session_revoked",
                "session revoked; please login again",
            )
        })?;
    if session.user_id != verdict.user_id
        || session.revoked_at.is_some()
        || session.expires_at <= now
    {
        let _ = hermes_router_identity_types::session_store::revoke(
            &iam.pool,
            &verdict.sid,
            "refresh_replayed",
            now,
        )
        .await;
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "session_revoked",
            "session revoked; please login again",
        ));
    }
    let refresh_ttl = hermes_router_account::settings::jwt_refresh_ttl_secs(&iam.pool)
        .await
        .unwrap_or(604_800);
    let access_ttl = hermes_router_account::settings::jwt_access_ttl_secs(&iam.pool)
        .await
        .unwrap_or(900);
    if session.refresh_jti != verdict.jti {
        // 并发刷新宽限(多标签/多端):先到者已轮换 jti,30s 内后到的旧 jti 不是盗用
        // 信号。按**当前** jti 补发一对令牌,避免合法并发把整会话吊销。
        if now.saturating_sub(session.last_seen_at) <= REFRESH_REUSE_GRACE_SECS {
            let access =
                iam.jwt
                    .issue_access(&user.id, user.token_version, &verdict.sid, access_ttl)?;
            let refresh = iam.jwt.issue_refresh(
                &user.id,
                user.token_version,
                &verdict.sid,
                &session.refresh_jti,
                refresh_ttl,
            )?;
            return Ok(Json(TokenPair {
                access_token: access,
                refresh_token: refresh,
                token_type: "bearer",
                expires_in: access_ttl,
            }));
        }
        let _ = hermes_router_identity_types::session_store::revoke(
            &iam.pool,
            &verdict.sid,
            "refresh_replayed",
            now,
        )
        .await;
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "session_revoked",
            "session revoked; please login again",
        ));
    }
    let new_jti = hermes_router_identity_types::session_store::new_id();
    let rotated = hermes_router_identity_types::session_store::rotate(
        &iam.pool,
        &verdict.sid,
        &verdict.jti,
        &new_jti,
        ua,
        &ip.0,
        now,
        now + refresh_ttl,
    )
    .await?;
    if !rotated {
        let _ = hermes_router_identity_types::session_store::revoke(
            &iam.pool,
            &verdict.sid,
            "refresh_replayed",
            now,
        )
        .await;
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "session_revoked",
            "session revoked; please login again",
        ));
    }
    let access = iam
        .jwt
        .issue_access(&user.id, user.token_version, &verdict.sid, access_ttl)?;
    let refresh = iam.jwt.issue_refresh(
        &user.id,
        user.token_version,
        &verdict.sid,
        &new_jti,
        refresh_ttl,
    )?;
    Ok(Json(TokenPair {
        access_token: access,
        refresh_token: refresh,
        token_type: "bearer",
        expires_in: access_ttl,
    }))
}
