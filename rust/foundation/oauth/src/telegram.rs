//! Telegram 登录(UNPENTENNIUM D1,业主令①):Telegram **无 OAuth2 授权码流**,
//! 标准登录形态 = Login Widget + bot token —— 前端嵌官方 widget 脚本,授权后
//! Telegram 回传 `{id, auth_date, hash, …}` 载荷;服务端按官方核验口径
//! HMAC-SHA256(key = SHA-256(bot token),message = 除 `hash` 外全字段按键序
//! `k=v` 以 `\n` 连接)校验 `hash`。
//!
//! 复用既有机器(state 单次消费 / link_identity / 建号候选链):widget 载荷
//! 经前端桥接到既有 callback 端点的 `code` 参数,`exchange()` 内完成核验,
//! `profile()` 从载荷归一身份。凭据映射:client_id = **bot username**(公开位,
//! widget 装配需要)、client_secret = **bot token**(AES-GCM 加密列,既有面)。
use serde_json::Value;

use crate::{LoginMode, OAuthError, OAuthProfile, OAuthProvider, ProviderCredentials};

/// widget 载荷新鲜度窗(官方建议校验 `auth_date`;弹窗授权是即时交互,
/// 超窗 = 重放/时钟漂移,fail-closed。5 分钟对人工弹窗链路已极宽裕)
const WIDGET_MAX_AGE_SECS: i64 = 300;
/// 允许的少量时钟前偏(服务端钟慢于 Telegram 侧;超过即拒,防未来时间戳重放)
const WIDGET_CLOCK_SKEW_SECS: i64 = 60;

/// 官方 data-check-string:除 `hash` 外全部字段按键名字典序 `k=v` 以 `\n` 连接;
/// 值原样(字符串不带引号,数字/布尔为其字面量)—— 与 Telegram 官方算法逐字对齐。
fn data_check_string(payload: &Value) -> Option<String> {
    let obj = payload.as_object()?;
    let mut pairs: Vec<String> = obj
        .iter()
        .filter(|(k, _)| *k != "hash")
        .map(|(k, v)| match v {
            Value::String(s) => format!("{k}={s}"),
            other => format!("{k}={other}"),
        })
        .collect();
    pairs.sort();
    Some(pairs.join("\n"))
}

/// 核验载荷:hash 存在 + HMAC 匹配(常时比较)+ auth_date 新鲜度。
fn verify_payload(payload: &Value, bot_token: &str) -> Result<(), OAuthError> {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::{Digest, Sha256};
    type HmacSha256 = Hmac<Sha256>;
    let sent = payload
        .get("hash")
        .and_then(Value::as_str)
        .ok_or_else(|| OAuthError::Profile("telegram widget payload missing hash".into()))?;
    let dcs = data_check_string(payload)
        .ok_or_else(|| OAuthError::Profile("telegram widget payload not an object".into()))?;
    let key = Sha256::digest(bot_token.as_bytes());
    let mut mac = HmacSha256::new_from_slice(&key)
        .map_err(|e| OAuthError::Profile(format!("telegram hmac key error: {e}")))?;
    mac.update(dcs.as_bytes());
    let sent_bytes = hex::decode(sent)
        .map_err(|_| OAuthError::Profile("telegram widget hash is not hex".into()))?;
    // Mac::verify_slice = 常时时间比较(防逐字节旁路)
    mac.verify_slice(&sent_bytes)
        .map_err(|_| OAuthError::Profile("telegram widget hash mismatch".into()))?;
    let auth_date = payload
        .get("auth_date")
        .and_then(Value::as_i64)
        .ok_or_else(|| OAuthError::Profile("telegram widget payload missing auth_date".into()))?;
    let now = hermes_core_primitives::time::now_epoch();
    if auth_date > now + WIDGET_CLOCK_SKEW_SECS || now - auth_date > WIDGET_MAX_AGE_SECS {
        return Err(OAuthError::Profile(
            "telegram widget auth_date out of freshness window".into(),
        ));
    }
    Ok(())
}

/// 从载荷取字符串/数字字段的字面量(id/username/first_name 三态兼容)。
fn claim(payload: &Value, key: &str) -> Option<String> {
    match payload.get(key)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Telegram Login Widget 提供方(bespoke = 平台协议本身非 OAuth2,引擎不适用;
/// state/link/register 全部既有机器照用)。
pub struct TelegramProvider;

#[async_trait::async_trait]
impl OAuthProvider for TelegramProvider {
    fn id(&self) -> &str {
        "telegram"
    }

    fn display_name(&self) -> String {
        "Telegram".to_string()
    }

    fn icon_key(&self) -> Option<&str> {
        Some("telegram")
    }

    fn scope(&self) -> &str {
        // widget 形态无 scope 协商
        ""
    }

    fn authorize_url(
        &self,
        _creds: &ProviderCredentials,
        _state: &str,
        _redirect_uri: Option<&str>,
        _pkce_verifier: Option<&str>,
    ) -> String {
        // widget 形态不走 authorize_url(呈现层按 login_mode 分叉,本位恒不被消费)
        String::new()
    }

    /// `code` = 前端桥接的 widget 载荷 JSON 串;核验通过即原样作为身份载体
    /// (无 token 交换步骤,profile 直接读载荷)。
    async fn exchange(
        &self,
        _http: &reqwest::Client,
        creds: &ProviderCredentials,
        code: &str,
        _redirect_uri: Option<&str>,
        _pkce_verifier: Option<&str>,
    ) -> Result<crate::OAuthToken, OAuthError> {
        let payload: Value = serde_json::from_str(code)
            .map_err(|_| OAuthError::Profile("telegram widget payload is not valid JSON".into()))?;
        verify_payload(&payload, &creds.client_secret)?;
        Ok(crate::OAuthToken {
            access_token: code.to_string(),
            ..Default::default()
        })
    }

    async fn profile(
        &self,
        _http: &reqwest::Client,
        _creds: &ProviderCredentials,
        access_token: &str,
    ) -> Result<OAuthProfile, OAuthError> {
        let payload: Value = serde_json::from_str(access_token)
            .map_err(|_| OAuthError::Profile("telegram payload lost in transit".into()))?;
        let account_id = claim(&payload, "id")
            .ok_or_else(|| OAuthError::Profile("telegram payload missing id".into()))?;
        // 用户名:widget username 优先,缺省回落 first_name;两者皆缺 = 空串
        // (建号候选链按 `{provider}{account_id}` 等后缀兜底,零阻断)
        let username = claim(&payload, "username")
            .or_else(|| claim(&payload, "first_name"))
            .unwrap_or_default();
        // Telegram 无邮箱/注册时间/等级声明 → 全 None(宁缺毋造)
        Ok(OAuthProfile {
            provider_account_id: account_id,
            username,
            email: None,
            created_at_epoch: None,
            level: None,
            raw: Some(payload),
        })
    }

    fn setup_url(&self) -> Option<&str> {
        // UNPENTENNIUM D1:Telegram 应用(bot)创建页
        Some("https://my.telegram.org/apps")
    }

    fn login_mode(&self) -> LoginMode {
        LoginMode::Widget
    }
}

inventory::submit! {
    crate::OAuthProviderRegistration {
        build: || Box::new(TelegramProvider),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::{Digest, Sha256};

    type HmacSha256 = Hmac<Sha256>;

    const BOT_TOKEN: &str = "6101234567:AAHtest-token-for-tests-only";

    /// 按官方口径为载荷签 hash(测试私器;与生产核验同算法、异实现侧)。
    fn sign(payload: &Value) -> String {
        let dcs = data_check_string(payload).unwrap();
        let key = Sha256::digest(BOT_TOKEN.as_bytes());
        let mut mac = HmacSha256::new_from_slice(&key).unwrap();
        mac.update(dcs.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    fn payload_with(auth_date: i64) -> Value {
        serde_json::json!({
            "id": 987654321i64,
            "first_name": "Ada",
            "username": "adatele",
            "auth_date": auth_date,
        })
    }

    #[test]
    fn valid_payload_passes() {
        let now = hermes_core_primitives::time::now_epoch();
        let mut payload = payload_with(now - 10);
        payload["hash"] = Value::String(sign(&payload));
        verify_payload(&payload, BOT_TOKEN).unwrap();
    }

    #[test]
    fn tampered_field_rejected() {
        let now = hermes_core_primitives::time::now_epoch();
        let mut payload = payload_with(now - 10);
        let signed = sign(&payload);
        payload["id"] = Value::from(111i64);
        payload["hash"] = Value::String(signed);
        assert!(verify_payload(&payload, BOT_TOKEN).is_err());
    }

    #[test]
    fn wrong_bot_token_rejected() {
        let now = hermes_core_primitives::time::now_epoch();
        let mut payload = payload_with(now - 10);
        payload["hash"] = Value::String(sign(&payload));
        assert!(verify_payload(&payload, "111:other-bot").is_err());
    }

    #[test]
    fn stale_auth_date_rejected() {
        let now = hermes_core_primitives::time::now_epoch();
        let mut payload = payload_with(now - WIDGET_MAX_AGE_SECS - 1);
        payload["hash"] = Value::String(sign(&payload));
        assert!(verify_payload(&payload, BOT_TOKEN).is_err());
    }

    #[test]
    fn future_auth_date_beyond_skew_rejected() {
        let now = hermes_core_primitives::time::now_epoch();
        let mut payload = payload_with(now + WIDGET_CLOCK_SKEW_SECS + 60);
        payload["hash"] = Value::String(sign(&payload));
        assert!(verify_payload(&payload, BOT_TOKEN).is_err());
    }

    #[test]
    fn missing_hash_rejected() {
        let now = hermes_core_primitives::time::now_epoch();
        let payload = payload_with(now - 10);
        assert!(verify_payload(&payload, BOT_TOKEN).is_err());
    }

    #[test]
    fn data_check_string_matches_official_layout() {
        // 官方示例布局:按键字典序,`k=v` 换行连接,值原样
        let payload = serde_json::json!({
            "auth_date": 1700000000i64,
            "id": 42i64,
            "username": "ada",
        });
        assert_eq!(
            data_check_string(&payload).unwrap(),
            "auth_date=1700000000\nid=42\nusername=ada"
        );
    }

    #[tokio::test]
    async fn exchange_and_profile_roundtrip() {
        use crate::OAuthProvider as _;
        let now = hermes_core_primitives::time::now_epoch();
        let mut payload = payload_with(now - 10);
        payload["hash"] = Value::String(sign(&payload));
        let code = payload.to_string();
        let creds = ProviderCredentials::new("routerauth_bot", BOT_TOKEN);
        let provider = TelegramProvider;
        let http = reqwest::Client::new();
        let token = provider
            .exchange(&http, &creds, &code, None, None)
            .await
            .unwrap();
        let profile = provider
            .profile(&http, &creds, &token.access_token)
            .await
            .unwrap();
        assert_eq!(profile.provider_account_id, "987654321");
        assert_eq!(profile.username, "adatele");
        assert!(profile.email.is_none());
        assert!(profile.created_at_epoch.is_none());
    }

    #[test]
    fn declaration_contract() {
        let p = TelegramProvider;
        assert_eq!(p.id(), "telegram");
        assert_eq!(p.icon_key(), Some("telegram"));
        assert_eq!(p.login_mode(), LoginMode::Widget);
        assert_eq!(p.setup_url(), Some("https://my.telegram.org/apps"));
    }
}
