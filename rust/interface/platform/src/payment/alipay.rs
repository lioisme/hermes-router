//! 支付宝开放平台 · 电脑网站支付适配器（TELLUR_V1 批次三）。
//!
//! 事实按开放平台规范自研客户端）：
//! * 下单 = `alipay.trade.page.pay`，**本地 BuildURL**（`trade.go:9-11`：
//!   `TradePagePay → c.BuildURL`）⇒ 与 EPay 同形态「签名即创建」，浏览器到访才建单；
//! * 系统参数位 = `app_id/method/format=JSON/charset=utf-8/sign_type=RSA2/timestamp/
//!   version=1.0`（`alipay.go:348-354` + `alipay_type.go:18-20`），业务参数走
//!   `biz_content`（JSON 串）；
//! * 规范化串 = `k=v` 整串 ASCII 升序 `&` 连接（`encode.go:40-42`）⇒ 与 epay/gmpay
//!   同一枚 `canonical()`，零第二份排序实现；
//! * **验签剔除集 = `sign` + `sign_type` + `alipay_cert_sn`**（`alipay.go:514`）；
//! * 通知字段 `out_trade_no` / `total_amount`（元，两位小数串）/ `trade_status` /
//!   `seller_id`（`notify_type.go`）⇒ 成功判据 `TRADE_SUCCESS|TRADE_FINISHED`；
//! * 查单 = `alipay.trade.query`（`trade_type.go:130-131`，以**我方单号**寻址）⇒
//!   支付宝**有**主动对账腿（与 EPay 的诚实 `Unsupported` 相反）。
//!
//! 两处刻意取舍（登记而非静默）：
//! 1. `timestamp` 按**北京时间**送（协议要求 `yyyy-MM-dd HH:mm:ss`，中国自 1991 年起
//!    无夏令时 ⇒ 固定 +08:00 是协议事实而非机器时区;R13 约束的是**依赖机器时区**
//!    的取法,为外部协议做整数偏移不在其列）；
//! 2. **同步应答不验签**：出站走装配层 TLS（内嵌根，同 gmpay/epay 三家的既有口径），
//!    且这里加了**金额等值**这道数据闸（V183 的对账半区：同步应答同样是「申报」）。
//!    证书模式（`alipay_cert_sn` + 平台公钥下载轮换）开工时同步验签一并落，见任务书 §6。
//!
//! 分层纪律（V188 原样覆盖本文件）：零 SQL、零业务判定；RSA 原语走 `shared::crypto` 单源。

use serde_json::Value;

use super::{
    canonical, digest_of, json_scalar_to_string, parse_amount_micros, Checkout, CheckoutKind,
    CreateOrder, NotifyRaw, PayError, PaymentFact, ProviderConfig, QueryRef, Reject,
};

const GATEWAY_PATH: &str = "/gateway.do";
const PAGE_PAY_METHOD: &str = "alipay.trade.page.pay";
const QUERY_METHOD: &str = "alipay.trade.query";
const QUERY_RESPONSE_NODE: &str = "alipay_trade_query_response";
const SUCCESS_CODE: &str = "10000";
const PRODUCT_CODE: &str = "FAST_INSTANT_TRADE_PAY";
const SIGN_TYPE: &str = "RSA2";
/// 北京时间偏移（秒）。协议要求的挂钟格式无时区后缀 ⇒ 只能送对的那一侧的挂钟。
const BEIJING_OFFSET_SECS: i64 = 8 * 3600;
const TRADE_SUCCESS: &str = "TRADE_SUCCESS";
const TRADE_FINISHED: &str = "TRADE_FINISHED";
/// WO-156 令①:PSP 终态失败(交易关闭)⇒ 对账腿落 failed。
const TRADE_CLOSED: &str = "TRADE_CLOSED";
const MICROS_PER_CENT: i64 = 10_000;

/// 验签剔除集（上游 `alipay.go:514` 逐字同集：`sign` + `sign_type` + `alipay_cert_sn`）。
fn signed_pairs(pairs: &[(String, String)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .filter(|(k, _)| k != "sign" && k != "sign_type" && k != "alipay_cert_sn")
        .cloned()
        .collect()
}

/// 元（两位小数）串化：micros → `"71.50"`。全程整数，零浮点参与
/// （`amount.total` 与 `total_amount` 两侧都走这条式子，比对才不会漂）。
pub(crate) fn yuan_two_dp(micros: i64) -> String {
    debug_assert!(micros > 0);
    let cents = micros / MICROS_PER_CENT;
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// 北京时间挂钟串（`yyyy-MM-dd HH:mm:ss`）。
fn beijing_clock(epoch: i64) -> String {
    chrono::DateTime::from_timestamp(epoch + BEIJING_OFFSET_SECS, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// 系统参数 + 业务参数 → 规范化串（调用方给 `timestamp`/`nonce` 之类的可变位，
/// 纯函数便于金向量钉死）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn sign_content(
    app_id: &str,
    method: &str,
    notify_url: Option<&str>,
    return_url: Option<&str>,
    timestamp: &str,
    biz_content: &str,
) -> String {
    let mut pairs: Vec<(String, String)> = vec![
        ("app_id".into(), app_id.to_string()),
        ("method".into(), method.to_string()),
        ("format".into(), "JSON".to_string()),
        ("charset".into(), "utf-8".to_string()),
        ("sign_type".into(), SIGN_TYPE.to_string()),
        ("timestamp".into(), timestamp.to_string()),
        ("version".into(), "1.0".to_string()),
    ];
    if let Some(url) = notify_url.filter(|s| !s.is_empty()) {
        pairs.push(("notify_url".into(), url.to_string()));
    }
    if let Some(url) = return_url.filter(|s| !s.is_empty()) {
        pairs.push(("return_url".into(), url.to_string()));
    }
    if !biz_content.is_empty() {
        pairs.push(("biz_content".into(), biz_content.to_string()));
    }
    canonical(&pairs)
}

/// 签名值(两腿共用;`sign` 永不参与自身签名串 —— 签名串来自 `sign_content`)。
fn signed_with(cfg: &ProviderConfig, content: &str) -> Result<String, PayError> {
    let private_pem = cfg
        .private_key_pem
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or(PayError::Shape("alipay_private_key_missing"))?;
    hermes_core_primitives::crypto::rsa_sign_sha256_base64(private_pem, content)
        .map_err(|_| PayError::Shape("alipay_private_key_invalid"))
}

/// 签名后的完整请求 URL（`sign` 值必经 URL 编码，而签名串用**未编码**原值 ——
/// 支付宝两侧都按原值算，把编码后的串拿去签名 = 全站验签失败）。
fn signed_url(
    cfg: &ProviderConfig,
    content: &str,
    query_pairs: &[(String, String)],
) -> Result<String, PayError> {
    let signature = signed_with(cfg, content)?;
    let base = cfg.api_base_url.trim_end_matches('/');
    let url = format!("{base}{GATEWAY_PATH}").parse::<reqwest::Url>();
    let mut url = url.map_err(|_| PayError::Shape("alipay_api_base_url_invalid"))?;
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in query_pairs {
            q.append_pair(k, v);
        }
        q.append_pair("sign", &signature);
    }
    Ok(url.to_string())
}

fn app_id(cfg: &ProviderConfig) -> Result<String, PayError> {
    cfg.params
        .get("app_id")
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .map(|v| v.to_string())
        .ok_or(PayError::Shape("alipay_params_missing_app_id"))
}

/// 电脑网站支付 = 本地建 URL（零服务端往返，与 EPay 同形态）。
pub(crate) fn page_pay_url(
    cfg: &ProviderConfig,
    order: &CreateOrder<'_>,
) -> Result<Checkout, PayError> {
    if cfg.currency != "cny" {
        return Err(PayError::Shape("alipay_settles_cny_only"));
    }
    let total = yuan_two_dp(order.provider_amount_micros);
    let mut biz = serde_json::Map::new();
    biz.insert("out_trade_no".into(), Value::String(order.topup_no.into()));
    biz.insert("total_amount".into(), Value::String(total));
    biz.insert(
        "subject".into(),
        Value::String(
            order
                .name
                .filter(|n| !n.is_empty())
                .unwrap_or(order.topup_no)
                .into(),
        ),
    );
    biz.insert("product_code".into(), Value::String(PRODUCT_CODE.into()));
    let biz_content = Value::Object(biz).to_string();
    let timestamp = beijing_clock(hermes_core_primitives::time::now_epoch());
    let content = sign_content(
        &app_id(cfg)?,
        PAGE_PAY_METHOD,
        Some(order.notify_url),
        order.return_url,
        &timestamp,
        &biz_content,
    );
    // 送出去的参数 = 参与签名的参数（同一份构造，禁止两处各拼一份 ⇒ 签名漂移的成因）
    let mut pairs = url_pairs(&content);
    pairs.push(("charset".into(), "utf-8".into()));
    let url = signed_url(cfg, &content, &pairs)?;
    Ok(Checkout {
        payment_url: url,
        kind: CheckoutKind::Redirect,
        // 「签名即创建」= 建单期无支付宝交易号；查单以我方单号寻址 ⇒ 对账不受影响
        provider_trade_no: None,
    })
}

/// 规范化串还原成待送参数对（值不预编码；`Url::query_pairs_mut` 负责编码）。
fn url_pairs(content: &str) -> Vec<(String, String)> {
    content
        .split('&')
        .filter_map(|seg| {
            seg.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect()
}

/// 主动查单（对账腿）：以我方单号寻址，成功 = `code=10000` + 终态 + **金额等值**。
pub(crate) async fn query_paid(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    q: &QueryRef<'_>,
    timeout: std::time::Duration,
) -> Result<Option<String>, PayError> {
    let biz = format!(r#"{{"out_trade_no":"{}"}}"#, q.topup_no);
    let timestamp = beijing_clock(hermes_core_primitives::time::now_epoch());
    let content = sign_content(&app_id(cfg)?, QUERY_METHOD, None, None, &timestamp, &biz);
    let mut pairs = url_pairs(&content);
    pairs.push(("charset".into(), "utf-8".into()));
    let signature = signed_with(cfg, &content)?;
    pairs.push(("sign".into(), signature));
    // 开放平台的调用形态 = 公共参数 + biz_content + sign 一起以
    // `application/x-www-form-urlencoded` **主体**送出(URL 只到 gateway.do);
    // 全塞 query 会被判 `40002 Invalid Arguments`(本批集成用例照出)
    let resp = http
        .post(format!(
            "{}{GATEWAY_PATH}",
            cfg.api_base_url.trim_end_matches('/')
        ))
        .timeout(timeout)
        .form(&pairs)
        .send()
        .await
        .map_err(PayError::Transport)?;
    let body: Value = resp
        .json()
        .await
        .map_err(|_| PayError::Shape("alipay_envelope"))?;
    let node = body
        .get(QUERY_RESPONSE_NODE)
        // 失败应答只有 `error_response` ⇒ 业务码原样携带（呈现层稳定码）
        .cloned()
        .or_else(|| body.get("error_response").cloned())
        .ok_or(PayError::Shape("alipay_query_response_missing"))?;
    let code = json_scalar_to_string(&node.get("code").cloned().unwrap_or(Value::Null))
        .unwrap_or_default();
    if code != SUCCESS_CODE {
        let message = node
            .get("sub_msg")
            .and_then(Value::as_str)
            .or_else(|| node.get("msg").and_then(Value::as_str))
            .unwrap_or_default();
        return Err(PayError::Rejected {
            // 支付宝业务码是 5 位数字串 ⇒ 能转则转（探测臂按码位如实回显），转不了才落 0
            code: code.parse().unwrap_or_default(),
            message: format!("alipay {code}: {message}"),
        });
    }
    let status = node
        .get("trade_status")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if status == TRADE_CLOSED {
        return Err(PayError::Terminal(format!("alipay trade_status {status}")));
    }
    if !matches!(status, TRADE_SUCCESS | TRADE_FINISHED) {
        return Ok(None);
    }
    // 金额等值闸：同步应答也是「申报」，与通知腿同尺（V183 的对账半区）。
    // 缺 `total_amount` 时不猜 ⇒ 视为未付（宁可不结，也不给无凭证的入账开门）。
    let reported = node
        .get("total_amount")
        .and_then(Value::as_str)
        .and_then(parse_amount_micros)
        .ok_or(PayError::Shape("alipay_query_amount_missing"))?;
    // `expect = 0` 只属于探测腿(无对应单可比);其余一律必须等值
    if q.expect_amount_micros > 0 && reported != q.expect_amount_micros {
        return Err(PayError::Shape("alipay_query_amount_mismatch"));
    }
    let trade_no = node
        .get("trade_no")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(PayError::Shape("alipay_query_missing_trade_no"))?;
    Ok(Some(trade_no.to_string()))
}

/// 异步通知验签 + 归一（V184 四闸的「验签 ∧ 归属」两闸在这里）。
pub(crate) fn parse_notify(
    cfg: &ProviderConfig,
    raw: &NotifyRaw,
) -> Result<(PaymentFact, String), Reject> {
    // 支付宝通知恒 form POST（GET query 形态 = 形状不符，同拒）
    let NotifyRaw::Pairs(pairs) = raw else {
        return Err(Reject::BadParams);
    };
    let Some(signature) = pairs
        .iter()
        .find(|(k, _)| k == "sign")
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
    else {
        return Err(Reject::NoSignature);
    };
    let content = canonical(&signed_pairs(pairs));
    // `cfg.secret` = 支付宝公钥（应用公钥证书模式未开工 ⇒ 剔除集仍按三项实现）
    let verified = hermes_core_primitives::crypto::rsa_verify_sha256_base64(
        cfg.secret.trim(),
        &content,
        signature,
    )
    .map_err(|_| Reject::BadParams)?;
    if !verified {
        return Err(Reject::BadSignature);
    }
    let field = |key: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    // 归属闸：`app_id` 必须是本通道配的那个（别的应用的通知打到这里 = 拒）
    if let Some(configured) = cfg.params.get("app_id").and_then(Value::as_str) {
        if !configured.is_empty() && field("app_id").as_deref() != Some(configured) {
            return Err(Reject::BadSignature);
        }
    }
    // 可选卖家号绑定（配了才判；未配 = 不判，与 notify_allow_cidrs 同规）
    if let Some(seller) = cfg
        .params
        .get("seller_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        if field("seller_id").as_deref() != Some(seller) {
            return Err(Reject::BadSignature);
        }
    }
    let topup_no = field("out_trade_no").ok_or(Reject::BadParams)?;
    let provider_trade_no = field("trade_no").ok_or(Reject::BadParams)?;
    if !matches!(
        field("trade_status").as_deref(),
        Some(TRADE_SUCCESS) | Some(TRADE_FINISHED)
    ) {
        return Err(Reject::NotSuccess);
    }
    // `total_amount` = 元两位小数 ⇒ 归一到 micros 后比整数（禁字符串比对）
    let captured_micros = field("total_amount")
        .as_deref()
        .and_then(parse_amount_micros)
        .ok_or(Reject::BadParams)?;
    // 摘要 = 被验签的那一份规范化串（签名位已剔除 ⇒ 零密钥材料零签名值）
    let digest = digest_of(&content);
    Ok((
        PaymentFact {
            topup_no,
            provider_trade_no,
            captured_micros,
        },
        digest,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn yuan_two_dp_is_integer_track() {
        assert_eq!(yuan_two_dp(71_500_000), "71.50");
        assert_eq!(yuan_two_dp(10_000_000), "10.00");
        assert_eq!(yuan_two_dp(10_000), "0.01");
        assert_eq!(yuan_two_dp(1_234_567_890_000), "1234567.89");
    }

    #[test]
    fn sign_content_sorts_whole_pair_strings_and_skips_empty_optionals() {
        let both = sign_content(
            "2021001",
            PAGE_PAY_METHOD,
            Some("https://x/n"),
            Some("https://x/r"),
            "2026-10-04 10:00:00",
            "{}",
        );
        // `canonical()` 对 `k=v` **整串**升序(上游 sort.Strings 同构),不是按键排序
        // ⇒ 逐字钉住,防「请求侧与验签侧各排一次」的签名漂移
        assert_eq!(
            both,
            "app_id=2021001&biz_content={}&charset=utf-8&format=JSON&method=alipay.trade.page.pay&notify_url=https://x/n&return_url=https://x/r&sign_type=RSA2&timestamp=2026-10-04 10:00:00&version=1.0"
        );
        let bare = sign_content("2021001", QUERY_METHOD, None, None, "t", "");
        assert!(
            bare.starts_with("app_id=2021001&charset=utf-8&format=JSON&method=alipay.trade.query&"),
            "{bare}"
        );
        assert!(
            !bare.contains("notify_url")
                && !bare.contains("return_url")
                && !bare.contains("biz_content")
        );
        // 请求签名吃 `sign_type`(公共请求参数的一部分),但绝不吃 `sign` 自身
        assert!(bare.contains("sign_type=RSA2"), "{bare}");
        assert!(!bare.contains("sign="), "{bare}");
    }

    #[test]
    fn notify_signature_covers_amount_and_rejects_every_tampering() {
        let cfg = config();
        let pairs = |status: &str, amount: &str, sign: &str| {
            vec![
                ("app_id".to_string(), "2021001".to_string()),
                ("charset".to_string(), "utf-8".to_string()),
                ("gmt_payment".to_string(), "2026-10-04 10:00:00".to_string()),
                ("out_trade_no".to_string(), TOPUP_NO.to_string()),
                ("total_amount".to_string(), amount.to_string()),
                ("trade_no".to_string(), "2026100422001".to_string()),
                ("trade_status".to_string(), status.to_string()),
                ("sign_type".to_string(), SIGN_TYPE.to_string()),
                ("sign".to_string(), sign.to_string()),
            ]
        };
        let (fact, digest) = parse_notify(
            &cfg,
            &NotifyRaw::Pairs(pairs(TRADE_SUCCESS, "71.50", SIG_SUCCESS)),
        )
        .unwrap();
        assert_eq!(fact.topup_no, TOPUP_NO);
        assert_eq!(fact.provider_trade_no, "2026100422001");
        assert_eq!(
            fact.captured_micros, 71_500_000,
            "元两位小数 → micros 同尺比对"
        );
        assert_eq!(digest.len(), 64);

        // 金额改一分 ⇒ 验签必失(签名串吃 total_amount ⇒「改额」与「伪造」同档)
        assert_eq!(
            parse_notify(
                &cfg,
                &NotifyRaw::Pairs(pairs(TRADE_SUCCESS, "71.49", SIG_SUCCESS))
            )
            .unwrap_err(),
            Reject::BadSignature
        );
        // 合法签名但非成功态 ⇒ NotSuccess(两种结论不得混为一谈)
        assert_eq!(
            parse_notify(
                &cfg,
                &NotifyRaw::Pairs(pairs("WAIT_BUYER_PAY", "71.50", SIG_WAIT))
            )
            .unwrap_err(),
            Reject::NotSuccess
        );
        // 归属:另一个 app_id 的通知(签名对它自己有效,但不是本应用)⇒ 拒
        let mut foreign = pairs(TRADE_SUCCESS, "71.50", SIG_SUCCESS);
        for (k, v) in foreign.iter_mut() {
            if k == "app_id" {
                *v = "2021999".into();
            }
        }
        assert_eq!(
            parse_notify(&cfg, &NotifyRaw::Pairs(foreign)).unwrap_err(),
            Reject::BadSignature
        );
        // 缺签名字段 ⇒ NoSignature;JSON 形态打到 form 方言 ⇒ BadParams
        let unsigned: Vec<(String, String)> = pairs(TRADE_SUCCESS, "71.50", SIG_SUCCESS)
            .into_iter()
            .filter(|(k, _)| k != "sign")
            .collect();
        assert_eq!(
            parse_notify(&cfg, &NotifyRaw::Pairs(unsigned)).unwrap_err(),
            Reject::NoSignature
        );
        assert_eq!(
            parse_notify(&cfg, &NotifyRaw::Json(serde_json::json!({ "sign": "x" }))).unwrap_err(),
            Reject::BadParams
        );
    }

    #[test]
    fn page_pay_url_requires_material_and_carries_unsigned_shape() {
        let cfg = config();
        let order = CreateOrder {
            topup_no: TOPUP_NO,
            amount_micros: 10_000_000,
            provider_amount_micros: 71_500_000,
            name: Some("在线充值"),
            notify_url: "https://api.test/payments/notify/1",
            return_url: Some("https://api.test/payments/abc"),
        };
        let checkout = page_pay_url(&cfg, &order).unwrap();
        assert!(matches!(checkout.kind, CheckoutKind::Redirect));
        assert!(checkout.provider_trade_no.is_none());
        assert!(checkout.payment_url.contains("/gateway.do?"));
        assert!(checkout
            .payment_url
            .contains("method=alipay.trade.page.pay"));
        // biz_content 里的金额必须是「元两位小数」且 URL 编码后仍可解码回同一份
        let parsed = reqwest::Url::parse(&checkout.payment_url).unwrap();
        let query: Vec<(String, String)> = parsed.query_pairs().into_owned().collect();
        let biz = query
            .iter()
            .find(|(k, _)| k == "biz_content")
            .map(|(_, v)| v.clone())
            .unwrap();
        assert!(biz.contains(r#""total_amount":"71.50""#), "{biz}");
        assert!(biz.contains(&format!(r#""out_trade_no":"{TOPUP_NO}""#)));
        assert!(query.iter().any(|(k, _)| k == "sign"));
        assert_eq!(
            query.iter().filter(|(k, _)| k == "timestamp").count(),
            1,
            "参数只能出现一次(签名与送出的必须是同一份)"
        );

        // 缺私钥 / 币种错配 ⇒ 拒且不出网（配置错误在调用侧成档）
        let mut no_key = config();
        no_key.private_key_pem = None;
        assert!(matches!(
            page_pay_url(&no_key, &order),
            Err(PayError::Shape("alipay_private_key_missing"))
        ));
        let mut usd = config();
        usd.currency = "usd".into();
        assert!(matches!(
            page_pay_url(&usd, &order),
            Err(PayError::Shape("alipay_settles_cny_only"))
        ));
        let mut no_app = config();
        no_app.params = json!({});
        assert!(matches!(
            page_pay_url(&no_app, &order),
            Err(PayError::Shape("alipay_params_missing_app_id"))
        ));
    }

    fn private_pem() -> String {
        ALI_PRIVATE_PEM_ARMORED.replace("TESTING KEY", "PRIVATE KEY")
    }

    fn config() -> ProviderConfig {
        ProviderConfig {
            pid: "2088100".into(),
            secret: ALI_PUBLIC_PEM.to_string(),
            api_base_url: "https://openapi.alipay.com".into(),
            currency: "cny".into(),
            network: String::new(),
            token: String::new(),
            params: json!({ "app_id": "2021001" }),
            private_key_pem: Some(private_pem()),
        }
    }

    const TOPUP_NO: &str = "0192f2b6e5a24c73b4f7d1a4c3b2e9ab";
    /// 通知签名（OpenSSL 侧对下方参数集独立生成；剔除集 = sign/sign_type/alipay_cert_sn，
    /// 与上游 `alipay.go:514` 同三项）。参数集任一字段改动都会验签失败 ⇒ 这三枚常量
    /// 就是「签名串吃了哪些字节」的证据。
    const SIG_SUCCESS: &str = "lxuSbCZj4tOdsPQC7UDEINOLJ7p2buKvvKu252ta2VmPEdD+pViFbOKKfTlxAUrG0IzntwRcwTx18PQbkcoEHWB0JaHD7Y6nwndFNDXGYlRAu2gX41ZIUL+eRlvtugvTHM1irozwqhNdxRSdyT5Eyc+/Y3amo8lgAPVBWnbLm74Zq9PoGCXYscJCeBp/Jop/FydX8BvnP+jZu1mvqxFuPFPKUpQV8Gm28sbgIX6P9XJmaRONjFmVb7nFt79QIcX/osB+hfZiqUPmAIsR5a1iL4JPsvqQPilh6AXDtuvdpXKDFyjfGquXJUnJ4KoykRYOouuuWo+JmjRDOOR2k5Rm5Q==";
    const SIG_WAIT: &str = "F8ozcCBeTOec8g/bsQZLy4xievrEZ7f2FgZbuINXwKqJOcO5pgIWdrmugL3Ztb1wWtws4B/aixmUIcVyBS8Hl+UrAje2Nhqq9ZTFipVk7DhwRZwWOs0ymyQeTnVBFtOSNm+ATBEOYZpmfniHcdkiobyZQAvKdECTgRcv7h/OrrpKEeCOgPU6YHOFeJPgOCuEV9bw+7qffSUyuhtd0G89A56Jzx7RU5y8SBkUL37XBESDxRtKLBXuNpZtMgJuhvqhjBibT0X3xFIHqfGveCZvUVgZqUtB3p76r9SgFFt7OtPB19vXAKsRsIxWNTFgpRa3xzKeTaBA9ojwaW3tMMf+6g==";
    const ALI_PRIVATE_PEM_ARMORED: &str = "-----BEGIN TESTING KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC3DlOkaweX3TRY
ZCAExU+tI6GjMBgO1dcF4ojVa30GCsagebI7wo9Ls0Gvtd2lEXqANEEP+fNZiWwC
VNlxNFPyysOHUgCKWPAgvi9EXC8YUKSxUHK9KHnapKUIfteHzo4hZO05rvDtJXP3
ox/r88rU42st7GYStXX02wWwu/s1bipixBoFN5JWvGytyLCk52e80tb/WRI1V0J1
AbkgzuF5Qxd15BvwHUtddnBqBrovtdCMgxKNFell7YVB5w8o8FdaGTaY1Ox3j1fD
wUtDTZ6OI0WydtQzD92nJjZGLjk8AKaFZ2lGWwYxtXB18FhnP1SNulvrNjV8kboS
TjlFVZZRAgMBAAECggEABTLjtrtwbYRzgGAllaUZ6G+m30jWIhO6Jdlja/Y/yHxl
XDjgkjhqE+sNHkWivBWlPj9dqqu9WMlhlyZcP44OJUrTZ0Qxrjws460rD/yzPLRL
nRqNC6i63zYGVtmtWtbHrBSe9SCuCHokE0Aff7a+h7HGwTjhxD3BkhjnTjfkgEWq
maqBPFiAKi2twnsAUhZetsUIp9DEy+p6xDnDJyB9WkueaBbzFL+ROPLBH/bNhJaX
4gBdvHBLbAAz1/mUOuu72KNLK19o4g9KCqqrL//j4ysO+X25pXqfue3qsNoBImxK
E2/3WMYdjWLSpzjLGAUOIqPllW0BC78vTmbJRIE87QKBgQDq7er19YgKXZsXbtI5
JpGDkrQed1zhfM8Yzh3k7OCQsrLuB/h/2238wsLLtu7EdQKqvtDY7SJd34FCvMgc
JVzUA0GcbcM0UlC/WYV3GqKq+4whHr2wvZSJbU5bkGBrYh5C137WSXHlOSTaBvo/
a5e1PG9YFubZVKgY8EAY/G8prQKBgQDHeV9lNTyLa+VoV6ZpChYZX8L9mRXKxt32
u7Bwdzz1PJP8N9oMs1Gt6zOMHkh69CSFR2vFXCOQ/HOAj7jmOPta2cwcDcMLZZ/2
DYBhDCbKBuO772bel1B02bdPIw3dv0fK1sl8KEalmHl5pYnX0FfK0pzJiTMzwLly
s2PTbXN7tQKBgAdo15dIVjEVgLW9fg3lZIOE1f97/kbyW8nJfnHg8rg9mp0dTT4j
GpX1QpWQQHmbwyjFeerNl97kFLyZHaqdlw7sx136rERzMC7I0QfPpD/GTUYiJRN0
90FaXDVRGWlpn9C14T8688eqBLqHq87iQtepf02E82T5YY/fy/W9yHfFAoGAE2sx
ajzghAIg9yNxQ9CDjjzQUrfQc0kg2qAy8P/qo0UecvNM+ueKEBBRmFZqX+3ckEz/
pNrva3HoHJ/hNChf79w8Do8Yacee5ukxkkEIlapOCUGpFgpM/tMjEUUsWGYCqzB1
tOyG1CAf00PWQ3g407nlIYmFvogIha4JDdAd6fECgYEA6sq6XsfxmaWUB2y0dTTN
mSwKvgXig/7YP/Ar37MMMQday0/INx6XTKwpsE1/dCAa81C1nTbcuWImYItPBn1d
JkJN21UwoefeL2GgDv/3K1AQSlMa194LBlxabxhim2ey0YHonSBWqRBWCh3k4ITc
ok3aoQnZg9/JVLiUy1pK4co=
-----END TESTING KEY-----
";
    const ALI_PUBLIC_PEM: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAtw5TpGsHl900WGQgBMVP
rSOhozAYDtXXBeKI1Wt9BgrGoHmyO8KPS7NBr7XdpRF6gDRBD/nzWYlsAlTZcTRT
8srDh1IAiljwIL4vRFwvGFCksVByvSh52qSlCH7Xh86OIWTtOa7w7SVz96Mf6/PK
1ONrLexmErV19NsFsLv7NW4qYsQaBTeSVrxsrciwpOdnvNLW/1kSNVdCdQG5IM7h
eUMXdeQb8B1LXXZwaga6L7XQjIMSjRXpZe2FQecPKPBXWhk2mNTsd49Xw8FLQ02e
jiNFsnbUMw/dpyY2Ri45PACmhWdpRlsGMbVwdfBYZz9Ujbpb6zY1fJG6Ek45RVWW
UQIDAQAB
-----END PUBLIC KEY-----
";
}
