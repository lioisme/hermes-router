//! 上游凭据 OAuth **在途授权流**仓储(TUNGSTEN_V1 D5;历史审计 A-03)。
//!
//! 旧形态 = 进程内 `DashMap<flow_id, FlowRecord>`:重启即丢、多实例不可共享、
//! 暂存令牌明文驻内存。落表后三语义不变、两语义增强:
//! * 不变:授权码流 `state` 绑定回调(存 **SHA-256 哈希**,回调串泄漏 ≠ 流被劫持);
//!   设备码 pending 轮询不消费;complete 成功即摘除(单次消费);TTL 过期即失效。
//! * 增强:暂存令牌与设备码轮询凭据以 AES-256-GCM **密封落库**(AAD
//!   `hermes-router:upstreamflow:{id}`,主密钥与 channel 凭据同源);重启后未过期
//!   在途流可继续 complete。
//!
//! 时间参数由调用方以 epoch 整数秒传入(V2/R13)。

use hermes_core_primitives::crypto;
use serde_json::Value;
use sqlx::SqlitePool;

// TG06/D6:AAD 域前缀单源移住 platform::crypto(轮换域注册制共用,禁两处手搓)
use hermes_router_platform::crypto::UPSTREAM_FLOW_AAD_PREFIX as PAYLOAD_AAD_PREFIX;

/// 在途流行(载荷已解密;呈现层持有)。
#[derive(Debug, Clone)]
pub struct UpstreamFlowRow {
    pub id: String,
    pub channel_id: i64,
    pub provider_id: String,
    pub kind: String,
    pub payload: Value,
}

fn state_hash(state: &str) -> String {
    crypto::sha256_hex(state.as_bytes())
}

/// 登记参数(束参;`payload_json` = `{"kind":..., "start":...}` —— `start` 为
/// 驱动返回的 `UpstreamFlowStart` 序列化,设备码轮询凭据随行密封)。
pub struct UpstreamFlowInsert<'a> {
    pub channel_id: i64,
    pub provider_id: &'a str,
    pub kind: &'a str,
    pub state: Option<&'a str>,
    pub payload_json: &'a Value,
    pub expires_at: i64,
}

/// 登记一条在途流:返回 flow_id(组件内 UUID simple 形态,与旧 ID 形态一致)。
pub async fn insert(
    pool: &SqlitePool,
    master_key: &str,
    p: UpstreamFlowInsert<'_>,
) -> Result<String, sqlx::Error> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let plain = p.payload_json.to_string();
    let cipher = crypto::seal(
        master_key,
        &format!("{PAYLOAD_AAD_PREFIX}{id}"),
        plain.as_bytes(),
    )
    .map_err(|_| sqlx::Error::Protocol("upstream flow payload seal failed".into()))?;
    sqlx::query(
        "INSERT INTO upstream_oauth_flows (id, channel_id, provider_id, kind, state_hash, payload, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(p.channel_id)
    .bind(p.provider_id)
    .bind(p.kind)
    .bind(p.state.map(state_hash))
    .bind(cipher)
    .bind(p.expires_at)
    .execute(pool)
    .await?;
    Ok(id)
}

/// 按 id 取未过期在途流(载荷解密;消费语义由调用方决定)。
pub async fn find_live(
    pool: &SqlitePool,
    flow_id: &str,
    master_key: &str,
    now: i64,
) -> Result<Option<UpstreamFlowRow>, sqlx::Error> {
    let row: Option<(i64, String, String, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT channel_id, provider_id, kind, payload, expires_at \
         FROM upstream_oauth_flows WHERE id = ? AND expires_at > ?",
    )
    .bind(flow_id)
    .bind(now)
    .fetch_optional(pool)
    .await?;
    let Some((channel_id, provider_id, kind, cipher, _exp)) = row else {
        return Ok(None);
    };
    let plain = crypto::open(
        master_key,
        &format!("{PAYLOAD_AAD_PREFIX}{flow_id}"),
        &cipher,
    )
    .map_err(|_| sqlx::Error::Protocol("upstream flow payload open failed".into()))?;
    let payload: Value = serde_json::from_str(&plain)
        .map_err(|_| sqlx::Error::Protocol("upstream flow payload corrupt".into()))?;
    Ok(Some(UpstreamFlowRow {
        id: flow_id.to_string(),
        channel_id,
        provider_id,
        kind,
        payload,
    }))
}

/// 免鉴权回调的**唯一鉴权依据**:按 state 哈希反查未过期在途流。
pub async fn find_by_state(
    pool: &SqlitePool,
    state: &str,
    master_key: &str,
    now: i64,
) -> Result<Option<UpstreamFlowRow>, sqlx::Error> {
    let Some((id, channel_id, provider_id, kind, cipher)) =
        sqlx::query_as::<_, (String, i64, String, String, Vec<u8>)>(
            "SELECT id, channel_id, provider_id, kind, payload \
         FROM upstream_oauth_flows WHERE state_hash = ? AND expires_at > ?",
        )
        .bind(state_hash(state))
        .bind(now)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(None);
    };
    let plain = crypto::open(master_key, &format!("{PAYLOAD_AAD_PREFIX}{id}"), &cipher)
        .map_err(|_| sqlx::Error::Protocol("upstream flow payload open failed".into()))?;
    let payload: Value = serde_json::from_str(&plain)
        .map_err(|_| sqlx::Error::Protocol("upstream flow payload corrupt".into()))?;
    Ok(Some(UpstreamFlowRow {
        id,
        channel_id,
        provider_id,
        kind,
        payload,
    }))
}

/// 把回调暂存令牌写回行内载荷(`{"pending_tokens": ...}`;complete 认领)。
pub async fn store_pending_tokens(
    pool: &SqlitePool,
    flow_id: &str,
    tokens: &Value,
    master_key: &str,
) -> Result<(), sqlx::Error> {
    let row = find_live(
        pool,
        flow_id,
        master_key,
        hermes_core_primitives::time::now_epoch(),
    )
    .await?
    .ok_or_else(|| sqlx::Error::RowNotFound)?;
    let mut payload = row.payload;
    payload
        .as_object_mut()
        .ok_or_else(|| sqlx::Error::Protocol("upstream flow payload not an object".into()))?
        .insert("pending_tokens".into(), tokens.clone());
    let cipher = crypto::seal(
        master_key,
        &format!("{PAYLOAD_AAD_PREFIX}{flow_id}"),
        payload.to_string().as_bytes(),
    )
    .map_err(|_| sqlx::Error::Protocol("upstream flow payload seal failed".into()))?;
    sqlx::query("UPDATE upstream_oauth_flows SET payload = ? WHERE id = ?")
        .bind(cipher)
        .bind(flow_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 单次消费:complete 成功后摘除行。
pub async fn consume(pool: &SqlitePool, flow_id: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("DELETE FROM upstream_oauth_flows WHERE id = ?")
        .bind(flow_id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// 过期清扫(装配层 60s 维护闸;返回清扫行数)。
pub async fn purge_expired(pool: &SqlitePool, now: i64) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM upstream_oauth_flows WHERE expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}
