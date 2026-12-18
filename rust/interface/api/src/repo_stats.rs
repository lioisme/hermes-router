//! 关于页 stars 徽标数据源(UNPENTENNIUM D2,业主令②)。
//!
//! 服务端代理 GitHub repo API(60s 进程内缓存,fail-open);N5 呈现零具名豁免位
//! (与 `db/price_sync.rs` 同律 —— 代理 wire 键名/上游 URL 住专属模块,豁免经
//! N5 臂 glob 登记,呈现面零 OAuth/品牌具名)。AR-05a 出站腿第 30 位(ADR-UP1)。

use axum::extract::State;
use hermes_router_platform::PlatformState;

/// ⚠ 与 `webui/src/lib/project.ts::PROJECT_REPO_URL` 同事实双源(仓改名 R-156-6
/// 业主动作落地时同批双改;改名前上游 404 → fail-open「—」)。
const REPO_STARS_UPSTREAM: &str = "https://api.github.com/repos/lioisme/hermes-router";
const REPO_STARS_TTL: std::time::Duration = std::time::Duration::from_secs(60);

type StarsCache = std::sync::Mutex<Option<(std::time::Instant, Option<u64>)>>;

/// 进程内缓存(单例;锁内零 await —— 命中即返,未命中出站后再短临界区回填)。
static REPO_STARS_CACHE: std::sync::OnceLock<StarsCache> = std::sync::OnceLock::new();

async fn fetch_repo_stars(http: &reqwest::Client) -> Option<u64> {
    let res = http
        .get(REPO_STARS_UPSTREAM)
        .header(
            "User-Agent",
            concat!("hermes-router-gateway/", env!("CARGO_PKG_VERSION")),
        )
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.json::<serde_json::Value>()
        .await
        .ok()?
        .get("stargazers_count")?
        .as_u64()
}

/// WO-162(令②):绑定令牌的提供方 id(N5 呈现零具名豁免位 —— 该字面量只许住
/// 本豁免模块;呈现面一律经本常量引用)。
pub(crate) const BINDING_PROVIDER: &str = "github";

/// Star 校验失败分档(令牌失效 / 暂不可用;由呈现层映射稳定码)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StarCheckError {
    InvalidToken,
    Unavailable,
}

/// GitHub API base(默认官方;`HERMES_ROUTER_GITHUB_API_BASE` 可指向测试 mock
/// 或 GitHub Enterprise)。
fn github_api_base() -> String {
    std::env::var("HERMES_ROUTER_GITHUB_API_BASE")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https://api.github.com".into())
}

/// 代表已绑定账号查询是否给指定仓库点 Star(10s 上界;204 = 是,404 = 否)。
/// 外部 IO 只在本模块(AR-05a 出站腿第 30 位);调用方绝不在写事务内调用。
pub(crate) async fn binding_account_starred(
    http: &reqwest::Client,
    token: &str,
    repo: &str,
) -> Result<bool, StarCheckError> {
    let url = format!("{}/user/starred/{repo}", github_api_base());
    let resp = http
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header(
            "User-Agent",
            concat!("hermes-router-gateway/", env!("CARGO_PKG_VERSION")),
        )
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| {
            // 失败必须留痕:否则「star 校验 502」只能是无可归因的黑盒。
            tracing::warn!(error = ?e, url = %url, "GitHub star check request failed");
            StarCheckError::Unavailable
        })?;
    if !matches!(resp.status().as_u16(), 204 | 404) {
        tracing::warn!(
            status = resp.status().as_u16(),
            url = %url,
            "GitHub star check returned a non-verdict status"
        );
    }
    interpret_star_status(resp.status().as_u16())
}

/// 纯映射(可单测):204 = 已 Star;404 = 未 Star;401 = 令牌失效;
/// 403/429 = 限流/风控/权限不足（上游暂不可用），**不得**销毁绑定令牌。
fn interpret_star_status(status: u16) -> Result<bool, StarCheckError> {
    match status {
        204 => Ok(true),
        404 => Ok(false),
        401 => Err(StarCheckError::InvalidToken),
        403 | 429 => Err(StarCheckError::Unavailable),
        _ => Err(StarCheckError::Unavailable),
    }
}

/// `GET /public/repo/stats`: `{ "stars": <u64|null> }`(null = 上游不可达/
/// 限流,前端徽标呈「—」,零错误码面 —— 展示型数据禁把上游抖动当事故)。
pub(crate) async fn public_repo_stats_handler(
    State(state): State<PlatformState>,
) -> axum::Json<serde_json::Value> {
    let cache = REPO_STARS_CACHE.get_or_init(std::sync::Mutex::default);
    let cached = cache.lock().ok().and_then(|g| *g);
    let stars = match cached {
        Some((at, v)) if at.elapsed() < REPO_STARS_TTL => v,
        _ => {
            let fresh = fetch_repo_stars(&state.http).await;
            if let Ok(mut g) = cache.lock() {
                *g = Some((std::time::Instant::now(), fresh));
            }
            fresh
        }
    };
    axum::Json(serde_json::json!({ "stars": stars }))
}

#[cfg(test)]
mod tests {
    use super::{interpret_star_status, StarCheckError};

    #[test]
    fn star_status_mapping_is_closed() {
        assert!(interpret_star_status(204).unwrap());
        assert!(!interpret_star_status(404).unwrap());
        assert_eq!(
            interpret_star_status(401),
            Err(StarCheckError::InvalidToken)
        );
        // 403/429 是限流/风控/权限不足，令牌仍然有效，不得触发删除/重授权。
        assert_eq!(interpret_star_status(403), Err(StarCheckError::Unavailable));
        assert_eq!(interpret_star_status(429), Err(StarCheckError::Unavailable));
        assert_eq!(interpret_star_status(500), Err(StarCheckError::Unavailable));
    }
}
