//! 凭据密文域单源收口(DUBNIUM_V1 D8;UNQUADBIUM 令③:旧域一次性重加密钩子
//! 随迁移体系退役 —— 存量库已全部收敛到新域,全仓唯一解密入口 =
//! `credential_secret::decrypt`,零兼容读路径)。

use sqlx::SqlitePool;

pub async fn backfill_redeem_code_ciphers(
    pool: &SqlitePool,
    secret: &str,
) -> Result<usize, sqlx::Error> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, code FROM wallet_redeem_codes \
         WHERE code_hash IS NULL AND code IS NOT NULL ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    for (id, code) in &rows {
        let hash = crate::crypto::sha256_hex(code.as_bytes());
        let cipher = super::redeem_secret::encrypt(secret, &hash, code).map_err(|e| {
            tracing::error!(error = %e, code_id = id, "redeem cipher seal failed; batch aborted");
            sqlx::Error::PoolTimedOut
        })?;
        let hint = hermes_router_commerce::redeem_code::code_hint(code);
        sqlx::query(
            "UPDATE wallet_redeem_codes \
             SET code_hash = ?, code_cipher = ?, code_hint = ?, code = NULL WHERE id = ?",
        )
        .bind(&hash)
        .bind(&cipher)
        .bind(&hint)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(rows.len())
}
