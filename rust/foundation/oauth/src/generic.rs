//! 自建 OAuth 平台(APEX_V1 D7,业主要求 6/10):管理台「新建自定义平台」=
//! DB 行(`oauth_providers.kind='custom'` + `config` JSON)驱动的 generic
//! OAuth2 实现 —— **零代码发版接入任意标准平台**。FORGE_V1 D6:wire 执行
//! 单源 [`crate::engine`](与内置预设同源),本模块只承载 config 解析与映射。
//!
//! wire 纪律:token = RFC 6749 §4.1.3 表单 POST(`client_secret_post` 缺省;
//! `client_secret_basic` = HTTP Basic §2.3.1);userinfo = GET Bearer → JSON
//! dot-path 提取;端点 URL 零限制(MERIDIAN_V1 D1 拍板);宁缺毋造。

use serde::Deserialize;
use serde_json::Value;

use crate::engine;
use crate::{
    OAuthConfigField, OAuthError, OAuthProfile, OAuthProvider, ProviderCredentials,
    OAUTH_USER_AGENT,
};

/// custom 行的可配置声明字段(管理台泛化渲染的唯一 schema)。
pub const CUSTOM_CONFIG_FIELDS: &[OAuthConfigField] = &[
    OAuthConfigField {
        key: "authorize_url",
        label: "Authorize URL",
        kind: "url",
    },
    OAuthConfigField {
        key: "token_url",
        label: "Token URL",
        kind: "url",
    },
    OAuthConfigField {
        key: "userinfo_url",
        label: "Userinfo URL",
        kind: "url",
    },
    OAuthConfigField {
        key: "scope",
        label: "Scope",
        kind: "text",
    },
    OAuthConfigField {
        key: "id_path",
        label: "ID field path",
        kind: "text",
    },
    OAuthConfigField {
        key: "username_path",
        label: "Username field path",
        kind: "text",
    },
    OAuthConfigField {
        key: "email_path",
        label: "Email field path",
        kind: "text",
    },
    OAuthConfigField {
        key: "created_at_path",
        label: "Account created-at path (optional)",
        kind: "text",
    },
    // OSMIUM_V1 D12(业主要求⑨):等级 claim 路径(未声明 = 该平台的等级门禁不判)
    OAuthConfigField {
        key: "level_path",
        label: "Account level/rank path (optional)",
        kind: "text",
    },
    OAuthConfigField {
        key: "token_endpoint_auth",
        label: "Token auth style (post|basic)",
        kind: "text",
    },
];

/// config JSON 形态(解析自 `oauth_providers.config` 列)。
#[derive(Debug, Clone, Deserialize)]
pub struct CustomConfig {
    pub authorize_url: String,
    pub token_url: String,
    pub userinfo_url: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default = "default_id_path")]
    pub id_path: String,
    #[serde(default = "default_username_path")]
    pub username_path: String,
    #[serde(default = "default_email_path")]
    pub email_path: String,
    /// FORGE_V1 D9:可选账号注册时间路径(RFC 3339;声明才参与 D10 门禁)
    #[serde(default)]
    pub created_at_path: Option<String>,
    /// OSMIUM_V1 D12:可选等级/档位 claim 路径(声明才参与等级门禁,V68)
    #[serde(default)]
    pub level_path: Option<String>,
    /// client_secret_post(缺省)| client_secret_basic
    #[serde(default)]
    pub token_endpoint_auth: String,
}

fn default_id_path() -> String {
    "id".to_string()
}
fn default_username_path() -> String {
    "username".to_string()
}
fn default_email_path() -> String {
    "email".to_string()
}

/// 管理台 POST 入参校验用:解析并归一 custom config(非法 = Err 稳定码文案)。
pub fn validate_custom_config(raw: &Value) -> Result<CustomConfig, String> {
    let cfg: CustomConfig =
        serde_json::from_value(raw.clone()).map_err(|e| format!("invalid config: {e}"))?;
    for (field, url) in [
        ("authorize_url", cfg.authorize_url.as_str()),
        ("token_url", cfg.token_url.as_str()),
        ("userinfo_url", cfg.userinfo_url.as_str()),
    ] {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return Err(format!("{field} is required"));
        }
        // 形态守卫:严格 URL 解析 + 仅 http(s) 前缀(零限制拍板 P5 = 不做
        // 网段/域名准入;STACK_V1 S1.2 增严格 parse —— wire 层 oauth2 依赖
        // 装载期 URL 合法性不变量,畸形行在 reload fail-closed 跳过)
        if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
            return Err(format!("{field} must be an http(s) URL"));
        }
        if oauth2::url::Url::parse(trimmed).is_err() {
            return Err(format!("{field} is not a valid URL"));
        }
    }
    if !matches!(
        cfg.token_endpoint_auth.as_str(),
        "" | "client_secret_post" | "client_secret_basic"
    ) {
        return Err("token_endpoint_auth must be client_secret_post or client_secret_basic".into());
    }
    Ok(cfg)
}

pub struct GenericProvider {
    id: String,
    display_name: String,
    cfg: CustomConfig,
}

impl GenericProvider {
    /// 从 DB 行构建(config 缺失/非法 = None;调用方 fail-closed 跳过并告警)。
    pub fn from_row(id: &str, row: &crate::ProviderConfigRow) -> Option<Self> {
        let raw = row.config.as_deref()?;
        let value: Value = serde_json::from_str(raw).ok()?;
        let cfg = validate_custom_config(&value).ok()?;
        Some(Self {
            id: id.to_string(),
            display_name: row.display_name.clone().unwrap_or_else(|| id.to_string()),
            cfg,
        })
    }

    fn basic_auth(&self) -> bool {
        self.cfg.token_endpoint_auth == "client_secret_basic"
    }
}

#[async_trait::async_trait]
impl OAuthProvider for GenericProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> String {
        self.display_name.clone()
    }

    fn icon_key(&self) -> Option<&str> {
        // 自建平台无品牌资产 → generic 图标前端兜底(除非管理员显式给了 URL)
        None
    }

    /// OSMIUM_V1 D12(业主要求⑨ · 不变量 V68):**按配置声明能力**。
    ///
    /// 旧形态从未覆写本方法 ⇒ 即便管理员配了 `created_at_path`,注册年龄门槛也
    /// **恒不判定**(「配了门槛却静默不判」是门槛类缺陷的最危险形态,本仓实测抓到)。
    fn declares_created_at(&self) -> bool {
        self.cfg
            .created_at_path
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty())
    }

    /// OSMIUM_V1 D12:等级门禁同一口径 —— 声明 `level_path` 才判,声明而平台未返回即拒。
    fn declares_level(&self) -> bool {
        self.cfg
            .level_path
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty())
    }

    fn scope(&self) -> &str {
        &self.cfg.scope
    }

    fn config_fields(&self) -> &'static [OAuthConfigField] {
        CUSTOM_CONFIG_FIELDS
    }

    fn authorize_url(
        &self,
        creds: &ProviderCredentials,
        state: &str,
        redirect_uri: Option<&str>,
        pkce_verifier: Option<&str>,
    ) -> String {
        engine::authorize_url(
            &self.cfg.authorize_url,
            &creds.client_id,
            state,
            &self.cfg.scope,
            redirect_uri,
            pkce_verifier,
        )
    }

    async fn exchange(
        &self,
        http: &reqwest::Client,
        creds: &ProviderCredentials,
        code: &str,
        redirect_uri: Option<&str>,
        pkce_verifier: Option<&str>,
    ) -> Result<crate::OAuthToken, OAuthError> {
        engine::exchange_code(
            http,
            &self.cfg.token_url,
            &creds.client_id,
            &creds.client_secret,
            code,
            redirect_uri,
            self.basic_auth(),
            pkce_verifier,
        )
        .await
    }

    async fn refresh(
        &self,
        http: &reqwest::Client,
        creds: &ProviderCredentials,
        refresh_token: &str,
    ) -> Result<crate::OAuthToken, OAuthError> {
        engine::refresh_token(
            http,
            &self.cfg.token_url,
            &creds.client_id,
            &creds.client_secret,
            refresh_token,
            self.basic_auth(),
        )
        .await
    }

    async fn profile(
        &self,
        http: &reqwest::Client,
        _creds: &ProviderCredentials,
        access_token: &str,
    ) -> Result<OAuthProfile, OAuthError> {
        let user = engine::fetch_json(
            http,
            &self.cfg.userinfo_url,
            access_token,
            "application/json",
            OAUTH_USER_AGENT,
        )
        .await?;
        engine::profile_from_json(
            &user,
            &self.cfg.id_path,
            &self.cfg.username_path,
            &self.cfg.email_path,
            self.cfg.created_at_path.as_deref(),
            self.cfg.level_path.as_deref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validate_custom_config_requires_http_urls_and_paths() {
        let ok = json!({
            "authorize_url": "https://idp/authorize",
            "token_url": "https://idp/token",
            "userinfo_url": "https://idp/userinfo",
        });
        let cfg = validate_custom_config(&ok).unwrap();
        assert_eq!(cfg.id_path, "id");
        assert_eq!(cfg.username_path, "username");
        assert_eq!(cfg.email_path, "email");
        assert!(validate_custom_config(&json!({"authorize_url": "ftp://x"})).is_err());
        assert!(validate_custom_config(&json!({
            "authorize_url": "https://a",
            "token_url": "https://b",
            "userinfo_url": "https://c",
            "token_endpoint_auth": "client_secret_query",
        }))
        .is_err());
    }

    #[test]
    fn generic_authorize_url_shape() {
        let cfg: CustomConfig = validate_custom_config(&json!({
            "authorize_url": "https://idp/authorize",
            "token_url": "https://idp/token",
            "userinfo_url": "https://idp/userinfo",
            "scope": "openid profile",
            "id_path": "sub",
        }))
        .unwrap();
        let p = GenericProvider {
            id: "idp".into(),
            display_name: "Corp IdP".into(),
            cfg,
        };
        let creds = ProviderCredentials::new("cid", "sec");
        let url = p.authorize_url(&creds, "st-1", Some("http://app/auth?provider=idp"), None);
        // STACK_V1 S1.2:oauth2 语义断言(query 顺序对 IdP 无语义;space 经
        // form-urlencoded 序列化为 `+`,解码后取值即契约)
        assert!(url.starts_with("https://idp/authorize?"));
        let parsed = oauth2::url::Url::parse(&url).unwrap();
        let get = |k: &str| {
            parsed
                .query_pairs()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.to_string())
        };
        assert_eq!(get("response_type").as_deref(), Some("code"));
        assert_eq!(get("client_id").as_deref(), Some("cid"));
        assert_eq!(get("state").as_deref(), Some("st-1"));
        assert_eq!(get("scope").as_deref(), Some("openid profile"));
        assert_eq!(
            get("redirect_uri").as_deref(),
            Some("http://app/auth?provider=idp")
        );
    }
}
