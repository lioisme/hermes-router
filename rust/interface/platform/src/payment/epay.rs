//! EPay(易支付)适配器:经典 MD5-key-append 签名 + 「签名即创建」形态。
//!
//! (`submit.php` 腿:form/query 同权,剔 `sign`+`sign_type` 后 MD5 验签)、
//! `src/model/service/epay_return.go:84`(出站回调:`money` 以 `%.4f`、
//! `trade_status=TRADE_SUCCESS`、pid 强制数字)、`src/mq/worker.go:208`(回调 = GET query)。
//!
//! 能力诚实声明(V192):易支付面板生态**无标准主动查询腿** —— `query_paid` 返回
//! [`PayError::Unsupported`],对账半区降级为「过期收敛 + 台账可见 + 管理端手工补单」,
//! 禁伪装支持(先例:`catalog_unsupported`)。

use reqwest::Url;

use super::{
    canonical, constant_time_eq_hex, parse_amount_micros, Checkout, CheckoutKind, CreateOrder,
    NotifyRaw, PayError, PaymentFact, ProviderConfig, Reject,
};

/// MD5(canonical + secret) 小写 hex(上游 `sign.go:17-27` 逐字同构;key 直接追加,
/// 无分隔符 —— 金向量见 `wiki/API.md:462-469`)。
pub(crate) fn sign_md5(canonical_str: &str, secret: &str) -> String {
    use md5::{Digest as _, Md5};
    let mut h = Md5::new();
    h.update(canonical_str.as_bytes());
    h.update(secret.as_bytes());
    hex::encode(h.finalize())
}

/// EPay 参数组(剔 `sign`+`sign_type`、跳空值)→ 规范化串。
fn epay_canonical(pairs: &[(String, String)]) -> String {
    let filtered: Vec<_> = pairs
        .iter()
        .filter(|(k, _)| k != "sign" && k != "sign_type")
        .cloned()
        .collect();
    canonical(&filtered)
}

/// 「签名即创建」:返回**完整签名的 submit.php URL**,浏览器到访时 PSP 才建单
/// (任务书 §7.4 施工修正 2;经典面板应答为 302/HTML,无可靠 JSON 可解析)。
/// `provider_trade_no` 在回调时才产生 ⇒ 本方言对账腿 = Unsupported(V192)。
/// UNHEXTRIUM W5:通道配置了 token/network 时随签名参数下发(上游 EPay 腿
/// 先认 `type=token.network` 选择器、再认请求 `token`/`network`);半配置硬拒。
pub(crate) fn create_url(
    cfg: &ProviderConfig,
    order: &CreateOrder<'_>,
) -> Result<Checkout, PayError> {
    let mut pairs: Vec<(String, String)> = vec![
        ("pid".into(), cfg.pid.clone()),
        ("type".into(), "alipay".into()),
        ("currency".into(), cfg.currency.clone()),
        // 通道侧应收额(V-SM-04 金额轴纪律;与 GMPay 同批清偿):PSP 收通道币种,
        // 取 provider 轴;CNY 通道旧形态发 USD 数值 = P0 V-SM-16。
        (
            "money".into(),
            super::amount_string(order.provider_amount_micros),
        ),
        ("out_trade_no".into(), order.topup_no.to_string()),
        ("notify_url".into(), order.notify_url.to_string()),
    ];
    if let Some(name) = order.name {
        if !name.is_empty() {
            pairs.push(("name".into(), name.to_string()));
        }
    }
    if let Some(return_url) = order.return_url {
        if !return_url.is_empty() {
            pairs.push(("return_url".into(), return_url.to_string()));
        }
    }
    // token/network 成对下发(UNHEXTRIUM W5);只填一个 = 配置半坏,硬拒
    match (cfg.token.is_empty(), cfg.network.is_empty()) {
        (true, true) => {}
        (false, false) => {
            pairs.push(("token".into(), cfg.token.clone()));
            pairs.push(("network".into(), cfg.network.clone()));
        }
        _ => return Err(PayError::Shape("token_network_pair")),
    }
    let signature = sign_md5(&epay_canonical(&pairs), &cfg.secret);
    pairs.push(("sign".into(), signature));
    pairs.push(("sign_type".into(), "MD5".into()));
    let mut url = Url::parse(&format!(
        "{}/payments/epay/v1/order/create-transaction/submit.php",
        cfg.api_base_url.trim_end_matches('/')
    ))
    .expect("provider api_base_url validated at write path");
    for (k, v) in &pairs {
        url.query_pairs_mut().append_pair(k, v);
    }
    Ok(Checkout {
        payment_url: url.to_string(),
        // 「签名即创建」= 浏览器到访才建单,载体恒为跳转 URL
        kind: CheckoutKind::Redirect,
        provider_trade_no: None,
    })
}

pub(crate) async fn query_paid(
    _http: &reqwest::Client,
    _cfg: &ProviderConfig,
    _provider_trade_no: &str,
    _timeout: std::time::Duration,
) -> Result<Option<String>, PayError> {
    Err(PayError::Unsupported)
}

/// 回调解析(GET query 形态;上游 `epay_return.go:94-119` 字段集)。
/// V-SM-17:POST form/JSON 载体同键同权 —— 面板生态存在 POST 投递,回调路由
/// 已收 JSON(payments.rs notify 腿),适配器内一票拒绝 = 形态面窄于路由面。
pub(crate) fn parse_notify(
    cfg: &ProviderConfig,
    raw: &NotifyRaw,
) -> Result<(PaymentFact, String), Reject> {
    let pairs = match raw {
        NotifyRaw::Pairs(p) => p.clone(),
        NotifyRaw::Json(v) => {
            let obj = v.as_object().ok_or(Reject::BadParams)?;
            let mut pairs = Vec::new();
            for (k, val) in obj {
                if let Some(s) = super::json_scalar_to_string(val) {
                    pairs.push((k.clone(), s));
                }
            }
            pairs
        }
    };
    let get = |key: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    let signature = get("sign").ok_or(Reject::NoSignature)?;
    let expected = sign_md5(&epay_canonical(&pairs), &cfg.secret);
    if !constant_time_eq_hex(&expected, &signature) {
        return Err(Reject::BadSignature);
    }
    // 上游出站把 pid 强制为数字串(`epay_return.go:89`);以串比对兼容面板差异
    let pid = get("pid").ok_or(Reject::BadParams)?;
    if pid.trim() != cfg.pid.trim() {
        return Err(Reject::BadSignature);
    }
    let trade_status = get("trade_status").ok_or(Reject::BadParams)?;
    if trade_status != "TRADE_SUCCESS" {
        return Err(Reject::NotSuccess);
    }
    let topup_no = get("out_trade_no").ok_or(Reject::BadParams)?;
    let provider_trade_no = get("trade_no").ok_or(Reject::BadParams)?;
    // `money` 以 `%.4f` 出站("100.0000")⇒ 归一 micros 后比整数(§5.4-2)
    let money = get("money").ok_or(Reject::BadParams)?;
    let captured_micros = parse_amount_micros(&money).ok_or(Reject::BadParams)?;
    let digest = super::digest_of(&epay_canonical(&pairs));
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

    const SECRET: &str = "gmpay_secret_key";

    /// 金向量(AC-06):上游协议文档实值
    #[test]
    fn md5_matches_reference_vector() {
        let canonical_str = "money=100&name=VIP&notify_url=https://merchant.example/notify&\
out_trade_no=ORD202605230001&pid=1000&return_url=https://merchant.example/return&type=alipay";
        // 待签串尾部直接追加 secret(无分隔符)
        assert_eq!(
            sign_md5(canonical_str, SECRET),
            "0b6f953297580b6370f7023db2c638e8"
        );
    }

    fn cfg() -> ProviderConfig {
        ProviderConfig {
            pid: "1000".into(),
            secret: SECRET.into(),
            api_base_url: "https://pay.example.com".into(),
            currency: "usd".into(),
            network: String::new(),
            token: String::new(),
            params: serde_json::Value::Null,
            private_key_pem: None,
        }
    }

    fn order() -> CreateOrder<'static> {
        CreateOrder {
            topup_no: "018f3c2a7b1d4e5f6a7b8c9d0e1f2a3b",
            amount_micros: 100_000_000,
            provider_amount_micros: 10_000_000,
            name: Some("VIP"),
            notify_url: "https://merchant.example/payments/notify/1",
            return_url: Some("https://merchant.example/payments/018f3c2a7b1d4e5f6a7b8c9d0e1f2a3b"),
        }
    }

    #[test]
    fn create_url_is_fully_signed_and_carries_currency() {
        let checkout = create_url(&cfg(), &order()).unwrap();
        let url = Url::parse(&checkout.payment_url).unwrap();
        assert!(url
            .path()
            .ends_with("/payments/epay/v1/order/create-transaction/submit.php"));
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let get = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        // SM-04:money = 通道侧轴(provider_amount_micros = 10_000_000 ⇒ "10");
        // 入账轴 100_000_000 永不出站(V-SM-04;P0 V-SM-16 清偿后新契约)
        assert_eq!(get("money").as_deref(), Some("10"));
        assert_eq!(get("currency").as_deref(), Some("usd"));
        assert_eq!(get("type").as_deref(), Some("alipay"));
        assert_eq!(get("sign_type").as_deref(), Some("MD5"));
        // 自验:剔除 sign/sign_type 后按同算法重算必相等
        let expected = sign_md5(&epay_canonical(&pairs), SECRET);
        assert_eq!(get("sign").as_deref(), Some(expected.as_str()));
        assert!(checkout.provider_trade_no.is_none());
    }

    #[test]
    fn create_url_carries_asset_pair_and_rejects_half_config() {
        let mut c = cfg();
        c.token = "USDT".into();
        c.network = "tron".into();
        let checkout = create_url(&c, &order()).unwrap();
        let url = Url::parse(&checkout.payment_url).unwrap();
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let get = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get("token").as_deref(), Some("USDT"));
        assert_eq!(get("network").as_deref(), Some("tron"));
        // 资产对参与签名(上游 EPay 签名覆盖全部非空参数)
        let expected = sign_md5(&epay_canonical(&pairs), SECRET);
        assert_eq!(get("sign").as_deref(), Some(expected.as_str()));

        c.network.clear();
        assert!(matches!(
            create_url(&c, &order()),
            Err(PayError::Shape("token_network_pair"))
        ));
    }

    fn notify_pairs(money: &str) -> Vec<(String, String)> {
        vec![
            ("pid".into(), "1000".into()),
            ("trade_no".into(), "20260523171652123456001".into()),
            ("out_trade_no".into(), "ORD202605230001".into()),
            ("type".into(), "alipay".into()),
            ("name".into(), "VIP".into()),
            ("money".into(), money.into()),
            ("trade_status".into(), "TRADE_SUCCESS".into()),
        ]
    }

    #[test]
    fn notify_parses_four_decimal_money_and_field_set_matches_epay_shape() {
        let mut pairs = notify_pairs("100.0000");
        let signature = sign_md5(&epay_canonical(&pairs), SECRET);
        pairs.push(("sign".into(), signature));
        pairs.push(("sign_type".into(), "MD5".into()));
        let (fact, digest) = parse_notify(&cfg(), &NotifyRaw::Pairs(pairs)).unwrap();
        assert_eq!(
            fact,
            PaymentFact {
                topup_no: "ORD202605230001".into(),
                provider_trade_no: "20260523171652123456001".into(),
                captured_micros: 100_000_000,
            }
        );
        assert_eq!(digest.len(), 64);
    }

    #[test]
    fn notify_rejects_tampered_missing_and_unsuccessful() {
        // 缺签名
        assert_eq!(
            parse_notify(&cfg(), &NotifyRaw::Pairs(notify_pairs("100.0000"))).unwrap_err(),
            Reject::NoSignature
        );
        // 篡改 money ⇒ 验签必败
        let mut tampered = notify_pairs("0.0100");
        let signature = sign_md5(&epay_canonical(&notify_pairs("100.0000")), SECRET);
        tampered.push(("sign".into(), signature));
        assert_eq!(
            parse_notify(&cfg(), &NotifyRaw::Pairs(tampered)).unwrap_err(),
            Reject::BadSignature
        );
        // 非成功态(面板可能投递 TRADE_FINISHED 等别名 ⇒ 不结算,如实归类)
        let mut pairs = notify_pairs("100.0000");
        pairs[6] = ("trade_status".into(), "TRADE_FINISHED".into());
        let signature = sign_md5(&epay_canonical(&pairs), SECRET);
        pairs.push(("sign".into(), signature));
        assert_eq!(
            parse_notify(&cfg(), &NotifyRaw::Pairs(pairs)).unwrap_err(),
            Reject::NotSuccess
        );
        // 查询腿 = 诚实不支持(V192)
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let err = rt.block_on(query_paid(
            &reqwest::Client::new(),
            &cfg(),
            "t",
            std::time::Duration::from_secs(1),
        ));
        assert!(matches!(err, Err(PayError::Unsupported)));
    }
}
