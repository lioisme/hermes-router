//! SQLite 数据助手(UNHEXQUADIUM_V1 TH-WP-02:自 `hermes-router-platform::db` 析出;
//! WO-151 B6 单源化的延续 —— 平台侧改 re-export,api 侧 re-export 链不变)。
//!
//! 助手语义全部**业务中立**:唯一冲突判定/日期入参解析/LIKE 转义/布尔编码/时钟。

use hermes_core_data::TimeStamp;

/// UNIQUE 约束冲突判定(与网关 db::is_unique_violation 同谓词:消息含 UNIQUE)。
pub fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.message().contains("UNIQUE"))
}

/// 订阅日期入参解析单点(坏串 = epoch 0 fail-closed;与网关 db::input_epoch 同形)。
pub fn input_epoch(s: &str) -> TimeStamp {
    TimeStamp::from_rfc3339(s).unwrap_or(TimeStamp::ZERO)
}

/// LIKE 通配符转义(与网关 db::like_escape 同形;\ 前缀 ESCAPE '\')。
pub fn like_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for c in input.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// 布尔 → SQLite 整数(与网关 db::b2i 同形;平台表写入单点)。
pub fn b2i(v: bool) -> i64 {
    if v {
        1
    } else {
        0
    }
}

/// 时间单源(V2/AP4:全程序唯一取时钟点形态;epoch 秒)。
pub fn now_epoch() -> hermes_core_data::TimeStamp {
    hermes_core_data::TimeStamp(hermes_core_primitives::time::now_epoch())
}
