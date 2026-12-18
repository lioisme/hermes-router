//! OAuth2 授权码流**统一引擎**(FORGE_V1 D6,业主要求 6):
//! authorize URL 构造 / token 交换(§4.1.3,post‖basic 双风格)经 **`oauth2`
//! crate** 执行(STACK_V1 S1.2 —— 「禁手写 OAuth 协议 wire」纪律,取代旧手写
//! URL 拼接与表单交换;state/redirect/scope 语义逐字节等价);userinfo Bearer
//! 拉取与 dot-path 字段提取为本域领域映射(非协议 wire),保留本模块。
//! 内置平台(github/gitlab)= 编译期预设声明;自建平台 = DB 行 config 声明
//! —— 全部经本引擎执行,平台侧零 bespoke wire 代码(声明 = 实现)。

use hermes_core_primitives::time::epoch_of_rfc3339;
use serde_json::Value;
use std::borrow::Cow;

use crate::{OAuthError, OAuthProfile};

/// 邮箱解析策略(平台声明;FORGE_V1 D6 预设数据)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailResolution {
    /// 仅 userinfo/profile JSON 的 email 字段
    ProfileField,
    /// 专用 verified-emails 端点(primary+verified 优先,失败回落 profile 字段;
    /// GitHub /user/emails 平台契约)
    VerifiedEmails { endpoint: &'static str },
}

/// 最小 percent-encode(RFC 3986 unreserved 之外全编码;`{username}` 路径段
/// 模板用;authorize/scope 编码已由 `oauth2` crate 的 url 序列化承担)。
/// STACK_V1 S1.2:实现收敛 `percent-encoding` crate(禁手写编码原语)。
pub fn percent_encode(s: &str) -> String {
    use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
    const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(s, UNRESERVED).to_string()
}

/// 传输错误完整 source 链(SPECTRUM_V1 D8 教训:根因不被顶层 Display 吞)。
/// 泛化至任意 `std::error::Error`(S1.2:oauth2 的 `HttpClientError` 包装链
/// Reqwest/Http/Io 变体同样逐层展开,不丢根因)。
pub fn source_chain<E: std::error::Error>(e: &E) -> String {
    let mut chain = e.to_string();
    let mut src = e.source();
    while let Some(s) = src {
        chain.push_str(&format!(": {s}"));
        src = s.source();
    }
    chain
}

/// dot-path JSON 提取(`a.b.0.c` 支持数字下标;宁缺毋造 = 任一段不中即 None)。
///
/// TUNGSTEN_V1 D12:遍历置换 `serde_json` 内建 RFC 6901 JSON Pointer
/// (`Value::pointer`),手写解析循环退役。dot 语法(`a.b.0.c`)是对外契约
/// (DB `oauth_providers.config` 字段),此处仅做一次机械转换:段内 `~`→`~0`、
/// `/`→`~1`(RFC 6901 转义,保「段 = raw 键」语义);空段 = 缺失(与旧实现
/// 同判)。数值段:数组上 = 下标,对象上 = 字面键 —— pointer 语义为旧实现的
/// 严格超集(对象数字键现也可达),存量配置零回归。
pub fn json_path<'a>(value: &'a Value, dotted: &str) -> Option<&'a Value> {
    if dotted.is_empty() {
        return None;
    }
    let mut pointer = String::with_capacity(dotted.len() + 1);
    for seg in dotted.split('.') {
        if seg.is_empty() {
            return None;
        }
        pointer.push('/');
        for c in seg.chars() {
            match c {
                '~' => pointer.push_str("~0"),
                '/' => pointer.push_str("~1"),
                other => pointer.push(other),
            }
        }
    }
    value.pointer(&pointer)
}

#[cfg(test)]
mod json_path_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nested_and_array_index() {
        let v = json!({"user": {"emails": [{"addr": "a@x"}, {"addr": "b@x"}]}});
        assert_eq!(json_path(&v, "user.emails.1.addr").unwrap(), "b@x");
        assert_eq!(
            json_path(&v, "user.emails.0").unwrap(),
            &json!({"addr": "a@x"})
        );
    }

    #[test]
    fn empty_dotted_or_empty_segment_is_none() {
        let v = json!({"a": {"b": 1}});
        assert!(json_path(&v, "").is_none());
        assert!(json_path(&v, "a.").is_none());
        assert!(json_path(&v, ".a").is_none());
        assert!(json_path(&v, "a..b").is_none());
    }

    #[test]
    fn missing_segment_is_none() {
        let v = json!({"a": 1});
        assert!(json_path(&v, "a.b").is_none());
        assert!(json_path(&v, "b").is_none());
        assert!(json_path(&v, "0").is_none());
    }

    #[test]
    fn raw_key_semantics_via_rfc6901_escaping() {
        // 段 = raw 键:含 `~`/`/` 的键名经 RFC 6901 转义后仍可达(与旧 get 同判)
        let v = json!({"we~ird": 1, "sl/ash": 2});
        assert_eq!(json_path(&v, "we~ird").unwrap(), 1);
        assert_eq!(json_path(&v, "sl/ash").unwrap(), 2);
    }

    #[test]
    fn numeric_segment_on_object_is_literal_key() {
        // pointer 超集语义:对象数字键可达(旧实现把纯数字段只当数组下标)
        let v = json!({"0": "zero"});
        assert_eq!(json_path(&v, "0").unwrap(), "zero");
    }
}

/// 身份字段归一为字符串(数字 id 转字面量;对象/数组 = 缺字段)。
pub fn claim_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// 授权页 URL(RFC 6749 §4.1.1):`{authorize}?response_type=code&client_id=…
/// &state=…[&scope=…][&redirect_uri=…]`。scope 空 = 不携带。
///
/// STACK_V1 S1.2:构造经 `oauth2` crate(URL 序列化/percent-encoding 单源);
/// `authorize_endpoint` 由装载边界保证可解析(内置 const / custom 行
/// `validate_custom_config` 严格 URL 校验),redirect_uri 由 `public_base_url`
/// 装配(fail-fast)或受信转发头派生 —— 二者的 expect 均为装载期不变量。
/// `pkce_verifier` = TUNGSTEN_V1 D4(OAuth 2.1):Some ⇒ 授权 URL 附
/// `code_challenge`(S256,由 verifier 派生);challenge 不落库,
/// verifier 密文落 `oauth_states`(R9)。
pub fn authorize_url(
    authorize_endpoint: &str,
    client_id: &str,
    state: &str,
    scope: &str,
    redirect_uri: Option<&str>,
    pkce_verifier: Option<&str>,
) -> String {
    use oauth2::{
        AuthUrl, ClientId, CsrfToken, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    };
    let client = oauth2::basic::BasicClient::new(ClientId::new(client_id.to_string()))
        .set_auth_uri(
            AuthUrl::new(authorize_endpoint.to_string())
                .expect("provider authorize endpoint validated at load"),
        );
    let mut req = client.authorize_url(|| CsrfToken::new(state.to_string()));
    for s in scope.split_whitespace() {
        req = req.add_scope(Scope::new(s.to_string()));
    }
    if let Some(v) = pkce_verifier {
        req = req.set_pkce_challenge(PkceCodeChallenge::from_code_verifier_sha256(
            &PkceCodeVerifier::new(v.to_string()),
        ));
    }
    if let Some(uri) = redirect_uri {
        req = req.set_redirect_uri(Cow::Owned(
            RedirectUrl::new(uri.to_string())
                .expect("redirect base normalized/validated at config load"),
        ));
    }
    req.url().0.to_string()
}

/// 授权码换 access_token(RFC 6749 §4.1.3):`basic` = HTTP Basic 客户端鉴权
/// (§2.3.1),缺省 = 表单携带 client_secret;redirect_uri 与 authorize 同值时
/// 必须回传(§4.1.3)。STACK_V1 S1.2:交换/解析经 `oauth2` crate
/// (`Accept: application/json` 由库携带;错误四态映射至稳定 `OAuthError`)。
// 形参 8 枚(RFC 6749 §4.1.3 全要素 + 客户端鉴权档位 + PKCE 配对);与
// `authorize_url` / `Mailer::send_code` 同口径:参数即协议字段,不造中间结构体
// 让调用方多维护一份快照。
#[allow(clippy::too_many_arguments)]
pub async fn exchange_code(
    http: &reqwest::Client,
    token_url: &str,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: Option<&str>,
    basic_auth: bool,
    pkce_verifier: Option<&str>,
) -> Result<crate::OAuthToken, OAuthError> {
    use oauth2::{
        AuthType, AuthorizationCode, ClientId, ClientSecret, PkceCodeVerifier, RedirectUrl,
        TokenUrl,
    };
    let client = oauth2::basic::BasicClient::new(ClientId::new(client_id.to_string()))
        .set_client_secret(ClientSecret::new(client_secret.to_string()))
        .set_token_uri(
            TokenUrl::new(token_url.to_string())
                .map_err(|e| OAuthError::Exchange(format!("invalid token endpoint: {e}")))?,
        )
        .set_auth_type(if basic_auth {
            AuthType::BasicAuth
        } else {
            AuthType::RequestBody
        });
    let mut req = client.exchange_code(AuthorizationCode::new(code.to_string()));
    if let Some(v) = pkce_verifier {
        // TUNGSTEN_V1 D4:与 authorize 的 challenge 配对校验(单次消费在 states 表)
        req = req.set_pkce_verifier(PkceCodeVerifier::new(v.to_string()));
    }
    if let Some(uri) = redirect_uri {
        req = req
            .set_redirect_uri(Cow::Owned(RedirectUrl::new(uri.to_string()).map_err(
                |e| OAuthError::Exchange(format!("invalid redirect uri: {e}")),
            )?));
    }
    token_result(req.request_async(http).await)
}

/// RFC 6749 §6:refresh token 换新 token。GitHub/GitLab 等平台会同时轮换
/// refresh token,因此返回完整快照 —— 调用方必须覆盖旧 refresh cipher。
pub async fn refresh_token(
    http: &reqwest::Client,
    token_url: &str,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
    basic_auth: bool,
) -> Result<crate::OAuthToken, OAuthError> {
    use oauth2::{AuthType, ClientId, ClientSecret, RefreshToken, TokenUrl};
    let client = oauth2::basic::BasicClient::new(ClientId::new(client_id.to_string()))
        .set_client_secret(ClientSecret::new(client_secret.to_string()))
        .set_token_uri(
            TokenUrl::new(token_url.to_string())
                .map_err(|e| OAuthError::Exchange(format!("invalid token endpoint: {e}")))?,
        )
        .set_auth_type(if basic_auth {
            AuthType::BasicAuth
        } else {
            AuthType::RequestBody
        });
    token_result(
        client
            .exchange_refresh_token(&RefreshToken::new(refresh_token.to_string()))
            .request_async(http)
            .await,
    )
}

/// 把 oauth2 crate 的成功/失败响应收敛为域内 `OAuthToken` / `OAuthError`。
fn token_result<T>(
    result: Result<
        T,
        oauth2::RequestTokenError<
            oauth2::HttpClientError<reqwest::Error>,
            oauth2::StandardErrorResponse<oauth2::basic::BasicErrorResponseType>,
        >,
    >,
) -> Result<crate::OAuthToken, OAuthError>
where
    T: oauth2::TokenResponse,
{
    match result {
        Ok(token) => Ok(crate::OAuthToken {
            access_token: token.access_token().secret().to_string(),
            refresh_token: token.refresh_token().map(|t| t.secret().to_string()),
            expires_in: token.expires_in().map(|d| d.as_secs() as i64),
            scope: token.scopes().map(|scopes| {
                scopes
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            }),
        }),
        Err(oauth2::RequestTokenError::ServerResponse(err)) => Err(OAuthError::Exchange(
            err.error_description()
                .cloned()
                .unwrap_or_else(|| err.error().to_string()),
        )),
        Err(oauth2::RequestTokenError::Parse(_, body)) => {
            let snippet: String = String::from_utf8_lossy(&body).chars().take(200).collect();
            Err(OAuthError::Exchange(format!(
                "non-JSON token response: {snippet}"
            )))
        }
        Err(oauth2::RequestTokenError::Request(e)) => Err(OAuthError::Exchange(source_chain(&e))),
        Err(oauth2::RequestTokenError::Other(detail)) => Err(OAuthError::Exchange(detail)),
    }
}

/// userinfo 拉取(GET Bearer access_token → JSON;Accept 头由调用方声明)。
pub async fn fetch_json(
    http: &reqwest::Client,
    url: &str,
    access_token: &str,
    accept: &'static str,
    user_agent: &str,
) -> Result<Value, OAuthError> {
    let resp = http
        .get(url)
        .bearer_auth(access_token)
        .header("Accept", accept)
        .header(reqwest::header::USER_AGENT, user_agent)
        .send()
        .await
        .map_err(|e| OAuthError::Profile(source_chain(&e)))?;
    if !resp.status().is_success() {
        return Err(OAuthError::Profile(format!(
            "upstream status {}",
            resp.status()
        )));
    }
    resp.json()
        .await
        .map_err(|e| OAuthError::Profile(format!("non-JSON profile: {e}")))
}

/// FORGE_V1 D9:公开档案拉取(无 token;平台声明的公开端点,手动刷新用)。
pub async fn fetch_public_json(
    http: &reqwest::Client,
    url: &str,
    accept: &'static str,
    user_agent: &str,
) -> Result<Value, OAuthError> {
    let resp = http
        .get(url)
        .header("Accept", accept)
        .header(reqwest::header::USER_AGENT, user_agent)
        .send()
        .await
        .map_err(|e| OAuthError::Profile(source_chain(&e)))?;
    if !resp.status().is_success() {
        return Err(OAuthError::Profile(format!(
            "upstream status {}",
            resp.status()
        )));
    }
    resp.json()
        .await
        .map_err(|e| OAuthError::Profile(format!("non-JSON profile: {e}")))
}

/// userinfo JSON → [`OAuthProfile`](dot-path 映射;id 缺失 = Err,宁缺毋造)。
pub fn profile_from_json(
    user: &Value,
    id_path: &str,
    username_path: &str,
    email_path: &str,
    created_at_path: Option<&str>,
    level_path: Option<&str>,
) -> Result<OAuthProfile, OAuthError> {
    let account_id = json_path(user, id_path)
        .and_then(claim_to_string)
        .ok_or_else(|| OAuthError::Profile(format!("missing id claim '{id_path}'")))?;
    let username = json_path(user, username_path)
        .and_then(claim_to_string)
        .unwrap_or_default();
    let email = json_path(user, email_path).and_then(claim_to_string);
    let created_at_epoch = created_at_path.and_then(|p| {
        json_path(user, p)
            .and_then(claim_to_string)
            .and_then(|s| parse_rfc3339_epoch(&s))
    });
    // OSMIUM_V1 D12(业主要求⑨):等级 = 原样 claim 串(数值/字符串/枚举同轨),
    // 比对侧统一小写归一;未声明路径或平台未返回 = None(宁缺毋造)。
    let level = level_path.and_then(|p| json_path(user, p).and_then(claim_to_string));
    Ok(OAuthProfile {
        provider_account_id: account_id,
        username,
        email,
        created_at_epoch,
        level,
        raw: Some(user.clone()),
    })
}

/// RFC 3339 → epoch 秒(GitHub `created_at` 档案用;解析失败 = None,
/// 不阻断登录 —— 形态解析 fail-open,门禁语义由 D10 策略层裁决)。
/// STACK_V1 S1.2:实现收敛 `shared::time::epoch_of_rfc3339`(chrono 官方
/// RFC 3339 解析;禁手写时间解析纪律,旧手写 civil-days 算法退役)。
pub fn parse_rfc3339_epoch(s: &str) -> Option<i64> {
    epoch_of_rfc3339(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_epoch_matches_known_values() {
        // 2015-04-10T16:00:00Z(GitHub @torvalds created_at)
        assert_eq!(
            parse_rfc3339_epoch("2015-04-10T16:00:00Z"),
            Some(1_428_681_600)
        );
        // epoch 起点
        assert_eq!(parse_rfc3339_epoch("1970-01-01T00:00:00Z"), Some(0));
        // 带偏移:2015-04-10T18:00:00+02:00 = 16:00:00Z
        assert_eq!(
            parse_rfc3339_epoch("2015-04-10T18:00:00+02:00"),
            Some(1_428_681_600)
        );
        assert_eq!(parse_rfc3339_epoch("not-a-date"), None);
    }

    /// STACK_V1 S1.2:oauth2 产出的 URL 语义断言(参数存在性与解码后取值;
    /// query 参数顺序对 IdP 无语义,不再断言字面顺序)。
    #[test]
    fn authorize_url_shape_and_escaping() {
        let url = authorize_url(
            "https://github.com/login/oauth/authorize",
            "cid",
            "st-1",
            "read:user user:email",
            Some("http://app/auth?provider=github"),
            None,
        );
        assert!(url.starts_with("https://github.com/login/oauth/authorize?"));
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
        assert_eq!(get("scope").as_deref(), Some("read:user user:email"));
        assert_eq!(
            get("redirect_uri").as_deref(),
            Some("http://app/auth?provider=github")
        );
        // 无 scope:仅 response_type/client_id/state 三参
        let no_scope = oauth2::url::Url::parse(&authorize_url(
            "https://idp/authorize",
            "c",
            "s",
            "",
            None,
            None,
        ))
        .unwrap();
        let keys: Vec<_> = no_scope.query_pairs().map(|(k, _)| k.to_string()).collect();
        assert_eq!(keys, vec!["response_type", "client_id", "state"]);
    }

    /// TUNGSTEN_V1 D4/C-01:PKCE 的「名实」判据 —— 传了 verifier 才在授权 URL 上
    /// 出现 `code_challenge(S256)`,且 challenge 是摘要而非 verifier 原文;
    /// 反向不变 = 不传 verifier 时**零** PKCE 参数(标准件负责编码,本用例只钉
    /// 参数存在性这一条,防止「配了不生效」形态复活)。
    #[test]
    fn authorize_url_attaches_pkce_only_with_verifier() {
        let with = oauth2::url::Url::parse(&authorize_url(
            "https://idp/authorize",
            "cid",
            "st",
            "openid",
            None,
            Some(&"a".repeat(43)),
        ))
        .unwrap();
        let get = |k: &str| {
            with.query_pairs()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.to_string())
        };
        assert_eq!(get("code_challenge_method").as_deref(), Some("S256"));
        let challenge = get("code_challenge").unwrap_or_default();
        assert!(!challenge.is_empty(), "challenge 缺失 = PKCE 配了不生效");
        assert!(
            !challenge.contains("aaaa"),
            "challenge 必须是 verifier 的摘要:{}",
            challenge
        );
        let without = oauth2::url::Url::parse(&authorize_url(
            "https://idp/authorize",
            "cid",
            "st",
            "",
            None,
            None,
        ))
        .unwrap();
        assert!(
            without
                .query_pairs()
                .all(|(k, _)| !k.starts_with("code_challenge")),
            "无 verifier 却带 PKCE 参数"
        );
    }

    #[test]
    fn profile_extraction_and_paths() {
        let user = serde_json::json!({
            "id": 42, "login": "octo", "email": "o@x", "created_at": "2015-04-10T16:00:00Z"
        });
        let p = profile_from_json(&user, "id", "login", "email", Some("created_at"), None).unwrap();
        assert_eq!(p.provider_account_id, "42");
        assert_eq!(p.username, "octo");
        assert_eq!(p.email.as_deref(), Some("o@x"));
        assert_eq!(p.created_at_epoch, Some(1_428_681_600));
        // 缺 id = Err(宁缺毋造)
        assert!(
            profile_from_json(&serde_json::json!({}), "id", "login", "email", None, None).is_err()
        );
    }

    /// percent-encoding crate 等价性:unreserved 保留、其余编码(与旧手写
    /// 实现逐字节一致,GitHub username 场景 golden)。
    #[test]
    fn percent_encode_keeps_unreserved() {
        assert_eq!(percent_encode("octo-cat_1.0~"), "octo-cat_1.0~");
        assert_eq!(percent_encode("a b:c"), "a%20b%3Ac");
        assert_eq!(percent_encode("100%"), "100%25");
    }
}
