//! `topup` —— 充值单聚合(BISMUTH_V1):一笔外部收款的状态机与唯一入账编排。
//!
//! 资产:支付通道([`ProviderRow`],凭据密文第五 AAD 域 `hermes-router:payment:{id}`,
//! 解密在呈现层 `api::crypto::payment_secret`)、充值单([`TopupRow`])、
//! 入站尝试台账([`NotifyAttemptRow`])。
//!
//! 不变量(由 `constitution_audit` BI 族 + 行为用例双钉,证据 = 任务书 §8):
//! * **V183** 入 Ledger 的金额只出自服务端裁定;通知申报额永不决定入账额 ——
//!   金额等值下推进条件 UPDATE 谓词([`settle_in_tx`]),结构上不可能按通知额入账;
//! * **V184** 回调必过四闸:验签(呈现层)∧ 单号归属 ∧ 金额等值 ∧ 条件态迁;
//! * **V185** 已捕获资金永不因履约失败而消失 —— 履约域错误在同事务内被捕获并落
//!   `failure_code`,入账行照常提交;SQL 错误才整体回滚(单回到 pending,PSP 重试);
//! * **V186** 余额 SQL 写点封顶 `wallet.rs`,入账复用 [`crate::wallet::adjust_tx`]
//!   原语(kind='topup',ref_id = 充值单 id),零新增第三处余额 SQL;
//! * **V187** 直购履约价 = 订单冻结报价([`crate::subscriptions::subscribe_priced_in_tx`]),
//!   现价差登记 `price_drift_micros`,不按现价履约;
//! * **V191** 通知幂等唯一载体 = 条件态迁(`rows_affected` 判定),禁先读后判;
//! * **V194** 商户单号 = UUIDv7 去连字符,恰 32 hex(上游 `maxLen:32` 实证)。
//!
//! 边界:本模块零 HTTP、零协议字面量(协议差异住 `api::payment::{epay,gmpay}`
//! 防腐层);`user_id` 为不透明串(J-1,存在性由调用方保证)。

use hermes_core_data::TimeStamp;
use hermes_router_ledger::{account as ledger_account, post as ledger_post, types as ledger_types};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::wallet;

// ─── 支付通道(D-05)─────────────────────────────────────────────────────────

/// 通道行。**禁派生 `Serialize`**(V195:密文不出库、出参零密钥材料)。
#[derive(Debug, Clone, FromRow)]
pub struct ProviderRow {
    pub id: i64,
    /// 协议方言闭集(`epay` | `gmpay`;协议差异住 api::payment 适配器)
    pub kind: String,
    pub name: String,
    pub api_base_url: String,
    pub pid: String,
    pub secret_cipher: Vec<u8>,
    /// 出站签名私钥(PEM 密文)。`None` = 该方言无出站签名腿(epay / gmpay 正是)。
    /// 与 `secret_cipher` **同 AAD 域同事务重密封**(TELLUR TL-02:漏一列 = 轮换后
    /// 签名腿单独失效的半坏状态,是「最难查的那类坏」—— 入账仍正常,只有对账腿死)。
    pub private_key_cipher: Option<Vec<u8>>,
    /// 非密文侧参数 JSON(`{appid, serial_no, scene, …}`);形状归适配器,域内零解析。
    pub params: String,
    /// 通道侧币种(TELLUR:钱包账本仍单轨 micro-USD,本列只描述「通道那侧收什么」)
    pub currency: String,
    /// GMPay 可选收款链/币种(空 = PSP 自选/占位单)
    pub network: String,
    pub token: String,
    /// 回调源白名单 CSV(空 = 不判;与受信代理同形,由呈现层用 `shared::net` 判)
    pub notify_allow_cidrs: String,
    pub enabled: i64,
    pub sort_order: i64,
    /// YTTERBIUM_V1 D7(业主令⑦):归档时间戳(0 = 在用;非 0 = 已软删)。
    /// DB 列可空 `INTEGER`,域内归一为 0(时间戳列单向缓冲形态同 `last_login_at` 的
    /// i64 化先例)。
    pub archived_at: i64,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

/// 通道读列清单(两处 SELECT 共用一份 ⇒ 加列不可能只改一处)。
///
/// ⚠ **`COALESCE(...) AS archived_at` 的别名不可省**:`sqlx::FromRow` 按**字段名**
/// 找结果列,裸表达式 `COALESCE(archived_at, 0)` 的列名是整串表达式 ⇒ 派生解构
/// 报 `no column found for name: archived_at`(bismuth_payment 28 例实测)。
const PROVIDER_COLS: &str = "id, kind, name, api_base_url, pid, secret_cipher, \
     private_key_cipher, params, currency, network, token, notify_allow_cidrs, enabled, \
     sort_order, COALESCE(archived_at, 0) AS archived_at, created_at, updated_at";

pub async fn provider_by_id(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<ProviderRow>, sqlx::Error> {
    sqlx::query_as::<_, ProviderRow>(&format!(
        "SELECT {PROVIDER_COLS} FROM payment_providers WHERE id = ?",
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 管理端全集(R8 名称序;`sort_order` 仅作用于用户面展示序)。
///
/// **YTTERBIUM_V1 D7(业主令⑦):默认过滤归档行**(`archived_at IS NULL`)——
/// 软删后列表不可见,但行仍在(历史单 FK 不破、可回查)。
/// UNTRIHEXIUM_V1 令②(2026-11-19):已启用支付通道数(归档行不计)——
/// 「未配置有效的充值功能无法启用充值闸」的判据单源(PUT 写入口 + 建单入口双闸)。
pub async fn enabled_provider_count(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM payment_providers WHERE enabled = 1 AND archived_at IS NULL",
    )
    .fetch_one(pool)
    .await
}

pub async fn list_providers(
    pool: &SqlitePool,
    enabled_only: bool,
) -> Result<Vec<ProviderRow>, sqlx::Error> {
    let filter = if enabled_only {
        " WHERE enabled = 1 AND archived_at IS NULL"
    } else {
        " WHERE archived_at IS NULL"
    };
    sqlx::query_as::<_, ProviderRow>(&format!(
        "SELECT {PROVIDER_COLS} FROM payment_providers{filter} ORDER BY name COLLATE NOCASE, id"
    ))
    .fetch_all(pool)
    .await
}

/// 归档(软删):`archived_at` 置位。返回是否命中行。
pub async fn archive_provider(
    pool: &SqlitePool,
    id: i64,
    now: TimeStamp,
) -> Result<bool, sqlx::Error> {
    let n =
        sqlx::query("UPDATE payment_providers SET archived_at = ?, updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(now)
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected();
    Ok(n > 0)
}

/// 取消归档(恢复在用):`archived_at` 置 NULL。
pub async fn unarchive_provider(
    pool: &SqlitePool,
    id: i64,
    now: TimeStamp,
) -> Result<bool, sqlx::Error> {
    let n =
        sqlx::query("UPDATE payment_providers SET archived_at = NULL, updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected();
    Ok(n > 0)
}

/// 通道建档载荷。**密文由呈现层封装**(主密钥只住装配层,域内零密钥符号 ——
/// 与 `account::senders` 同规);本函数不校验业务形状(kind 闭集 / 数字 PID / 币种),
/// 那些是契约面判据,留在呈现层。
pub struct NewProvider<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub api_base_url: &'a str,
    pub pid: &'a str,
    pub secret_cipher: &'a [u8],
    /// 出站签名私钥密文(wechat / alipay 必填;epay / gmpay 传 `None`)
    pub private_key_cipher: Option<&'a [u8]>,
    /// 非密文侧参数 JSON(适配器负责形状)
    pub params: &'a str,
    pub currency: &'a str,
    pub network: &'a str,
    pub token: &'a str,
    pub notify_allow_cidrs: &'a str,
    pub enabled: bool,
}

#[derive(Debug)]
pub enum ProviderWrite {
    /// `(kind, name)` 唯一冲突(管理端重名)
    Conflict,
    Db(sqlx::Error),
}

fn map_unique(err: sqlx::Error) -> ProviderWrite {
    match err {
        sqlx::Error::Database(db) if db.is_unique_violation() => ProviderWrite::Conflict,
        other => ProviderWrite::Db(other),
    }
}

/// 建档返回自增 id(**事务内两步写**:AAD 域绑定真实行 id ⇒ 插入后须以 id 重密封
/// 密钥。占位密文与终态密文必须同生同灭,故本对函数只在调用方事务内提供,
/// 不给「插完就返回」的池级形态 —— 那会在两步之间留下一个永不解密的坏行)。
pub async fn insert_provider_tx(
    conn: &mut SqliteConnection,
    n: NewProvider<'_>,
    now: TimeStamp,
) -> Result<i64, ProviderWrite> {
    let r = sqlx::query(
        "INSERT INTO payment_providers \
         (kind, name, api_base_url, pid, secret_cipher, private_key_cipher, params, currency, \
          network, token, notify_allow_cidrs, enabled, sort_order, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(n.kind)
    .bind(n.name)
    .bind(n.api_base_url)
    .bind(n.pid)
    .bind(n.secret_cipher)
    .bind(n.private_key_cipher)
    .bind(n.params)
    .bind(n.currency)
    .bind(n.network)
    .bind(n.token)
    .bind(n.notify_allow_cidrs)
    .bind(i64::from(n.enabled))
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(map_unique)?;
    Ok(r.last_insert_rowid())
}

/// 凭据两列写入(**只写传入的那些**;`None` = 该列不动)。
///
/// 两列必须同域同事务重密封:主密钥轮换里漏掉私钥列 ⇒ 入账腿仍正常(它不需要私钥),
/// 只有主动对账与签名创建失败 —— 半坏状态最难归因(判据 `TL-02`)。
/// 「清空私钥列」刻意不提供:kind 建档后不可变,有私钥的方言不会退化成无钥匙形态。
pub async fn set_provider_keys_tx(
    conn: &mut SqliteConnection,
    id: i64,
    secret: Option<&[u8]>,
    private_key: Option<&[u8]>,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    let mut sets: Vec<&str> = Vec::new();
    if secret.is_some() {
        sets.push("secret_cipher = ?");
    }
    if private_key.is_some() {
        sets.push("private_key_cipher = ?");
    }
    if sets.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "UPDATE payment_providers SET {} , updated_at = ? WHERE id = ?",
        sets.join(", ")
    );
    let mut q = sqlx::query(&sql);
    if let Some(v) = secret {
        q = q.bind(v);
    }
    if let Some(v) = private_key {
        q = q.bind(v);
    }
    q.bind(now).bind(id).execute(&mut *conn).await?;
    Ok(())
}

/// 三态补丁:字段为 `None` = 不动(与「显式空串 = 清空可选位」区分,由呈现层裁定)。
#[derive(Default)]
pub struct ProviderPatch<'a> {
    pub kind: Option<&'a str>,
    pub name: Option<&'a str>,
    /// 通道侧币种(与 kind 的配对校验在呈现层,DB 只挡闭集)
    pub currency: Option<&'a str>,
    /// 非密文侧参数 JSON(整体替换;空串 = 清成 `{}`)
    pub params: Option<&'a str>,
    pub api_base_url: Option<&'a str>,
    pub pid: Option<&'a str>,
    pub network: Option<&'a str>,
    pub token: Option<&'a str>,
    pub notify_allow_cidrs: Option<&'a str>,
    pub enabled: Option<bool>,
}

/// 单条 UPDATE 落全部改动(旧形态逐列一条 ⇒ 同一编辑的 `updated_at` 与列值分次提交,
/// 中途失败留下半改状态;SET 片段全部出自代码字面量,值一律占位绑定)。
/// 与 [`set_provider_keys_tx`] 同事务调用(一次编辑 = 一个提交点)。
pub async fn patch_provider_tx(
    conn: &mut SqliteConnection,
    id: i64,
    patch: &ProviderPatch<'_>,
    now: TimeStamp,
) -> Result<(), ProviderWrite> {
    let mut sets: Vec<&str> = Vec::new();
    if patch.kind.is_some() {
        sets.push("kind = ?");
    }
    if patch.name.is_some() {
        sets.push("name = ?");
    }
    if patch.currency.is_some() {
        sets.push("currency = ?");
    }
    if patch.params.is_some() {
        sets.push("params = ?");
    }
    if patch.api_base_url.is_some() {
        sets.push("api_base_url = ?");
    }
    if patch.pid.is_some() {
        sets.push("pid = ?");
    }
    if patch.network.is_some() {
        sets.push("network = ?");
    }
    if patch.token.is_some() {
        sets.push("token = ?");
    }
    if patch.notify_allow_cidrs.is_some() {
        sets.push("notify_allow_cidrs = ?");
    }
    if patch.enabled.is_some() {
        sets.push("enabled = ?");
    }
    if sets.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "UPDATE payment_providers SET {} , updated_at = ? WHERE id = ?",
        sets.join(", ")
    );
    let mut q = sqlx::query(&sql);
    if let Some(v) = patch.kind {
        q = q.bind(v);
    }
    if let Some(v) = patch.name {
        q = q.bind(v);
    }
    if let Some(v) = patch.currency {
        q = q.bind(v);
    }
    if let Some(v) = patch.params {
        q = q.bind(v);
    }
    if let Some(v) = patch.api_base_url {
        q = q.bind(v);
    }
    if let Some(v) = patch.pid {
        q = q.bind(v);
    }
    if let Some(v) = patch.network {
        q = q.bind(v);
    }
    if let Some(v) = patch.token {
        q = q.bind(v);
    }
    if let Some(v) = patch.notify_allow_cidrs {
        q = q.bind(v);
    }
    if let Some(v) = patch.enabled {
        q = q.bind(i64::from(v));
    }
    q.bind(now)
        .bind(id)
        .execute(&mut *conn)
        .await
        .map_err(map_unique)?;
    Ok(())
}

/// 删除;返回是否命中行(存在性守卫在呈现层已做,此处幂等)。
pub async fn delete_provider(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let n = sqlx::query("DELETE FROM payment_providers WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(n > 0)
}

/// 通道是否有历史单(FK RESTRICT 的预检口径:有单 ⇒ 只停不删)。
pub async fn count_topups_for_provider(
    pool: &SqlitePool,
    provider_id: i64,
) -> Result<i64, sqlx::Error> {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallet_topups WHERE provider_id = ?")
        .bind(provider_id)
        .fetch_one(pool)
        .await?;
    Ok(n)
}

// ─── 充值单(D-03 聚合)─────────────────────────────────────────────────────
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct TopupRow {
    pub id: i64,
    /// 商户单号 = UUIDv7 去连字符,恰 32 hex(V194;上游 `maxLen:32` 实证)
    pub topup_no: String,
    pub user_id: String,
    pub provider_id: i64,
    /// `'topup'`(充钱包)| `'plan'`(直购订阅;两意图同一聚合,业主要求 R3)
    pub purpose: String,
    pub plan_id: Option<i64>,
    pub cycle_code: Option<String>,
    /// 冻结报价(micro-USD;服务端裁定,客户端金额永不入账 —— V183)。**入账轴**:
    /// 钱包永远只加这个数,与通道收什么币种无关(TELLUR §1)。
    pub amount_micros: i64,
    /// 通道侧币种(`usd` = 与入账轴同币;`cny` = 微信/支付宝国内主体)
    pub currency: String,
    /// 冻结的通道侧应收额(`currency` 的 micro 单位)。USD 单恒等于 `amount_micros`。
    /// **通知等值比较走这一列**(V183 形态不变:申报额只进谓词,不进出账额)
    pub provider_amount_micros: i64,
    /// 建单冻结的折算率(CNY/USD × 1e6;0 = 同币 1:1)。改动率不回溯本行,
    /// 台账与结果页据此如实标注「这笔按哪个率算」
    pub fx_rate_micros: i64,
    /// 资金轴:`pending|paid|settled|expired|canceled|failed`(C-4)
    pub status: String,
    pub provider_trade_no: Option<String>,
    pub credited_tx_id: Option<i64>,
    /// 权益轴:直购履约结果(不进 status)
    pub subscription_id: Option<i64>,
    /// 现价 − 冻结报价(如实登记,不伪造;Q3 ★A)
    pub price_drift_micros: Option<i64>,
    /// 「已收款未开通」判据 = `status='settled' ∧ failure_code IS NOT NULL`
    pub failure_code: Option<String>,
    /// 收款载体形态(`''` = 未写;`redirect` | `qrcode`,TELLUR 批次二)。
    /// Native 支付的 `code_url` 只在建单应答出现一次 ⇒ 必须落表,否则用户刷新结果页
    /// 就再也拿不回那张二维码(出参可以丢,事实不能丢)。
    pub checkout_kind: String,
    /// PSP 侧收款载体原文(跳转 URL 或 `weixin://…` 串;零密钥零签名材料)
    pub checkout_payload: String,
    pub expires_at: TimeStamp,
    pub paid_at: Option<TimeStamp>,
    pub settled_at: Option<TimeStamp>,
    /// 用户/管理员自助取消时刻与操作者(WO-156 令①;迟到付款仍可入账)
    pub canceled_at: Option<TimeStamp>,
    pub canceled_by: Option<String>,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

#[derive(Debug)]
pub enum TopupError {
    /// 通道不存在(呈现层 404)
    ProviderNotFound,
    /// 通道已停用(呈现层 403/410 档)
    ProviderDisabled,
    /// 计划不存在或已停用(404 防枚举,与订阅面同码)
    PlanNotFound,
    /// 周期未开放(400 `cycle_not_offered`)
    CycleNotOffered,
    /// 充值额非法(≤ 0 或未过呈现层边界;400 `payment_amount_out_of_range`)
    InvalidAmount,
    /// 人民币通道未配置折算率(400 `payment_fx_unconfigured`;TELLUR Q-A:
    /// 不猜率、不静默 1:1 —— 人民币价必须由经营者显式背书)
    FxUnconfigured,
    /// 同用户在途待付单已达上限(409 `payment_order_limit_reached`;带现存单号供续付)
    PendingLimitExceeded {
        limit: i64,
        existing_topup_no: Option<String>,
    },
    /// 同用户当日充值累计已超上限(409 `payment_daily_limit_exceeded`)
    DailyLimitExceeded {
        limit_micros: i64,
        used_micros: i64,
    },
    Db(sqlx::Error),
}

impl From<sqlx::Error> for TopupError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

/// 通道侧应收额(micro)= 入账额(USD micro)× 冻结折算率,**归整到该币种最小可收单位
/// 后再回灌 micros**。
///
/// 归整是必需的而非装饰:微信 `amount.total` 以分报、支付宝 `total_amount` 两位小数,
/// 若把未归整的 raw 值送出去,PSP 回过来的分位金额与冻结值必然差 ≤ 0.01 ⇒
/// 等值谓词把真实已付的通知全部拒收,且外观上像「通道坏了」。
/// 汇率单位 = CNY/USD × 1e6(0 = 未配置;USD 通道不走本式)。
pub fn frozen_provider_amount_micros(
    currency: &str,
    amount_micros: i64,
    fx_rate_micros: i64,
) -> Option<i64> {
    if currency == "usd" {
        return Some(amount_micros);
    }
    if currency != "cny" || amount_micros <= 0 || fx_rate_micros <= 0 {
        return None;
    }
    // 一次舍入到位:fen = usd × rate / 1e10(1e6 是率的 micro 位、1e4 是分位),
    // 半进位。刻意不做「先舍到 micro 再舍到分」的双重舍入 —— 那会在半分界上多算一分。
    // 上界核对:amount ≤ 1e10 micro(1 万美元)、rate ≤ 1e9(1000 CNY/USD)⇒ 积 ≤ 1e19,
    // 未超 i64(9.22e18)?超了 —— 故先除后乘,把量级压回安全区(见下)。
    // 现实输入(≤ $10,000 × ≤ 1000 率)积 ≤ 1e16,不会溢出;为挡住越界配置,
    // 这里用 checked_mul 兜底:失手即 None ⇒ 400,而不是回绕出一个错金额。
    let product = amount_micros.checked_mul(fx_rate_micros)?;
    let fen = (product + 5_000_000_000) / 10_000_000_000;
    Some(fen * 10_000)
}

/// 事务内创建(调用方持有 `BEGIN IMMEDIATE`;呈现层与幂等预留同事务编排)。
#[allow(clippy::too_many_arguments)]
pub async fn create_topup_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    provider_id: i64,
    purpose: &str,
    plan_id: Option<i64>,
    cycle: Option<String>,
    amount_micros: i64,
    fx_rate_micros: i64,
    ttl_secs: i64,
    now: TimeStamp,
) -> Result<TopupRow, TopupError> {
    debug_assert!(ttl_secs > 0, "topup ttl must be positive");
    // 单连接测试池纪律:分类所需信息一次取齐,禁在事务持连接期间再向池借连接
    let (_prov_id, enabled, currency) = sqlx::query_as::<_, (i64, i64, String)>(
        "SELECT id, enabled, currency FROM payment_providers WHERE id = ?",
    )
    .bind(provider_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(TopupError::ProviderNotFound)?;
    if enabled != 1 {
        return Err(TopupError::ProviderDisabled);
    }
    // IRIDIUM_V1 令⑬：订阅计划已删除 ⇒ 充值单只剩「充钱包」一种意图。
    // 旧 `purpose='plan'` 直购腿（冻结计划现价 + 履约订阅）整体退役。
    let _ = (plan_id, cycle);
    if purpose != "topup" {
        return Err(TopupError::InvalidAmount);
    }
    if amount_micros <= 0 {
        return Err(TopupError::InvalidAmount);
    }
    let (plan_id, cycle_code, amount): (Option<i64>, Option<String>, i64) =
        (None, None, amount_micros);
    // 通道侧应收额(TELLUR:人民币通道先归整到分再冻结;未配置率 ⇒ 拒建单)
    let provider_amount = frozen_provider_amount_micros(&currency, amount, fx_rate_micros)
        .ok_or(TopupError::FxUnconfigured)?;
    // V194:UUIDv7 去连字符 = 32 hex(上游 order_id maxLen:32 实证)
    let topup_no = uuid::Uuid::now_v7().simple().to_string();
    debug_assert_eq!(topup_no.len(), 32);
    sqlx::query(
        "INSERT INTO wallet_topups \
         (topup_no, user_id, provider_id, purpose, plan_id, cycle_code, amount_micros, \
          currency, provider_amount_micros, fx_rate_micros, \
          status, expires_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?)",
    )
    .bind(&topup_no)
    .bind(user_id)
    .bind(provider_id)
    .bind(purpose)
    .bind(plan_id)
    .bind(cycle_code)
    .bind(amount)
    .bind(&currency)
    .bind(provider_amount)
    .bind(if currency == "usd" { 0 } else { fx_rate_micros })
    .bind(now.epoch() + ttl_secs)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    sqlx::query_as::<_, TopupRow>(&format!(
        "SELECT {TOPUP_COLS} FROM wallet_topups WHERE topup_no = ?"
    ))
    .bind(&topup_no)
    .fetch_one(&mut *conn)
    .await
    .map_err(TopupError::Db)
}

/// WO-156 令①:同用户在途单上限 + 当日累计上限(调用方持事务;先判后写同事务)。
/// `max_pending <= 0` 与 `daily_limit_micros <= 0` = 对应闸关闭。
pub async fn enforce_topup_limits_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    amount_micros: i64,
    max_pending: i64,
    daily_limit_micros: i64,
    now: TimeStamp,
) -> Result<(), TopupError> {
    // 过期未扫的单不占额(expires_at > now);取消/失败/过期单不计入日累计。
    if max_pending > 0 {
        let pending: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM wallet_topups \
             WHERE user_id = ? AND status = 'pending' AND expires_at > ?",
        )
        .bind(user_id)
        .bind(now)
        .fetch_one(&mut *conn)
        .await?;
        if pending >= max_pending {
            let existing: Option<String> = sqlx::query_scalar(
                "SELECT topup_no FROM wallet_topups \
                 WHERE user_id = ? AND status = 'pending' AND expires_at > ? \
                 ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .bind(user_id)
            .bind(now)
            .fetch_optional(&mut *conn)
            .await?;
            return Err(TopupError::PendingLimitExceeded {
                limit: max_pending,
                existing_topup_no: existing,
            });
        }
    }
    if daily_limit_micros > 0 {
        let day_start = hermes_core_primitives::time::utc_day_start(now.epoch());
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(amount_micros), 0) FROM wallet_topups \
             WHERE user_id = ? AND created_at >= ? AND status IN ('pending','paid','settled')",
        )
        .bind(user_id)
        .bind(day_start)
        .fetch_one(&mut *conn)
        .await?;
        if used.saturating_add(amount_micros) > daily_limit_micros {
            return Err(TopupError::DailyLimitExceeded {
                limit_micros: daily_limit_micros,
                used_micros: used,
            });
        }
    }
    Ok(())
}

/// 创建充值单(爽约闸的事务包装 = 呈现面使用;V183 报价冻结)。
#[allow(clippy::too_many_arguments)]
pub async fn create_topup_guarded(
    pool: &SqlitePool,
    user_id: &str,
    provider_id: i64,
    purpose: &str,
    plan_id: Option<i64>,
    cycle: Option<String>,
    amount_micros: i64,
    fx_rate_micros: i64,
    ttl_secs: i64,
    max_pending: i64,
    daily_limit_micros: i64,
    now: TimeStamp,
) -> Result<TopupRow, TopupError> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    enforce_topup_limits_tx(
        &mut tx,
        user_id,
        amount_micros,
        max_pending,
        daily_limit_micros,
        now,
    )
    .await?;
    let row = create_topup_tx(
        &mut tx,
        user_id,
        provider_id,
        purpose,
        plan_id,
        cycle,
        amount_micros,
        fx_rate_micros,
        ttl_secs,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(row)
}

/// 创建充值单(报价事务):服务端裁定金额并冻结(V183)。
/// `purpose='topup'` 时 `amount_micros` 由呈现层经 settings 界 clamp 后传入;
/// `purpose='plan'` 时金额一律取 `plan_cycles` 现价(`price_for`),入参金额被忽略。
#[allow(clippy::too_many_arguments)]
pub async fn create_topup(
    pool: &SqlitePool,
    user_id: &str,
    provider_id: i64,
    purpose: &str,
    plan_id: Option<i64>,
    cycle: Option<String>,
    amount_micros: i64,
    fx_rate_micros: i64,
    ttl_secs: i64,
    now: TimeStamp,
) -> Result<TopupRow, TopupError> {
    create_topup_guarded(
        pool,
        user_id,
        provider_id,
        purpose,
        plan_id,
        cycle,
        amount_micros,
        fx_rate_micros,
        ttl_secs,
        0,
        0,
        now,
    )
    .await
}

pub async fn find_topup_by_no(
    pool: &SqlitePool,
    topup_no: &str,
) -> Result<Option<TopupRow>, sqlx::Error> {
    sqlx::query_as::<_, TopupRow>(&format!(
        "SELECT {} FROM wallet_topups WHERE topup_no = ?",
        TOPUP_COLS
    ))
    .bind(topup_no)
    .fetch_optional(pool)
    .await
}

pub async fn find_topup_by_id(pool: &SqlitePool, id: i64) -> Result<Option<TopupRow>, sqlx::Error> {
    sqlx::query_as::<_, TopupRow>(&format!(
        "SELECT {TOPUP_COLS} FROM wallet_topups WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

const TOPUP_COLS: &str = "id, topup_no, user_id, provider_id, purpose, plan_id, cycle_code, \
     amount_micros, currency, provider_amount_micros, fx_rate_micros, status, provider_trade_no, credited_tx_id, subscription_id, \
     price_drift_micros, failure_code, checkout_kind, checkout_payload, expires_at, paid_at, settled_at, canceled_at, canceled_by, created_at, updated_at";

// ─── 结算单点(唯一入账编排;V183/V184/V185/V191)───────────────────────────

#[derive(Debug)]
pub enum SettleError {
    /// 单不存在 / provider 不匹配(呈现层记 `rejected_unknown`,回非 2xx)
    UnknownOrder,
    /// 通知金额 ≠ 冻结报价(V183;呈现层记 `rejected_amount` + 管理端可见)
    AmountMismatch,
    /// 单已被作废/失败等不可迁移态(`rejected_state`)
    BadState,
    /// 已入账的重复通知(V191;呈现层 ack 200 `success` = 幂等成功,PSP 停止重投)
    Duplicate,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for SettleError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

/// 结算结果。`Duplicate` = 已入账(重复通知),呈现层 ack 200(幂等成功)。
#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // 结算结果一次一形;Box 反增一次解引用
pub enum SettleOutcome {
    Duplicate,
    Settled {
        topup: TopupRow,
        /// 迟到入账标记(单原为 expired;过期是我方时钟,收款是外部事实)
        was_expired: bool,
    },
}

/// 结算单点(BISMUTH V-006/V-007 的解)。调用方持有 `BEGIN IMMEDIATE` 事务。
///
/// 序:条件态迁(金额等值进谓词)→ `wallet::adjust_tx` 入账 → 单落 `settled` →
/// 直购履约(域错误在**同事务内**捕获落 `failure_code`,入账不回滚 —— V185;
/// SQL 错误向上传播 = 整体回滚,单回 pending,PSP 按其重试策略重投)。
#[allow(clippy::too_many_arguments)] // 仓储形态:参数即谓词,结构体分组反增映射层
pub async fn settle_in_tx(
    conn: &mut SqliteConnection,
    topup_no: &str,
    provider_id: i64,
    trade_no: &str,
    captured_micros: i64,
    now: TimeStamp,
) -> Result<SettleOutcome, SettleError> {
    // ① 读行归类(BEGIN IMMEDIATE 串行化下无并发写;**迁移本身仍是条件 UPDATE**
    //    = V191 的守护不变,读仅用于归类与迟到标记)
    let row = sqlx::query_as::<_, TopupRow>(&format!(
        "SELECT {TOPUP_COLS} FROM wallet_topups WHERE topup_no = ?"
    ))
    .bind(topup_no)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(SettleError::UnknownOrder)?;
    if row.provider_id != provider_id {
        return Err(SettleError::UnknownOrder);
    }
    match row.status.as_str() {
        // 已入账的重复通知 = 幂等成功(回 200),PSP 停止重投(V191)
        "paid" | "settled" => return Err(SettleError::Duplicate),
        // WO-156 令①:取消/失败单的迟到付款仍入账 —— 收款是外部事实,
        // 本地状态不得否决已捕获资金;`was_expired` 作为「迟到」标记统一承载。
        _ => {}
    }
    let was_expired = matches!(row.status.as_str(), "expired" | "canceled" | "failed");
    // 条件态迁:金额等值进 SQL 谓词 ⇒ 按通知额入账在结构上不可表达(V183)
    let migrated = sqlx::query(
        "UPDATE wallet_topups SET status = 'paid', provider_trade_no = ?, paid_at = ?, updated_at = ? \
         WHERE topup_no = ? AND provider_id = ? \
           AND status IN ('pending','expired','canceled','failed') AND provider_amount_micros = ?",
    )
    .bind(trade_no)
    .bind(now)
    .bind(now)
    .bind(topup_no)
    .bind(provider_id)
    .bind(captured_micros)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if migrated == 0 {
        // pending/expired 但条件未中 = 金额不等(V183 的归类面)
        return Err(SettleError::AmountMismatch);
    }
    // ② 入账:唯一原语复用(V186;kind='topup',ref_id = 充值单 id —— 与
    //    ARCHITECTURE §8.4 预留形态逐字一致,钱包域零改)
    //    RUTHERFORDIUM D3(RT-C4,Q-10/A):充值**先冲抵本人未清欠额**(FIFO,单事务)
    //    —— 钱包入账 = 充值额 − 冲抵额;冲抵额由清账分录 借 PSP_CLEARING /
    //    贷 PLATFORM_RECEIVABLE 承接(资产归零路径;切片账 receivable 推进)。
    let cleared = crate::receivable::offset_tx(conn, &row.user_id, row.amount_micros, now)
        .await
        .map_err(SettleError::Db)?;
    let wallet_credit = row.amount_micros - cleared;
    // 全额冲抵 ⇒ 无钱包入账行(credited_tx_id 记 NULL;资金事实由清账分录承载)
    let ledger: Option<wallet::TransactionRow> = if wallet_credit > 0 {
        wallet::adjust_tx(
            conn,
            &row.user_id,
            wallet_credit,
            "topup",
            &format!("在线充值 {}", row.topup_no),
            Some(&row.id.to_string()),
            now,
        )
        .await?
    } else {
        None
    };
    // ②′ PLUTONIUM_V1 D2：同一事务落复式充值交易（PSP_CLEARING → USER_WALLET）。
    ledger_account::ensure_user_accounts_tx(conn, &row.user_id)
        .await
        .map_err(|e| SettleError::Db(sqlx::Error::Protocol(e.to_string())))?;
    let psp = ledger_account::account_by_code_tx(
        conn,
        "PSP_CLEARING",
        ledger_types::OwnerKind::Platform,
        None,
        "usd",
    )
    .await
    .map_err(|e| SettleError::Db(sqlx::Error::Protocol(e.to_string())))?
    .ok_or(SettleError::Db(sqlx::Error::Protocol(
        "PSP_CLEARING missing".into(),
    )))?;
    let wallet_acc = ledger_account::account_by_code_tx(
        conn,
        "USER_WALLET",
        ledger_types::OwnerKind::User,
        Some(&row.user_id),
        "usd",
    )
    .await
    .map_err(|e| SettleError::Db(sqlx::Error::Protocol(e.to_string())))?
    .ok_or(SettleError::Db(sqlx::Error::Protocol(
        "USER_WALLET missing".into(),
    )))?;
    if wallet_credit > 0 {
        let topup_txn = ledger_types::NewTransaction::two_legs(
            format!("topup:{}", row.topup_no),
            ledger_types::TxnType::Topup,
            "topup",
            row.topup_no.clone(),
            psp.id,
            wallet_acc.id,
            wallet_credit,
            Some(format!("topup:{}", row.topup_no)),
        );
        ledger_post::post_transaction_tx(conn, topup_txn)
            .await
            .map_err(|e| SettleError::Db(sqlx::Error::Protocol(e.to_string())))?;
    }
    if cleared > 0 {
        // RT-C4 清账分录:借 PSP_CLEARING / 贷 PLATFORM_RECEIVABLE(冲抵额)
        let recv = ledger_account::account_by_code_tx(
            conn,
            "PLATFORM_RECEIVABLE",
            ledger_types::OwnerKind::Platform,
            None,
            "usd",
        )
        .await
        .map_err(|e| SettleError::Db(sqlx::Error::Protocol(e.to_string())))?
        .ok_or(SettleError::Db(sqlx::Error::Protocol(
            "PLATFORM_RECEIVABLE missing".into(),
        )))?;
        let clear_txn = ledger_types::NewTransaction::two_legs(
            format!("receivable:{}", row.topup_no),
            ledger_types::TxnType::Adjustment,
            "receivable",
            row.topup_no.clone(),
            psp.id,
            recv.id,
            cleared,
            Some(format!("receivable:{}", row.topup_no)),
        );
        ledger_post::post_transaction_tx(conn, clear_txn)
            .await
            .map_err(|e| SettleError::Db(sqlx::Error::Protocol(e.to_string())))?;
    }
    // UNTRITRIUM_V1 D1(第一百三十一次业主令①):充值 = **平台账户出账给用户**
    // (业主明令:充值不是凭空铸币,由平台账户支付)。钱包入账额(= 充值额 −
    // 应收冲抵)与平台账户等额反向**同事务配对**;用户已付真金白银 ⇒ 刚性负债
    // 走无条件镜像(平台头寸不得拒付)。应收冲抵部分(cleared)是对账面清账,
    // 非钱包流动,不进对公净头寸。
    if wallet_credit > 0 {
        crate::platform_wallet::mirror_unconditional_tx(
            conn,
            crate::platform_wallet::PlatformEntryKind::Transfer,
            -wallet_credit,
            "user",
            Some(&row.user_id),
            "topup",
            Some(&row.topup_no),
            "在线充值出账",
            now,
        )
        .await
        .map_err(SettleError::Db)?;
    }
    // ③ 单落 settled(钱到这里已安全;此后只做权益半区)
    let topup_id = row.id;
    sqlx::query(
        "UPDATE wallet_topups SET status = 'settled', credited_tx_id = ?, settled_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(ledger.as_ref().map(|t| t.id))
    .bind(now)
    .bind(now)
    .bind(topup_id)
    .execute(&mut *conn)
    .await?;
    let topup = sqlx::query_as::<_, TopupRow>(&format!(
        "SELECT {TOPUP_COLS} FROM wallet_topups WHERE id = ?"
    ))
    .bind(topup_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(SettleOutcome::Settled { topup, was_expired })
}

/// 管理端手工补单(Q5 ★A;四重约束的库内半区:仅 pending/expired、金额必须
/// 等于冻结报价 —— 由 [`settle_in_tx`] 的条件谓词天然承担;force/admin_events
/// 属呈现层职责)。
pub async fn settle_manual(
    pool: &SqlitePool,
    topup_id: i64,
    trade_no: &str,
    now: TimeStamp,
) -> Result<SettleOutcome, SettleError> {
    let row = find_topup_by_id(pool, topup_id)
        .await?
        .ok_or(SettleError::UnknownOrder)?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // 等值轴必须与通知腿同源 = **通道侧冻结额**(TELLUR)。旧形态传 `amount_micros`
    // (USD 入账轴):USD 单两列同值所以无人察觉,而人民币单每次对账/手工补单都必然
    // `AmountMismatch` ⇒ 「人民币通道没有对账出路」这条能力缺口正是 V185 要防的
    // (已收款不能无处可去)。判据 = `bismuth_payment::wechat_reconcile_works_without_provider_trade_no`。
    let out = settle_in_tx(
        &mut tx,
        &row.topup_no,
        row.provider_id,
        trade_no,
        row.provider_amount_micros,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(out)
}

/// 对账腿半区 A:过期收敛(条件态迁,批上限防首跑风暴;先例 `materialize_expired`)。
pub async fn expire_pending(
    pool: &SqlitePool,
    now: TimeStamp,
    cap: i64,
) -> Result<u64, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE wallet_topups SET status = 'expired', updated_at = ? \
         WHERE id IN (SELECT id FROM wallet_topups WHERE status = 'pending' AND expires_at < ? LIMIT ?)",
    )
    .bind(now)
    .bind(now)
    .bind(cap)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n)
}

/// 对账腿半区 B:待主动查询的 pending 单(GMPay 通道;EPay 无查询腿 = V192 诚实声明)。
pub async fn pending_for_probe(
    pool: &SqlitePool,
    provider_id: i64,
    created_before: TimeStamp,
    cap: i64,
) -> Result<Vec<TopupRow>, sqlx::Error> {
    sqlx::query_as::<_, TopupRow>(&format!(
        "SELECT {TOPUP_COLS} FROM wallet_topups \
         WHERE provider_id = ? AND status = 'pending' AND created_at < ? \
         ORDER BY created_at LIMIT ?"
    ))
    .bind(provider_id)
    .bind(created_before)
    .bind(cap)
    .fetch_all(pool)
    .await
}

/// 管理端订单台账(分页 + 筛选;时间序倒排,R8 功能序豁免同流水)。
/// UNHEXBIUM W2(令②):`statuses` 由单值改**集合**(空 = 不过滤)——
/// 用户面「历史单」= 终态集合,待付单在顶区单列;旧单值过滤下历史列表混入待付行、
/// `total` 被污染(分页器「坏」的表象之一)。
pub async fn list_topups_paged(
    pool: &SqlitePool,
    statuses: &[&str],
    user_id: Option<&str>,
    provider_id: Option<i64>,
    unsettled_only: bool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<TopupRow>, i64), sqlx::Error> {
    let mut clauses: Vec<String> = Vec::new();
    if !statuses.is_empty() {
        let holes = std::iter::repeat_n("?", statuses.len())
            .collect::<Vec<_>>()
            .join(",");
        clauses.push(format!("status IN ({holes})"));
    }
    if user_id.is_some() {
        clauses.push("user_id = ?".into());
    }
    if provider_id.is_some() {
        clauses.push("provider_id = ?".into());
    }
    if unsettled_only {
        clauses.push("failure_code IS NOT NULL".into());
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    // 筛选位按需绑定(空集合 = 不占位;超绑在 sqlx/SQLite = datatype mismatch)
    let count_sql = format!("SELECT COUNT(*) FROM wallet_topups{where_sql}");
    let mut count = sqlx::query_scalar::<_, i64>(&count_sql);
    for st in statuses {
        count = count.bind(st);
    }
    if user_id.is_some() {
        count = count.bind(user_id);
    }
    if provider_id.is_some() {
        count = count.bind(provider_id);
    }
    let total: i64 = count.fetch_one(pool).await?;
    let rows_sql = format!(
        "SELECT {TOPUP_COLS} FROM wallet_topups{where_sql} ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?"
    );
    let mut rows_q = sqlx::query_as::<_, TopupRow>(&rows_sql);
    for st in statuses {
        rows_q = rows_q.bind(st);
    }
    if user_id.is_some() {
        rows_q = rows_q.bind(user_id);
    }
    if provider_id.is_some() {
        rows_q = rows_q.bind(provider_id);
    }
    let rows = rows_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

/// 出站创建成功后回填 PSP 交易号(对账腿自然键半区;GMPay 有,EPay None 不调)。
/// 建单应答回写(收款载体 + 可选 PSP 交易号;TELLUR 批次二把载体并入同一条件写)。
///
/// 谓词 `checkout_payload = ''` = 「只写第一次」:与 V191 同一条纪律 —— 回写的幂等
/// 由条件态迁承载,不做「先读后判」(并发下会互相覆盖)。`trade_no` 走 COALESCE:
/// 微信 Native 建单期无号,查询/通知期才出现,不得被这里的 NULL 洗掉已有值。
pub async fn attach_checkout(
    pool: &SqlitePool,
    topup_id: i64,
    trade_no: Option<&str>,
    kind: &str,
    payload: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE wallet_topups \
         SET provider_trade_no = COALESCE(provider_trade_no, ?), \
             checkout_kind = ?, checkout_payload = ?, updated_at = ? \
         WHERE id = ? AND checkout_payload = ''",
    )
    .bind(trade_no)
    .bind(kind)
    .bind(payload)
    .bind(TimeStamp::now())
    .bind(topup_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 管理员作废(仅未收款单;已收款不可作废 —— 资金事实不可否决)。
pub async fn cancel_pending(
    pool: &SqlitePool,
    topup_id: i64,
    now: TimeStamp,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE wallet_topups SET status = 'canceled', canceled_at = ?, updated_at = ? \
         WHERE id = ? AND status = 'pending'",
    )
    .bind(now)
    .bind(now)
    .bind(topup_id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// 用户自助取消结果(WO-156 令①)。
#[derive(Debug)]
pub enum CancelOutcome {
    /// 本次成功取消
    Canceled(TopupRow),
    /// 已是取消态(幂等回 200,不重复记时)
    AlreadyCanceled(TopupRow),
    /// 已收款/已结算/已失败等不可取消态(409)
    NotCancelable(TopupRow),
    /// 单不存在或不属于该用户(404;不泄露存在性)
    NotFound,
}

/// 用户自助取消(仅 `pending`;属主谓词进 SQL,幂等)。
///
/// 迟到付款仍可入账(`settle_in_tx` 放行 canceled)—— 本地取消只表达「用户意图终止」,
/// 不否决外部已捕获资金;PSP 侧关单由 `Protocol::cancel` 能力位 best-effort。
pub async fn cancel_pending_for_user(
    pool: &SqlitePool,
    topup_no: &str,
    user_id: &str,
    now: TimeStamp,
) -> Result<CancelOutcome, sqlx::Error> {
    let Some(row) = find_topup_by_no(pool, topup_no).await? else {
        return Ok(CancelOutcome::NotFound);
    };
    if row.user_id != user_id {
        return Ok(CancelOutcome::NotFound);
    }
    if row.status == "canceled" {
        return Ok(CancelOutcome::AlreadyCanceled(row));
    }
    if row.status != "pending" {
        return Ok(CancelOutcome::NotCancelable(row));
    }
    let n = sqlx::query(
        "UPDATE wallet_topups SET status = 'canceled', canceled_at = ?, canceled_by = ?, updated_at = ? \
         WHERE topup_no = ? AND user_id = ? AND status = 'pending'",
    )
    .bind(now)
    .bind(user_id)
    .bind(now)
    .bind(topup_no)
    .bind(user_id)
    .execute(pool)
    .await?
    .rows_affected();
    let Some(row) = find_topup_by_no(pool, topup_no).await? else {
        return Ok(CancelOutcome::NotFound);
    };
    Ok(if n > 0 {
        CancelOutcome::Canceled(row)
    } else if row.status == "canceled" {
        CancelOutcome::AlreadyCanceled(row)
    } else {
        CancelOutcome::NotCancelable(row)
    })
}

/// 对账发现 PSP 终态失败(WO-156 令①):pending/expired → failed + 原因码。
/// 非目标态零作用(返回 false);迟到成功仍走 `settle_in_tx` 入账。
pub async fn mark_failed(
    pool: &SqlitePool,
    topup_no: &str,
    reason: &str,
    now: TimeStamp,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE wallet_topups SET status = 'failed', failure_code = ?, updated_at = ? \
         WHERE topup_no = ? AND status IN ('pending','expired')",
    )
    .bind(reason)
    .bind(now)
    .bind(topup_no)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n > 0)
}

// ─── 入站尝试台账(D-06 证据面)─────────────────────────────────────────────

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct NotifyAttemptRow {
    pub id: i64,
    pub provider_id: i64,
    pub topup_no: Option<String>,
    /// 闭集:`accepted|duplicate|rejected_signature|rejected_amount|rejected_state|rejected_unknown|rejected_ip|rejected_provider_disabled`
    pub outcome: String,
    pub source_ip: Option<String>,
    /// 规范化参数串的 sha256(剔除签名值)= 去重与取证锚,零密钥材料
    pub digest: String,
    /// ≤512B 脱敏片段(签名值由写入方置 ***)
    pub excerpt: Option<String>,
    pub created_at: TimeStamp,
}

/// 台账写入(尽力而为:侧账失败只影响取证,禁因它回滚已入账资金 —— 任务书 §7.9-9)。
#[allow(clippy::too_many_arguments)] // 仓储形态:参数即谓词,结构体分组反增映射层
pub async fn record_attempt(
    pool: &SqlitePool,
    provider_id: i64,
    topup_no: Option<&str>,
    outcome: &str,
    source_ip: Option<&str>,
    digest: &str,
    excerpt: Option<&str>,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO payment_notify_attempts \
         (provider_id, topup_no, outcome, source_ip, digest, excerpt, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(provider_id)
    .bind(topup_no)
    .bind(outcome)
    .bind(source_ip)
    .bind(digest)
    .bind(excerpt)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_attempts_paged(
    pool: &SqlitePool,
    provider_id: Option<i64>,
    outcome: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<NotifyAttemptRow>, i64), sqlx::Error> {
    let mut clauses: Vec<String> = Vec::new();
    if provider_id.is_some() {
        clauses.push("provider_id = ?".into());
    }
    if outcome.is_some() {
        clauses.push("outcome = ?".into());
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    let count_sql = format!("SELECT COUNT(*) FROM payment_notify_attempts{where_sql}");
    let mut count = sqlx::query_scalar::<_, i64>(&count_sql);
    if provider_id.is_some() {
        count = count.bind(provider_id);
    }
    if outcome.is_some() {
        count = count.bind(outcome);
    }
    let total: i64 = count.fetch_one(pool).await?;
    let rows_sql = format!(
        "SELECT id, provider_id, topup_no, outcome, source_ip, digest, excerpt, created_at \
         FROM payment_notify_attempts{where_sql} ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?"
    );
    let mut rows_q = sqlx::query_as::<_, NotifyAttemptRow>(&rows_sql);
    if provider_id.is_some() {
        rows_q = rows_q.bind(provider_id);
    }
    if outcome.is_some() {
        rows_q = rows_q.bind(outcome);
    }
    let rows = rows_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

/// 台账清理(保留期常量 30 天,呈现层任务调用;ceiling:改 settings 键需四端对等,
/// 在册先例 = `FLOW_TTL_SECS` 安全窗口不设键,此处为磁盘偏好,同法从简)。
pub async fn purge_attempts(
    pool: &SqlitePool,
    before: TimeStamp,
    cap: i64,
) -> Result<u64, sqlx::Error> {
    let n = sqlx::query(
        "DELETE FROM payment_notify_attempts WHERE id IN \
         (SELECT id FROM payment_notify_attempts WHERE created_at < ? LIMIT ?)",
    )
    .bind(before)
    .bind(cap)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seed_user(pool: &sqlx::SqlitePool) -> String {
        let name = format!("biu{}", uuid::Uuid::now_v7().simple());
        let u = hermes_router_account::store::register_auto(pool, &name, None, "h")
            .await
            .unwrap();
        u.id
    }

    async fn seed_provider(pool: &sqlx::SqlitePool, name: &str, enabled: bool) -> i64 {
        let now = TimeStamp::now();
        sqlx::query(
            "INSERT INTO payment_providers \
             (kind, name, api_base_url, pid, secret_cipher, currency, enabled, created_at, updated_at) \
             VALUES ('gmpay', ?, 'https://pay.example.com', '1000', ?, 'usd', ?, ?, ?)",
        )
        .bind(name)
        .bind(&[1u8, 2, 3][..])
        .bind(enabled as i64)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .unwrap()
        .last_insert_rowid()
    }

    async fn settle(
        pool: &sqlx::SqlitePool,
        topup_no: &str,
        provider_id: i64,
        trade_no: &str,
        captured: i64,
    ) -> Result<SettleOutcome, SettleError> {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = settle_in_tx(
            &mut tx,
            topup_no,
            provider_id,
            trade_no,
            captured,
            TimeStamp::now(),
        )
        .await?;
        tx.commit().await.unwrap();
        Ok(out)
    }

    #[tokio::test]
    async fn topup_no_is_32_hex_and_create_freezes_server_amount() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = seed_user(&pool).await;
        let pid = seed_provider(&pool, "prov-a", true).await;
        let row = create_topup(
            &pool,
            &uid,
            pid,
            "topup",
            None,
            None,
            5_000_000,
            0,
            900,
            TimeStamp::now(),
        )
        .await
        .unwrap();
        assert_eq!(row.status, "pending");
        assert_eq!(row.amount_micros, 5_000_000);
        assert_eq!(row.topup_no.len(), 32);
        assert!(row.topup_no.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(row.expires_at.epoch() > TimeStamp::now().epoch());
    }

    #[tokio::test]
    async fn create_rejects_disabled_missing_and_bad_amount() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = seed_user(&pool).await;
        let off = seed_provider(&pool, "prov-off", false).await;
        assert!(matches!(
            create_topup(
                &pool,
                &uid,
                off,
                "topup",
                None,
                None,
                5_000_000,
                0,
                900,
                TimeStamp::now()
            )
            .await,
            Err(TopupError::ProviderDisabled)
        ));
        assert!(matches!(
            create_topup(
                &pool,
                &uid,
                99999,
                "topup",
                None,
                None,
                5_000_000,
                0,
                900,
                TimeStamp::now()
            )
            .await,
            Err(TopupError::ProviderNotFound)
        ));
        let on = seed_provider(&pool, "prov-on", true).await;
        assert!(matches!(
            create_topup(
                &pool,
                &uid,
                on,
                "topup",
                None,
                None,
                0,
                0,
                900,
                TimeStamp::now()
            )
            .await,
            Err(TopupError::InvalidAmount)
        ));
    }

    #[tokio::test]
    async fn settle_credits_wallet_once_and_duplicate_is_idempotent() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = seed_user(&pool).await;
        let pid = seed_provider(&pool, "prov-settle", true).await;
        let row = create_topup(
            &pool,
            &uid,
            pid,
            "topup",
            None,
            None,
            10_000_000,
            0,
            900,
            TimeStamp::now(),
        )
        .await
        .unwrap();
        let out = settle(&pool, &row.topup_no, pid, "psp-trade-1", 10_000_000)
            .await
            .unwrap();
        let SettleOutcome::Settled { topup, was_expired } = out else {
            panic!("expected settled");
        };
        assert!(!was_expired);
        assert_eq!(topup.status, "settled");
        assert!(topup.credited_tx_id.is_some());
        assert_eq!(wallet::balance(&pool, &uid).await.unwrap(), 10_000_000);
        // 流水回查:kind='topup',ref_id = 充值单 id(ARCHITECTURE §8.4 预留形态)
        let ledger: (String, i64, String) = sqlx::query_as(
            "SELECT kind, amount_micros, ref_id FROM wallet_transactions WHERE id = ?",
        )
        .bind(topup.credited_tx_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(ledger.0, "topup");
        assert_eq!(ledger.1, 10_000_000);
        assert_eq!(ledger.2, row.id.to_string());
        // 重复通知 = Duplicate,余额零变(V191)
        let again = settle(&pool, &row.topup_no, pid, "psp-trade-1", 10_000_000).await;
        assert!(matches!(again, Err(SettleError::Duplicate)));
        assert_eq!(wallet::balance(&pool, &uid).await.unwrap(), 10_000_000);
    }

    #[tokio::test]
    async fn settle_rejects_amount_mismatch_unknown_order_and_late_after_cancel() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = seed_user(&pool).await;
        let pid = seed_provider(&pool, "prov-guard", true).await;
        let row = create_topup(
            &pool,
            &uid,
            pid,
            "topup",
            None,
            None,
            10_000_000,
            0,
            900,
            TimeStamp::now(),
        )
        .await
        .unwrap();
        // 金额不等(少收/多收同码;V183)
        for captured in [9_999_999, 10_000_001] {
            assert!(matches!(
                settle(&pool, &row.topup_no, pid, "t", captured).await,
                Err(SettleError::AmountMismatch)
            ));
        }
        assert_eq!(wallet::balance(&pool, &uid).await.unwrap(), 0);
        // 他人通道的单 = UnknownOrder
        let other = seed_provider(&pool, "prov-guard-b", true).await;
        assert!(matches!(
            settle(&pool, &row.topup_no, other, "t", 10_000_000).await,
            Err(SettleError::UnknownOrder)
        ));
        // 未知单
        assert!(matches!(
            settle(&pool, "0".repeat(32).as_str(), pid, "t", 10_000_000).await,
            Err(SettleError::UnknownOrder)
        ));
        // WO-156 令①改判:取消后迟到付款仍入账(收款是外部事实;was_expired 承载「迟到」)
        assert!(cancel_pending(&pool, row.id, TimeStamp::now())
            .await
            .unwrap());
        let late = settle(&pool, &row.topup_no, pid, "t", 10_000_000)
            .await
            .expect("late payment after cancel must still settle");
        let SettleOutcome::Settled {
            was_expired,
            topup: settled,
        } = late
        else {
            panic!("late payment must settle, got duplicate");
        };
        assert!(was_expired);
        assert_eq!(settled.status, "settled");
        assert_eq!(wallet::balance(&pool, &uid).await.unwrap(), 10_000_000);
        // 重复通知 = Duplicate(幂等成功)
        assert!(matches!(
            settle(&pool, &row.topup_no, pid, "t", 10_000_000).await,
            Err(SettleError::Duplicate)
        ));
        assert!(!cancel_pending(&pool, row.id, TimeStamp::now())
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn late_capture_after_expiry_still_settles() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = seed_user(&pool).await;
        let pid = seed_provider(&pool, "prov-late", true).await;
        let row = create_topup(
            &pool,
            &uid,
            pid,
            "topup",
            None,
            None,
            10_000_000,
            0,
            900,
            TimeStamp::now(),
        )
        .await
        .unwrap();
        let horizon = TimeStamp(TimeStamp::now().epoch() + 10_000);
        assert_eq!(expire_pending(&pool, horizon, 500).await.unwrap(), 1);
        assert_eq!(expire_pending(&pool, horizon, 500).await.unwrap(), 0);
        let out = settle(&pool, &row.topup_no, pid, "t-late", 10_000_000)
            .await
            .unwrap();
        let SettleOutcome::Settled { was_expired, .. } = out else {
            panic!("expected settled");
        };
        assert!(was_expired);
        assert_eq!(wallet::balance(&pool, &uid).await.unwrap(), 10_000_000);
    }

    #[tokio::test]
    async fn cny_channel_settles_on_provider_axis_and_credits_usd() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = seed_user(&pool).await;
        let now = TimeStamp::now();
        let pid = sqlx::query(
            "INSERT INTO payment_providers \
             (kind, name, api_base_url, pid, secret_cipher, currency, enabled, created_at, updated_at) \
             VALUES ('alipay', 'prov-cny', 'https://openapi.alipay.com', '2021', ?, 'cny', 1, ?, ?)",
        )
        .bind(&[9u8, 9, 9][..])
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap()
        .last_insert_rowid();

        // ① 未配置率 ⇒ 拒
        assert!(matches!(
            create_topup(&pool, &uid, pid, "topup", None, None, 10_000_000, 0, 900, now).await,
            Err(TopupError::FxUnconfigured)
        ));

        // ② 建单:$10 @7.15 ⇒ 通道侧 ¥71.50 = 7150 分 = 71_500_000 micro-CNY
        let row = create_topup(
            &pool, &uid, pid, "topup", None, None, 10_000_000, 7_150_000, 900, now,
        )
        .await
        .unwrap();
        assert_eq!(row.currency, "cny");
        assert_eq!(row.fx_rate_micros, 7_150_000);
        assert_eq!(row.provider_amount_micros, 71_500_000);
        assert_eq!(row.amount_micros, 10_000_000, "入账轴必须仍是 USD 那个数");

        // ③ 通知报通道侧额(¥71.50)⇒ 结算成功,而钱包加的是 10 USD micro
        settle(&pool, &row.topup_no, pid, "T-CNY-1", 71_500_000)
            .await
            .expect("通道侧额等值应结算");
        assert_eq!(wallet::balance(&pool, &uid).await.unwrap(), 10_000_000);

        // ③′ 反向:拿 USD 那个数来通知 ⇒ 等值谓词拒收(轴不可混)
        let row2 = create_topup(
            &pool, &uid, pid, "topup", None, None, 20_000_000, 7_150_000, 900, now,
        )
        .await
        .unwrap();
        assert!(matches!(
            settle(&pool, &row2.topup_no, pid, "T-CNY-2", 20_000_000).await,
            Err(SettleError::AmountMismatch)
        ));
    }

    /// TELLUR:折算轴纯函数 —— 先归整到分再回灌 micros(未归整的值送 PSP 会与本行
    /// 冻结额差 ≤ 0.01,等值谓词把真实已付通知全部拒收)。USD 恒等、率缺失返 None。
    #[test]
    fn frozen_provider_amount_rounds_to_whole_fen() {
        // USD:同币恒等,且不需要率
        assert_eq!(
            frozen_provider_amount_micros("usd", 10_000_000, 0),
            Some(10_000_000)
        );
        // 7.15 CNY/USD × $10 = ¥71.50 = 7150 分(恰整分,无舍入)
        assert_eq!(
            frozen_provider_amount_micros("cny", 10_000_000, 7_150_000),
            Some(71_500_000)
        );
        // 向下归整:¥7.153 → 715 分
        assert_eq!(
            frozen_provider_amount_micros("cny", 1_000_000, 7_153_000),
            Some(7_150_000)
        );
        // 半分界上进一分:¥7.155 → 716 分(= 7_160_000 micro)
        assert_eq!(
            frozen_provider_amount_micros("cny", 1_000_000, 7_155_000),
            Some(7_160_000)
        );
        // 小额不足一分 ⇒ 归整为 0 分:通道侧额必须 > 0(DB CHECK 拒),故本情形
        // 由呈现层的充值下界($1)挡住;这里钉住「不静默给出违反 CHECK 的零额」的边界值
        assert_eq!(frozen_provider_amount_micros("cny", 1, 1), Some(0));
        // 未配置率 ⇒ None(呈现层 400 payment_fx_unconfigured,禁 1:1 静默回退)
        assert_eq!(frozen_provider_amount_micros("cny", 10_000_000, 0), None);
        // 未知币种 ⇒ None(不猜)
        assert_eq!(
            frozen_provider_amount_micros("eur", 10_000_000, 7_000_000),
            None
        );
    }

    #[tokio::test]
    async fn notify_attempts_record_list_and_purge() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let pid = seed_provider(&pool, "prov-att", true).await;
        record_attempt(
            &pool,
            pid,
            Some("n1"),
            "accepted",
            Some("203.0.113.7"),
            "d1",
            None,
            TimeStamp::now(),
        )
        .await
        .unwrap();
        record_attempt(
            &pool,
            pid,
            None,
            "rejected_signature",
            Some("198.51.100.9"),
            "d2",
            Some("pid=1&sign=***"),
            TimeStamp::now(),
        )
        .await
        .unwrap();
        let (rows, total) = list_attempts_paged(&pool, Some(pid), None, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 2);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].outcome, "rejected_signature");
        let (filtered, total) = list_attempts_paged(&pool, Some(pid), Some("accepted"), 10, 0)
            .await
            .unwrap();
        assert_eq!((filtered.len(), total), (1, 1));
        // 清理(过期界之前 = 空 ⇒ 不删;未来界 = 全删)
        let future = TimeStamp::now().epoch() + 3600;
        assert_eq!(
            purge_attempts(&pool, TimeStamp(future), 500).await.unwrap(),
            2
        );
        let (_, total) = list_attempts_paged(&pool, None, None, 10, 0).await.unwrap();
        assert_eq!(total, 0);
    }

    #[tokio::test]
    async fn pending_cap_and_daily_limit_are_transactional() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let uid = seed_user(&pool).await;
        let pid = seed_provider(&pool, "prov-cap", true).await;
        let now = TimeStamp::now();
        // 在途上限 = 1:第二单 409 域错误并带现存单号
        let first = create_topup_guarded(
            &pool, &uid, pid, "topup", None, None, 5_000_000, 0, 900, 1, 0, now,
        )
        .await
        .unwrap();
        match create_topup_guarded(
            &pool, &uid, pid, "topup", None, None, 5_000_000, 0, 900, 1, 0, now,
        )
        .await
        {
            Err(TopupError::PendingLimitExceeded {
                limit,
                existing_topup_no,
            }) => {
                assert_eq!(limit, 1);
                assert_eq!(existing_topup_no.as_deref(), Some(first.topup_no.as_str()));
            }
            other => panic!("expected PendingLimitExceeded, got {other:?}"),
        }
        // 取消后释放额度
        assert!(matches!(
            cancel_pending_for_user(&pool, &first.topup_no, &uid, now)
                .await
                .unwrap(),
            CancelOutcome::Canceled(_)
        ));
        create_topup_guarded(
            &pool, &uid, pid, "topup", None, None, 5_000_000, 0, 900, 1, 0, now,
        )
        .await
        .unwrap();
        // 日累计上限(关闭在途闸):10 + 5 已用 15,再来 6 超 20
        create_topup_guarded(
            &pool, &uid, pid, "topup", None, None, 10_000_000, 0, 900, 0, 20_000_000, now,
        )
        .await
        .unwrap();
        match create_topup_guarded(
            &pool, &uid, pid, "topup", None, None, 6_000_000, 0, 900, 0, 20_000_000, now,
        )
        .await
        {
            Err(TopupError::DailyLimitExceeded { limit_micros, .. }) => {
                assert_eq!(limit_micros, 20_000_000);
            }
            other => panic!("expected DailyLimitExceeded, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn user_cancel_is_owner_scoped_idempotent_and_late_payment_safe() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let owner = seed_user(&pool).await;
        let stranger = seed_user(&pool).await;
        let pid = seed_provider(&pool, "prov-cancel", true).await;
        let now = TimeStamp::now();
        let row = create_topup(
            &pool, &owner, pid, "topup", None, None, 5_000_000, 0, 900, now,
        )
        .await
        .unwrap();
        // 跨用户 = NotFound(不泄露存在性)
        assert!(matches!(
            cancel_pending_for_user(&pool, &row.topup_no, &stranger, now)
                .await
                .unwrap(),
            CancelOutcome::NotFound
        ));
        assert!(matches!(
            cancel_pending_for_user(&pool, &row.topup_no, &owner, now)
                .await
                .unwrap(),
            CancelOutcome::Canceled(_)
        ));
        // 幂等
        assert!(matches!(
            cancel_pending_for_user(&pool, &row.topup_no, &owner, now)
                .await
                .unwrap(),
            CancelOutcome::AlreadyCanceled(_)
        ));
        // 已结算后不可取消
        let row2 = create_topup(
            &pool, &owner, pid, "topup", None, None, 5_000_000, 0, 900, now,
        )
        .await
        .unwrap();
        settle(&pool, &row2.topup_no, pid, "t", 5_000_000)
            .await
            .unwrap();
        assert!(matches!(
            cancel_pending_for_user(&pool, &row2.topup_no, &owner, now)
                .await
                .unwrap(),
            CancelOutcome::NotCancelable(_)
        ));
    }
}
