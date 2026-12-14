//! GitLab 平台预设(FORGE_V1 D6;APEX_V1 D8):标准 OAuth2 + userinfo 平铺
//! JSON(非 OIDC JWT);self-hosted 一等场景 —— `{base}` 端点模板 +
//! config `base_url` 覆盖位(缺省 gitlab.com),三端点同实例签发。
use crate::engine::EmailResolution;
use crate::preset::PresetProvider;

pub static PRESET: crate::preset::GenericPreset = crate::preset::GenericPreset {
    id: "gitlab",
    display_name: "GitLab",
    icon_key: Some("gitlab"),
    // read_user = GitLab OAuth 用户信息只读 scope(id/username/name/email)
    scope: "read_user",
    authorize_endpoint: "{base}/oauth/authorize",
    token_endpoint: "{base}/oauth/token",
    profile_endpoint: "{base}/oauth/userinfo",
    profile_accept: "application/json",
    id_path: "id",
    username_path: "username",
    // 用户名回落 name(显示名;APEX_V1 D8 原始语义保留)
    username_fallback_path: Some("name"),
    email_path: "email",
    // GitLab userinfo 无 created_at 声明(平台未提供 → D10 门禁自动跳过)
    created_at_path: None,
    email_resolution: EmailResolution::ProfileField,
    base_url_config_key: Some("base_url"),
    default_base: "https://gitlab.com",
    public_profile_endpoint: None,
    config_fields: &[crate::OAuthConfigField {
        key: "base_url",
        label: "Instance base URL (blank = gitlab.com)",
        kind: "url",
    }],
    // UNPENTENNIUM D1(业主令①):应用创建页直达(缺省 SaaS 实例;self-hosted 以
    // `{base}/-/user_settings/applications` 自行换算,链接为准入便利位非权威)
    setup_url: "https://gitlab.com/-/user_settings/applications",
    persist_access_token: false,
};

pub type GitLabProvider = PresetProvider;

inventory::submit! {
    crate::OAuthProviderRegistration {
        build: || Box::new(PresetProvider { preset: &PRESET }),
    }
}
