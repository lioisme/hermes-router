//! GitHub 平台预设(FORGE_V1 D6):**统一引擎 + 编译期声明** —— 端点/scope/
//! 字段映射/created_at 档案路径全为 const,零 bespoke wire 代码(旧手写
//! exchange/profile 实现语义逐字节等价迁移至引擎,preset.rs 委托)。
use crate::engine::EmailResolution;
use crate::preset::PresetProvider;

pub static PRESET: crate::preset::GenericPreset = crate::preset::GenericPreset {
    id: "github",
    display_name: "GitHub",
    icon_key: Some("github"),
    scope: "read:user user:email",
    authorize_endpoint: "https://github.com/login/oauth/authorize",
    token_endpoint: "https://github.com/login/oauth/access_token",
    profile_endpoint: "https://api.github.com/user",
    profile_accept: "application/vnd.github+json",
    id_path: "id",
    username_path: "login",
    username_fallback_path: None,
    email_path: "email",
    // FORGE_V1 D9:账号注册时间(GitHub /user 平台契约字段,RFC 3339 UTC)
    created_at_path: Some("created_at"),
    email_resolution: EmailResolution::VerifiedEmails {
        endpoint: "https://api.github.com/user/emails",
    },
    base_url_config_key: None,
    default_base: "",
    // FORGE_V1 D9:GitHub 公开档案端点(免 token 手动刷新;/users/{username})
    public_profile_endpoint: Some("https://api.github.com/users/{username}"),
    config_fields: &[],
    // UNPENTENNIUM D1(业主令①):OAuth App 创建页直达
    setup_url: "https://github.com/settings/applications/new",
    // T8:GitHub Star 任务的绑定证据面需要持久化 access token(声明位,非宿主名单)。
    persist_access_token: true,
};

pub type GitHubProvider = PresetProvider;

inventory::submit! {
    crate::OAuthProviderRegistration {
        build: || Box::new(PresetProvider { preset: &PRESET }),
    }
}
