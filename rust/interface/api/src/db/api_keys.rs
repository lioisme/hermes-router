//! API 密钥仓储(FULL_V1 §6,G-AP1;PORTAL_V1 §6.1 可逆密文;PORTAL_V3 D10 前缀可配置)。
//!
//! 密钥形态:`{前缀}-` + 43 字符 base64url(32 字节 CSPRNG,≈192bit 熵);前缀
//! 取运行时设置 `api_key_prefix`(默认 `sk`,仅影响此后生成的密钥,PORTAL_V3 D10)。
//! 库中存 SHA-256 哈希(`key_hash` 唯一,查表即验真,**与前缀解耦**)、展示前缀
//! (`key_prefix`),以及可逆密文 `key_cipher`(AES-256-GCM,AAD 绑定
//! `hermes-router:apikey:{id}`,PORTAL_V1 D11)——供本人回看端点解密。
//! PORTAL_V2 D2 零兼容:主密钥缺失时拒绝创建(绝不产出 NULL 密文行)。

use hermes_core_data::TimeStamp;
use sqlx::SqlitePool;

/// 完整密钥总长 = base64url(32B) 43 字符(前缀外置,可变)
pub const KEY_BODY_LEN: usize = 43;
// PLATINUM_V1 D2/D11(接缝 J-4/P-6):鉴权读面下沉历史(APOGEE D4)在本波
// 反转为**端口** —— http-auth 零业务表 SQL,查表/停用判定/心跳的实现归属主
// (本模块 `GatewayCredentials`);`ApiKeyRow` 行类型随管理面回归业务域。
pub use hermes_router_http_auth::credentials::LAST_USED_THROTTLE_SECS;

/// 密钥行(管理面与端口实现共用;字段 = api_keys 全列投影)。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ApiKeyRow {
    pub id: i64,
    pub user_id: String,
    pub name: String,
    pub key_prefix: String,
    pub key_suffix: Option<String>,
    pub key_hash: String,
    pub key_cipher: Option<Vec<u8>>,
    pub created_at: TimeStamp,
    pub last_used_at: Option<TimeStamp>,
    pub is_active: i64,
}

/// 鉴权读三件套(端口实现本体,SQL 单源;http-auth 经 `CredentialLookup`
/// 端口调用,管理面测试直呼同源)。
/// 按哈希查活跃密钥(is_active = 1;查表命中即验真,与前缀解耦)。
pub async fn find_active_by_hash(
    pool: &SqlitePool,
    key_hash: &str,
) -> sqlx::Result<Option<ApiKeyRow>> {
    sqlx::query_as(
        "SELECT id, user_id, name, key_prefix, key_suffix, key_hash, key_cipher, created_at, \
             last_used_at, is_active FROM api_keys WHERE key_hash = ? AND is_active = 1",
    )
    .bind(key_hash)
    .fetch_optional(pool)
    .await
}

/// 停用判定(RECTIFY_V1 D5):hash 存在但 is_active = 0 → 401
/// `api_key_disabled`;不存在 → 通用 401。零泄露:不回任何行数据。
pub async fn exists_by_hash_disabled(pool: &SqlitePool, key_hash: &str) -> sqlx::Result<bool> {
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM api_keys WHERE key_hash = ? AND is_active = 0")
            .bind(key_hash)
            .fetch_one(pool)
            .await?;
    Ok(n > 0)
}

/// 节流更新 last_used_at:仅当为空或超出节流窗口时写一次(原子条件更新;
/// APOGEE V2:epoch 整数比较,SQL 零时间函数)。
pub async fn touch_last_used(pool: &SqlitePool, id: i64, now: TimeStamp) -> sqlx::Result<()> {
    let threshold = now.epoch() - LAST_USED_THROTTLE_SECS;
    sqlx::query(
        "UPDATE api_keys SET last_used_at = ? \
         WHERE id = ? AND (last_used_at IS NULL OR last_used_at < ?)",
    )
    .bind(now)
    .bind(id)
    .bind(threshold)
    .execute(pool)
    .await?;
    Ok(())
}

/// 凭据查找端口实现(PLATINUM_V1 D2,J-4):无状态,连接面 = 鉴权关节持有池;
/// 停用文案属主渲染(`error_api_key_disabled`,业务键;D8 属主注册制收口)。
pub struct GatewayCredentials;

#[async_trait::async_trait]
impl hermes_router_http_auth::credentials::CredentialLookup for GatewayCredentials {
    async fn find_active_by_hash(
        &self,
        pool: &SqlitePool,
        key_hash: &str,
    ) -> sqlx::Result<Option<hermes_router_http_auth::credentials::ActiveCredential>> {
        Ok(find_active_by_hash(pool, key_hash).await?.map(|row| {
            hermes_router_http_auth::credentials::ActiveCredential {
                id: row.id,
                user_id: row.user_id,
            }
        }))
    }

    async fn exists_by_hash_disabled(
        &self,
        pool: &SqlitePool,
        key_hash: &str,
    ) -> sqlx::Result<bool> {
        exists_by_hash_disabled(pool, key_hash).await
    }

    async fn touch_last_used(
        &self,
        pool: &SqlitePool,
        id: i64,
        now: TimeStamp,
    ) -> sqlx::Result<()> {
        touch_last_used(pool, id, now).await
    }

    async fn disabled_message(&self, pool: &SqlitePool) -> String {
        crate::db::settings::rendered_error_message(
            pool,
            crate::db::settings::KEY_ERROR_API_KEY_DISABLED,
            &[],
        )
        .await
    }
}

/// 生成一组 (完整明文, 展示前缀, 尾 4 位)。前缀由调用方传运行时设置
/// (PORTAL_V3 D10:`{prefix}-{body}`;展示前缀 = 前缀 + body 前 6 字符)。
/// 尾 4 位 = body 末 4 字符(CRAFT_V1 D12:与展示前缀组成中省略
/// `{key_prefix}…{key_suffix}`;前后共 10 位,不足以复原 43 位密钥体)。
pub fn generate_with_prefix(prefix: &str) -> (String, String, String) {
    use base64::Engine as _;
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    debug_assert_eq!(body.len(), KEY_BODY_LEN);
    let full = format!("{prefix}-{body}");
    // 展示前缀 = 前缀 + '-' + body 前 6 字符(足以辨认,不足以复原)
    let display = format!("{prefix}-{}", &body[..6]);
    // 中省略右半段 = body 尾 4 字符(CRAFT_V1 D12)
    let suffix = body[body.len() - 4..].to_string();
    (full, display, suffix)
}

pub async fn count_for_user<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    user_id: &str,
) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM api_keys WHERE user_id = ? AND is_active = 1")
        .bind(user_id)
        .fetch_one(executor)
        .await
}

/// 新建密钥的参数对象(DID-V-004 后的收口:创建面字段成组传递,避免
/// 9 元位置参数;调用方一律按名构造,零错位风险)。
#[derive(Debug, Clone, Copy)]
pub struct NewApiKey<'a> {
    pub user_id: &'a str,
    pub name: &'a str,
    pub key_prefix: &'a str,
    pub key_suffix: &'a str,
    pub key_hash: &'a str,
    pub full_key: &'a str,
    pub master_secret: &'a str,
    pub now: TimeStamp,
}

/// 创建密钥并在同事务内落可逆密文(AAD 需要自增 id,先插行再回填;
/// PORTAL_V1 §6.1)。`master_secret` 为空 → Err(PORTAL_V2 D2 零兼容:
/// 绝不产出不可回看的 NULL 密文行;端点层前置守卫映射 503)。
pub async fn create(pool: &SqlitePool, new: NewApiKey<'_>) -> sqlx::Result<ApiKeyRow> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let row = create_in_tx(&mut tx, new).await?;
    tx.commit().await?;
    Ok(row)
}

/// 事务内创建变体(DID-V-004:上限检查与插入收敛到同一 BEGIN IMMEDIATE
/// 事务,消除并发 TOCTOU 超发;密文回填依赖自增 id,先插行再回填)。
pub async fn create_in_tx(
    executor: &mut sqlx::SqliteConnection,
    new: NewApiKey<'_>,
) -> sqlx::Result<ApiKeyRow> {
    if new.master_secret.is_empty() {
        return Err(sqlx::Error::Configuration(
            "master secret unavailable; key creation is disabled".into(),
        ));
    }
    let mut row: ApiKeyRow = sqlx::query_as(
        "INSERT INTO api_keys (user_id, name, key_prefix, key_suffix, key_hash, created_at) \
         VALUES (?, ?, ?, ?, ?, ?) \
         RETURNING id, user_id, name, key_prefix, key_suffix, key_hash, key_cipher, \
                   created_at, last_used_at, is_active",
    )
    .bind(new.user_id)
    .bind(new.name)
    .bind(new.key_prefix)
    .bind(new.key_suffix)
    .bind(new.key_hash)
    .bind(new.now)
    .fetch_one(&mut *executor)
    .await?;
    let cipher = hermes_router_platform::crypto::api_key_secret::encrypt(
        new.master_secret,
        row.id,
        new.full_key,
    )
    .map_err(|_| sqlx::Error::Configuration("api key sealing failed".into()))?;
    sqlx::query("UPDATE api_keys SET key_cipher = ? WHERE id = ?")
        .bind(&cipher)
        .bind(row.id)
        .execute(&mut *executor)
        .await?;
    row.key_cipher = Some(cipher);
    // CURIUM D6(CU-14):鉴权纪元推高(轮换后关节密钥缓存整代失效)
    hermes_core_primitives::auth_epoch::bump();
    Ok(row)
}

pub async fn list_for_user(pool: &SqlitePool, user_id: &str) -> sqlx::Result<Vec<ApiKeyRow>> {
    // 名称序(CRAFT_V1 D6):`ORDER BY name COLLATE NOCASE, id`(次键保证稳定)
    sqlx::query_as(
        "SELECT id, user_id, name, key_prefix, key_suffix, key_hash, key_cipher, created_at, \
         last_used_at, is_active FROM api_keys WHERE user_id = ? \
         ORDER BY name COLLATE NOCASE, id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// 按属主取单枚密钥(回看端点专用;非本人/不存在 → None,由调用方 404)。
pub async fn find_owner_by_id(
    pool: &SqlitePool,
    user_id: &str,
    id: i64,
) -> sqlx::Result<Option<ApiKeyRow>> {
    sqlx::query_as(
        "SELECT id, user_id, name, key_prefix, key_suffix, key_hash, key_cipher, created_at, \
         last_used_at, is_active FROM api_keys WHERE id = ? AND user_id = ?",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

/// 启停(RECTIFY_V1 D5):幂等翻转 is_active;停用后网关鉴权立即 401
/// `api_key_disabled`。属主校验同 reveal(非本人/不存在 = 0 行)。
pub async fn set_active(
    pool: &SqlitePool,
    user_id: &str,
    id: i64,
    is_active: bool,
) -> sqlx::Result<bool> {
    let result = sqlx::query("UPDATE api_keys SET is_active = ? WHERE id = ? AND user_id = ?")
        .bind(crate::db::b2i(is_active))
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await?;
    // CURIUM D6(CU-14):鉴权纪元推高(启停即时生效)
    hermes_core_primitives::auth_epoch::bump();
    Ok(result.rows_affected() > 0)
}

/// 改名(RECTIFY_V3 D1:技术上可编辑的值一律可编辑);仅本人行生效。
pub async fn rename(pool: &SqlitePool, user_id: &str, id: i64, name: &str) -> sqlx::Result<bool> {
    let result = sqlx::query("UPDATE api_keys SET name = ? WHERE id = ? AND user_id = ?")
        .bind(name)
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// 硬删(RECTIFY_V1 D5):行移除;账单归因 call_logs.api_key_id 经 FK
/// ON DELETE SET NULL 置空(日志行零丢失);rollup 轨显式并 0 哨兵(D1.3 矩阵)。
/// CURIUM D5(CU-12):删除与归因同步并入**同一事务**(提交后另起事务的旧形态
/// 留崩溃窗)。返回是否实际删除。
pub async fn hard_delete(pool: &SqlitePool, user_id: &str, id: i64) -> sqlx::Result<bool> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let result = sqlx::query("DELETE FROM api_keys WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let deleted = result.rows_affected() > 0;
    if deleted {
        hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
            &mut tx,
            hermes_router_usage_sqlite::call_logs::UnbindDim::ApiKey,
            id,
        )
        .await?;
    }
    tx.commit().await?;
    // CURIUM D6(CU-14):鉴权纪元推高(删除后关节密钥缓存整代失效)
    hermes_core_primitives::auth_epoch::bump();
    Ok(deleted)
}

/// 批量硬删(WO-120 令④:本人密钥表多选管理)。
///
/// 语义 = [`hard_delete`] 的 set-based 版:单事务、单写锁窗口,属主谓词在 SQL
/// 内(不可删他人密钥);返回实际删除行数(不存在/他人的 id 静默跳过 = 幂等)。
/// rollup 归因同步与鉴权纪元推高与单删同律。
pub async fn hard_delete_many(pool: &SqlitePool, user_id: &str, ids: &[i64]) -> sqlx::Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    // WO-123 N-5:写事务 BEGIN IMMEDIATE(锁纪律:先取写锁再干活,消除并发
    // 写高峰下 deferred 锁升级瞬败面)。
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // 先取实际归属本用户的 id(rollup 同步只对真删到的行做)
    let sel_sql = format!("SELECT id FROM api_keys WHERE user_id = ? AND id IN ({placeholders})");
    let mut sel = sqlx::query_scalar::<_, i64>(&sel_sql).bind(user_id);
    for id in ids {
        sel = sel.bind(id);
    }
    let owned: Vec<i64> = sel.fetch_all(&mut *tx).await?;
    if owned.is_empty() {
        tx.rollback().await?;
        return Ok(0);
    }
    let del_placeholders = std::iter::repeat_n("?", owned.len())
        .collect::<Vec<_>>()
        .join(", ");
    let del_sql = format!("DELETE FROM api_keys WHERE id IN ({del_placeholders})");
    let mut del = sqlx::query(&del_sql);
    for id in &owned {
        del = del.bind(id);
    }
    let deleted = del.execute(&mut *tx).await?.rows_affected();
    // WO-123 N-6 取证改判:逐 id unbind **不构成** AGENTS ② 的 N+1 写锁窗口 ——
    // 单事务 = 单写锁窗口,语句数 = 多选密钥数(个位数);折 set-based IN(...) 变体
    // 属零收益改热路径,维持现状。
    for id in &owned {
        hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
            &mut tx,
            hermes_router_usage_sqlite::call_logs::UnbindDim::ApiKey,
            *id,
        )
        .await?;
    }
    tx.commit().await?;
    hermes_core_primitives::auth_epoch::bump();
    Ok(deleted)
}
// 鉴权读面 = 端口实现 GatewayCredentials(J-4);LAST_USED_THROTTLE_SECS 单源 =
// `hermes_router_http_auth::credentials`(节流窗口语义归关节)
// (APOGEE_V1 D4;本模块头部 re-export,调用点零改动)。

#[cfg(test)]
mod tests {
    use super::*;

    fn row_names(rows: &[ApiKeyRow]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[tokio::test]
    async fn generate_has_fixed_shape_and_unique_hashes() {
        let (full1, prefix1, _s1) = generate_with_prefix("sk");
        let (full2, _, _) = generate_with_prefix("sk");
        assert!(full1.starts_with("sk-"));
        assert_eq!(full1.len(), 3 + KEY_BODY_LEN); // "sk-" + 43
        assert_eq!(prefix1.len(), 3 + 6); // "sk-" + body 前 6 字符
        assert_ne!(full1, full2, "CSPRNG 生成的密钥不得重复");
        // 自定义前缀(PORTAL_V3 D10):前缀即时生效
        let (full3, prefix3, _s3) = generate_with_prefix("rs");
        assert!(full3.starts_with("rs-"));
        assert!(prefix3.starts_with("rs-"));
        // 中省略右半段(CRAFT_V1 D12):body 尾 4 位
        assert_eq!(_s1.len(), 4);
        assert_eq!(_s3.len(), 4);
    }

    #[tokio::test]
    async fn create_list_status_hard_delete_lifecycle() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid1 = crate::db::users::new_user_id();
        let u1 = crate::db::users::register(&pool, &uid1, "alice", Some("a@x.com"), "h")
            .await
            .unwrap();
        let uid2 = crate::db::users::new_user_id();
        let u2 = crate::db::users::register(&pool, &uid2, "bob", Some("b@x.com"), "h")
            .await
            .unwrap();
        let (full, prefix, suffix) = generate_with_prefix("sk");
        let hash = hermes_router_platform::crypto::sha256_hex(full.as_bytes());
        let key = create(
            &pool,
            NewApiKey {
                user_id: u1.id.as_str(),
                name: "ci",
                key_prefix: &prefix,
                key_suffix: &suffix,
                key_hash: &hash,
                full_key: &full,
                master_secret: "aabbccdd".repeat(8).as_str(),
                now: TimeStamp(1_767_225_600),
            },
        )
        .await
        .unwrap();
        assert_eq!(key.name, "ci");
        assert_eq!(
            key.key_suffix.as_deref().map(str::len),
            Some(4),
            "创建必须落尾 4 位(CRAFT_V1 D12)"
        );
        assert!(key.key_cipher.is_some(), "主密钥配置时必须落密文");
        assert_eq!(count_for_user(&pool, u1.id.as_str()).await.unwrap(), 1);
        assert_eq!(
            row_names(&list_for_user(&pool, u1.id.as_str()).await.unwrap()),
            ["ci"]
        );
        // 哈希可查回活跃密钥
        let found = find_active_by_hash(&pool, &hash).await.unwrap().unwrap();
        assert_eq!(found.id, key.id);
        // 属主查询(回看端点数据源):解密往返 = 原文
        let owned = find_owner_by_id(&pool, u1.id.as_str(), key.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            hermes_router_platform::crypto::api_key_secret::decrypt(
                "aabbccdd".repeat(8).as_str(),
                owned.id,
                owned.key_cipher.as_deref().unwrap()
            )
            .unwrap(),
            full
        );
        // 他人属主查询必须为 None(404 防枚举)
        assert!(find_owner_by_id(&pool, u2.id.as_str(), key.id)
            .await
            .unwrap()
            .is_none());
        // RECTIFY_V2 D3:revoked_at 列已物理删除 —— 旧软撤销路径在 SQL 层不存在
        assert!(sqlx::query("SELECT revoked_at FROM api_keys LIMIT 1")
            .execute(&pool)
            .await
            .is_err());
        // 停用后哈希查不到、配额回落;恢复启停可用
        assert!(set_active(&pool, u1.id.as_str(), key.id, false)
            .await
            .unwrap());
        assert!(find_active_by_hash(&pool, &hash).await.unwrap().is_none());
        assert_eq!(count_for_user(&pool, u1.id.as_str()).await.unwrap(), 0);
        assert!(exists_by_hash_disabled(&pool, &hash).await.unwrap());
        assert!(set_active(&pool, u1.id.as_str(), key.id, true)
            .await
            .unwrap());
        assert!(find_active_by_hash(&pool, &hash).await.unwrap().is_some());
        // 他人无法启停
        let (full2, prefix2, suffix2) = generate_with_prefix("sk");
        let hash2 = hermes_router_platform::crypto::sha256_hex(full2.as_bytes());
        let key2 = create(
            &pool,
            NewApiKey {
                user_id: u2.id.as_str(),
                name: "other",
                key_prefix: &prefix2,
                key_suffix: &suffix2,
                key_hash: &hash2,
                full_key: &full2,
                master_secret: "aabbccdd".repeat(8).as_str(),
                now: TimeStamp(1_767_225_600),
            },
        )
        .await
        .unwrap();
        assert!(!set_active(&pool, u1.id.as_str(), key2.id, false)
            .await
            .unwrap());
        // 硬删后查不到(账单归因列由 FK SET NULL,行级断言见集成测试)
        assert!(hard_delete(&pool, u1.id.as_str(), key.id).await.unwrap());
        assert!(find_active_by_hash(&pool, &hash).await.unwrap().is_none());
        // 幂等:二次硬删返回 false
        assert!(!hard_delete(&pool, u1.id.as_str(), key.id).await.unwrap());
    }

    #[tokio::test]
    async fn create_without_master_secret_is_fail_closed() {
        // PORTAL_V2 D2 零兼容:主密钥缺失时创建直接失败,绝不产出 NULL 密文行
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = crate::db::users::new_user_id();
        let u = crate::db::users::register(&pool, &uid, "dave", Some("d@x.com"), "h")
            .await
            .unwrap();
        let (full, prefix, suffix) = generate_with_prefix("sk");
        let hash = hermes_router_platform::crypto::sha256_hex(full.as_bytes());
        let err = create(
            &pool,
            NewApiKey {
                user_id: u.id.as_str(),
                name: "legacy",
                key_prefix: &prefix,
                key_suffix: &suffix,
                key_hash: &hash,
                full_key: &full,
                master_secret: "",
                now: TimeStamp(1_767_225_600),
            },
        )
        .await;
        assert!(err.is_err(), "空主密钥必须拒绝创建");
        assert_eq!(
            count_for_user(&pool, u.id.as_str()).await.unwrap(),
            0,
            "不得留下半成品密钥行"
        );
    }

    #[tokio::test]
    async fn touch_last_used_is_throttled() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = crate::db::users::new_user_id();
        let u = crate::db::users::register(&pool, &uid, "carol", Some("c@x.com"), "h")
            .await
            .unwrap();
        let (full, prefix, suffix) = generate_with_prefix("sk");
        let hash = hermes_router_platform::crypto::sha256_hex(full.as_bytes());
        let key = create(
            &pool,
            NewApiKey {
                user_id: u.id.as_str(),
                name: "k",
                key_prefix: &prefix,
                key_suffix: &suffix,
                key_hash: &hash,
                full_key: &full,
                master_secret: "aabbccdd".repeat(8).as_str(),
                now: TimeStamp(1_767_225_600),
            },
        )
        .await
        .unwrap();
        assert!(key.last_used_at.is_none());
        touch_last_used(&pool, key.id, TimeStamp(1_767_225_630))
            .await
            .unwrap();
        let t1 = list_for_user(&pool, u.id.as_str())
            .await
            .unwrap()
            .remove(0)
            .last_used_at
            .unwrap();
        // 30s 内第二次访问被节流
        touch_last_used(&pool, key.id, TimeStamp(1_767_225_660))
            .await
            .unwrap();
        let t2 = list_for_user(&pool, u.id.as_str())
            .await
            .unwrap()
            .remove(0)
            .last_used_at
            .unwrap();
        assert_eq!(t1, t2, "节流窗口内不得重复写");
        // 超过窗口后更新
        touch_last_used(&pool, key.id, TimeStamp(1_767_225_900))
            .await
            .unwrap();
        let t3 = list_for_user(&pool, u.id.as_str())
            .await
            .unwrap()
            .remove(0)
            .last_used_at
            .unwrap();
        assert_ne!(t1, t3);
    }
}
