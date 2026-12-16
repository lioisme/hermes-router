//! Google 平台预设(UNPENTENNIUM D1,业主令①):标准 OAuth2 + OIDC userinfo
//! —— 现有「统一引擎 + 编译期预设」全量容纳,零引擎改动(preset.rs 工厂纪律)。
//! `client_secret_post` 与 `basic` 双轨均被 Google 接受,引擎缺省形态不变。
use crate::engine::EmailResolution;
use crate::preset::PresetProvider;

pub static PRESET: crate::preset::GenericPreset = crate::preset::GenericPreset {
    id: "google",
    display_name: "Google",
    icon_key: Some("google"),
    // OIDC 标准三 scope:userinfo 返回 sub/email/name
    scope: "openid email profile",
    authorize_endpoint: "https://accounts.google.com/o/oauth2/v2/auth",
    token_endpoint: "https://oauth2.googleapis.com/token",
    profile_endpoint: "https://openidconnect.googleapis.com/v1/userinfo",
    profile_accept: "application/json",
    id_path: "sub",
    // 用户名优先显示名(name;经账号域 sanitize 归一),回落 email
    username_path: "name",
    username_fallback_path: Some("email"),
    email_path: "email",
    // Google userinfo 无账号注册时间声明 → 年龄门禁按 D10 自动跳过
    created_at_path: None,
    email_resolution: EmailResolution::ProfileField,
    base_url_config_key: None,
    default_base: "",
    // Google 无免 token 公开档案端点 → 手动刷新按缺省不支持
    public_profile_endpoint: None,
    config_fields: &[],
    // UNPENTENNIUM D1(业主令①):OAuth 客户端创建页直达
    setup_url: "https://console.cloud.google.com/apis/credentials",
    persist_access_token: false,
};

pub type GoogleProvider = PresetProvider;

inventory::submit! {
    crate::OAuthProviderRegistration {
        build: || Box::new(PresetProvider { preset: &PRESET }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProviderCredentials;

    #[test]
    fn preset_declaration_is_complete() {
        assert_eq!(PRESET.id, "google");
        assert_eq!(PRESET.icon_key, Some("google"));
        assert!(!PRESET.setup_url.is_empty());
        assert!(PRESET
            .authorize_endpoint
            .starts_with("https://accounts.google.com/"));
        assert!(PRESET
            .token_endpoint
            .starts_with("https://oauth2.googleapis.com/"));
        assert!(PRESET
            .profile_endpoint
            .starts_with("https://openidconnect.googleapis.com/"));
        assert_eq!(PRESET.email_resolution, EmailResolution::ProfileField);
    }

    #[test]
    fn authorize_url_carries_client_state_and_scope() {
        let creds = ProviderCredentials::new("client-1", "secret-1");
        let url = crate::preset::authorize_url(&PRESET, &creds, "state-abc", None, None);
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(url.contains("client_id=client-1"));
        assert!(url.contains("state=state-abc"));
        assert!(url.contains("scope=openid"));
    }

    #[test]
    fn profile_maps_sub_name_and_email() {
        let user = serde_json::json!({
            "sub": "110169484474386275338",
            "name": "Ada Lovelace",
            "email": "ada@example.com",
            "email_verified": true
        });
        let p = crate::engine::profile_from_json(
            &user,
            PRESET.id_path,
            PRESET.username_path,
            PRESET.email_path,
            PRESET.created_at_path,
            None,
        )
        .unwrap();
        assert_eq!(p.provider_account_id, "110169484474386275338");
        assert_eq!(p.username, "Ada Lovelace");
        assert_eq!(p.email.as_deref(), Some("ada@example.com"));
        assert!(p.created_at_epoch.is_none());
    }
}
