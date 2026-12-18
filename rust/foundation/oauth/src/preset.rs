//! 内置平台**编译期预设**(FORGE_V1 D6,业主要求 6):github/gitlab 等常见
//! 平台 = 「统一引擎 + 声明式预填」—— 端点/scope/字段映射/档案路径全部为
//! `const` 声明,wire 执行单源 [`crate::engine`];新增内置平台 = 新增一个
//! 预设模块 + `inventory::submit!`,零引擎改动(工厂形态,V-OAT-01)。
//!
//! 端点模板支持 `{base}` 占位(self-hosted 实例一等场景,GitLab 先例):
//! 占位值 = `base_url_config_key` 指定的 config 覆盖位(去尾斜杠)或缺省值。

use serde_json::Value;

use crate::engine::{self, EmailResolution};
use crate::{
    OAuthConfigField, OAuthError, OAuthProfile, OAuthProvider, ProviderCredentials,
    OAUTH_USER_AGENT,
};

/// 内置平台预设(全 const 声明;声明 = 实现)。
pub struct GenericPreset {
    pub id: &'static str,
    pub display_name: &'static str,
    pub icon_key: Option<&'static str>,
    pub scope: &'static str,
    /// 端点模板(`{base}` 占位或绝对 URL)
    pub authorize_endpoint: &'static str,
    pub token_endpoint: &'static str,
    pub profile_endpoint: &'static str,
    /// userinfo Accept 头(平台契约,如 GitHub `application/vnd.github+json`)
    pub profile_accept: &'static str,
    /// userinfo 字段 dot-path 映射(宁缺毋造 = 缺字段即 None/Err)
    pub id_path: &'static str,
    pub username_path: &'static str,
    /// 用户名回落路径(如 GitLab `name` 显示名;None = 无回落)
    pub username_fallback_path: Option<&'static str>,
    pub email_path: &'static str,
    /// FORGE_V1 D9:账号注册时间路径(RFC 3339 → epoch;None = 平台未声明)
    pub created_at_path: Option<&'static str>,
    /// 邮箱解析策略(GitHub = /user/emails primary+verified 专用腿)
    pub email_resolution: EmailResolution,
    /// self-hosted 实例基址覆盖位(config 键;None = 端点无 {base} 占位)
    pub base_url_config_key: Option<&'static str>,
    /// {base} 缺省值(如 gitlab.com)
    pub default_base: &'static str,
    /// FORGE_V1 D9:公开档案端点模板({username} 占位,免 token;
    /// None = 平台不支持手动档案刷新)
    pub public_profile_endpoint: Option<&'static str>,
    /// 可配置字段声明(管理台泛化渲染;gitlab = base_url 覆盖位)
    pub config_fields: &'static [OAuthConfigField],
    /// UNPENTENNIUM D1(业主令①):平台「创建 OAuth 应用」官方页直达链接
    /// (管理台编辑面渲染外链;空串 = 无 — self-hosted 实例以缺省 SaaS 页为准)
    pub setup_url: &'static str,
    /// T8(2026-12-15 令⑧):该平台的 access token 是否加密持久化(绑定证据面
    /// 需要,如 GitHub Star 任务)。声明位取代宿主 `PERSIST_PROVIDERS` 硬编码名单。
    pub persist_access_token: bool,
}

/// {base} 占位解析(config 覆盖位 > 缺省值;去尾斜杠)。
fn base_of(preset: &GenericPreset, creds: &ProviderCredentials) -> String {
    let configured = preset
        .base_url_config_key
        .and_then(|key| creds.config.get(key))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/').to_string());
    configured.unwrap_or_else(|| preset.default_base.to_string())
}

fn resolve_endpoint(preset: &GenericPreset, creds: &ProviderCredentials, template: &str) -> String {
    if template.contains("{base}") {
        template.replace("{base}", &base_of(preset, creds))
    } else {
        template.to_string()
    }
}

pub fn authorize_url(
    preset: &GenericPreset,
    creds: &ProviderCredentials,
    state: &str,
    redirect_uri: Option<&str>,
    pkce_verifier: Option<&str>,
) -> String {
    engine::authorize_url(
        &resolve_endpoint(preset, creds, preset.authorize_endpoint),
        &creds.client_id,
        state,
        preset.scope,
        redirect_uri,
        pkce_verifier,
    )
}

pub async fn exchange(
    preset: &GenericPreset,
    http: &reqwest::Client,
    creds: &ProviderCredentials,
    code: &str,
    redirect_uri: Option<&str>,
    pkce_verifier: Option<&str>,
) -> Result<crate::OAuthToken, OAuthError> {
    engine::exchange_code(
        http,
        &resolve_endpoint(preset, creds, preset.token_endpoint),
        &creds.client_id,
        &creds.client_secret,
        code,
        redirect_uri,
        false,
        pkce_verifier,
    )
    .await
}

/// RFC 6749 §6 刷新(GitHub/GitLab 等声明持久化令牌的平台)。
pub async fn refresh(
    preset: &GenericPreset,
    http: &reqwest::Client,
    creds: &ProviderCredentials,
    refresh_token: &str,
) -> Result<crate::OAuthToken, OAuthError> {
    engine::refresh_token(
        http,
        &resolve_endpoint(preset, creds, preset.token_endpoint),
        &creds.client_id,
        &creds.client_secret,
        refresh_token,
        false,
    )
    .await
}

pub async fn profile(
    preset: &GenericPreset,
    http: &reqwest::Client,
    _creds: &ProviderCredentials,
    access_token: &str,
) -> Result<OAuthProfile, OAuthError> {
    let user: Value = engine::fetch_json(
        http,
        &resolve_endpoint(preset, _creds, preset.profile_endpoint),
        access_token,
        preset.profile_accept,
        OAUTH_USER_AGENT,
    )
    .await?;
    let mut profile = engine::profile_from_json(
        &user,
        preset.id_path,
        preset.username_path,
        preset.email_path,
        preset.created_at_path,
        None,
    )?;
    // 用户名回落路径(GitLab:username 缺失 → name 显示名;AEPX D8 语义)
    if profile.username.is_empty() {
        if let Some(fb) = preset.username_fallback_path {
            profile.username = engine::json_path(&user, fb)
                .and_then(engine::claim_to_string)
                .unwrap_or_default();
        }
    }
    // 平台专用邮箱腿(GitHub /user/emails:primary+verified 优先,端点失败
    // 静默回落 profile 公开 email —— 既有行为逐字节等价)
    if let EmailResolution::VerifiedEmails { endpoint } = preset.email_resolution {
        if let Ok(list) = engine::fetch_json(
            http,
            &resolve_endpoint(preset, _creds, endpoint),
            access_token,
            "application/json",
            OAUTH_USER_AGENT,
        )
        .await
        {
            profile.email = list
                .as_array()
                .and_then(|items| {
                    items
                        .iter()
                        .find(|e| {
                            e.get("primary").and_then(|v| v.as_bool()).unwrap_or(false)
                                && e.get("verified").and_then(|v| v.as_bool()).unwrap_or(false)
                        })
                        .and_then(|e| e.get("email"))
                        .and_then(|v| v.as_str())
                        .map(String::from)
                })
                .or(profile.email);
        }
    }
    Ok(profile)
}

/// 预设驱动的 [`OAuthProvider`] 实现(github/gitlab = 本型实例 + inventory 注册)。
pub struct PresetProvider {
    pub preset: &'static GenericPreset,
}
#[async_trait::async_trait]

impl OAuthProvider for PresetProvider {
    fn id(&self) -> &str {
        self.preset.id
    }

    fn display_name(&self) -> String {
        self.preset.display_name.to_string()
    }

    fn icon_key(&self) -> Option<&str> {
        self.preset.icon_key
    }

    fn scope(&self) -> &str {
        self.preset.scope
    }

    /// UNPENTENNIUM D1:平台建应用官方页(空串 = None)
    fn setup_url(&self) -> Option<&str> {
        if self.preset.setup_url.is_empty() {
            None
        } else {
            Some(self.preset.setup_url)
        }
    }

    fn config_fields(&self) -> &'static [OAuthConfigField] {
        self.preset.config_fields
    }

    fn persists_access_token(&self) -> bool {
        self.preset.persist_access_token
    }

    fn authorize_url(
        &self,
        creds: &ProviderCredentials,
        state: &str,
        redirect_uri: Option<&str>,
        pkce_verifier: Option<&str>,
    ) -> String {
        authorize_url(self.preset, creds, state, redirect_uri, pkce_verifier)
    }

    async fn exchange(
        &self,
        http: &reqwest::Client,
        creds: &ProviderCredentials,
        code: &str,
        redirect_uri: Option<&str>,
        pkce_verifier: Option<&str>,
    ) -> Result<crate::OAuthToken, OAuthError> {
        exchange(self.preset, http, creds, code, redirect_uri, pkce_verifier).await
    }

    async fn refresh(
        &self,
        http: &reqwest::Client,
        creds: &ProviderCredentials,
        refresh_token: &str,
    ) -> Result<crate::OAuthToken, OAuthError> {
        refresh(self.preset, http, creds, refresh_token).await
    }

    async fn profile(
        &self,
        http: &reqwest::Client,
        creds: &ProviderCredentials,
        access_token: &str,
    ) -> Result<OAuthProfile, OAuthError> {
        profile(self.preset, http, creds, access_token).await
    }

    /// FORGE_V1 D9:手动档案刷新(平台声明公开端点时;{username} 占位替换,
    /// percent-encode 防路径注入;拒绝平台默认头像守卫不需要 —— 仅读 JSON)。
    async fn public_profile(
        &self,
        http: &reqwest::Client,
        username: &str,
    ) -> Result<OAuthProfile, OAuthError> {
        let Some(template) = self.preset.public_profile_endpoint else {
            return Err(OAuthError::Profile(
                "public profile refresh not supported by this provider".into(),
            ));
        };
        let url = template.replace("{username}", &engine::percent_encode(username));
        let user =
            engine::fetch_public_json(http, &url, self.preset.profile_accept, OAUTH_USER_AGENT)
                .await?;
        engine::profile_from_json(
            &user,
            self.preset.id_path,
            self.preset.username_path,
            self.preset.email_path,
            self.preset.created_at_path,
            None,
        )
    }

    /// FORGE_V1 D10:平台是否声明 created_at 路径。
    fn declares_created_at(&self) -> bool {
        self.preset.created_at_path.is_some()
    }
}
