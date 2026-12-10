//! GMPay 适配器(GMPay 自有 v1 协议;HMAC-SHA256,form-urlencoded 出站)。
//!
//! (入站验签:pid→密钥 → HMAC-SHA256 → `ConstantTimeCompare`)、
//! `src/mq/worker.go:195`(出站回调 = POST JSON)、`src/route/router.go:83`
//! (创建腿 = `POST /payments/gmpay/v1/order/create-transaction`,JSON 与 form 同权)。
//!
//! 出站一律 `application/x-www-form-urlencoded` 且金额以字符串入签(任务书 §5.4-1):
//! form 腿在上游侧解析为原样字符串(`check_sign.go:53-58`),把「JSON 数字被 Go
//! 重格式化」整类签名漂移结构性关掉。

use serde_json::Value;

use super::{amount_string, digest_of, json_amount_to_micros, json_scalar_to_string};
use super::{
    canonical, constant_time_eq_hex, Checkout, CheckoutKind, CreateOrder, NotifyRaw, PayError,
    PaymentFact, ProviderConfig, Reject,
};

/// HMAC-SHA256(canonical, secret) 小写 hex(上游 `sign.go:27-38` 逐字同构)。
pub(crate) fn sign_hmac(canonical_str: &str, secret: &str) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(canonical_str.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// GMPay 参数组(剔 `signature`、跳空值)→ 规范化串。
fn gmpay_canonical(pairs: &[(String, String)]) -> String {
    let filtered: Vec<_> = pairs
        .iter()
        .filter(|(k, _)| k != "signature")
        .cloned()
        .collect();
    canonical(&filtered)
}

pub(crate) fn verify(
    cfg: &ProviderConfig,
    pairs: &[(String, String)],
) -> Result<PaymentFact, Reject> {
    let get = |key: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    let signature = get("signature").ok_or(Reject::NoSignature)?;
    let expected = sign_hmac(&gmpay_canonical(pairs), &cfg.secret);
    if !constant_time_eq_hex(&expected, &signature) {
        return Err(Reject::BadSignature);
    }
    // pid = 商户身份,必须在验签通过的载荷里与我方配置一致(防跨通道混淆)
    let pid = get("pid").ok_or(Reject::BadParams)?;
    if pid.trim() != cfg.pid.trim() {
        return Err(Reject::BadSignature);
    }
    let topup_no = get("order_id").ok_or(Reject::BadParams)?;
    let provider_trade_no = get("trade_id").ok_or(Reject::BadParams)?;
    // 回调仅在成功态投递(上游 `Status: mdb.StatusPaySuccess`);非 2 不结算
    let status = get("status").ok_or(Reject::BadParams)?;
    if status != "2" {
        return Err(Reject::NotSuccess);
    }
    let amount = get("amount").ok_or(Reject::BadParams)?;
    let captured_micros = super::parse_amount_micros(&amount).ok_or(Reject::BadParams)?;
    Ok(PaymentFact {
        topup_no,
        provider_trade_no,
        captured_micros,
    })
}

pub(crate) async fn create(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    order: &CreateOrder<'_>,
    timeout: std::time::Duration,
) -> Result<Checkout, PayError> {
    let mut pairs: Vec<(String, String)> = vec![
        ("pid".into(), cfg.pid.clone()),
        ("order_id".into(), order.topup_no.to_string()),
        ("currency".into(), cfg.currency.clone()),
        // 通道侧应收额(V-SM-04 金额轴纪律):PSP 收的是通道币种的钱,取冻结的
        // provider 轴;USD 入账轴(amount_micros)只进结算比对,永不直接出站。
        // CNY 通道旧形态发 USD 数值(少乘汇率)且结算谓词(provider 轴等值)
        // 必拒 ⇒ 资金链路断裂,P0 清偿点。
        ("amount".into(), amount_string(order.provider_amount_micros)),
        ("notify_url".into(), order.notify_url.to_string()),
    ];
    if let Some(name) = order.name {
        if !name.is_empty() {
            pairs.push(("name".into(), name.to_string()));
        }
    }
    if let Some(return_url) = order.return_url {
        if !return_url.is_empty() {
            pairs.push(("redirect_url".into(), return_url.to_string()));
        }
    }
    // token/network 同传或同缺(上游 `wiki/API.md:178`:只缺一个 = 参数错误)。
    // UNHEXTRIUM W5:写入口已拒绝半配置;此处仍硬拒,防存量半坏行静默退化为占位单。
    match (cfg.token.is_empty(), cfg.network.is_empty()) {
        (true, true) => {}
        (false, false) => {
            pairs.push(("token".into(), cfg.token.clone()));
            pairs.push(("network".into(), cfg.network.clone()));
        }
        _ => return Err(PayError::Shape("token_network_pair")),
    }
    let signature = sign_hmac(&gmpay_canonical(&pairs), &cfg.secret);
    pairs.push(("signature".into(), signature));

    let url = format!(
        "{}/payments/gmpay/v1/order/create-transaction",
        cfg.api_base_url.trim_end_matches('/')
    );
    let resp = http
        .post(url)
        .timeout(timeout)
        .form(&pairs)
        .send()
        .await
        .map_err(PayError::Transport)?;
    let body: Value = resp.json().await.map_err(|_| PayError::Shape("envelope"))?;
    let status_code = body
        .get("status_code")
        .and_then(Value::as_i64)
        .ok_or(PayError::Shape("status_code"))?;
    if status_code != 200 {
        return Err(PayError::Rejected {
            code: status_code,
            message: body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        });
    }
    let data = body.get("data").ok_or(PayError::Shape("data"))?;
    let trade_id = data
        .get("trade_id")
        .and_then(Value::as_str)
        .ok_or(PayError::Shape("trade_id"))?
        .to_string();
    let payment_url = data
        .get("payment_url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let payment_url = if payment_url.starts_with('/') {
        format!(
            "{}/{}",
            cfg.api_base_url.trim_end_matches('/'),
            payment_url.trim_start_matches('/')
        )
    } else {
        payment_url
    };
    if payment_url.is_empty() {
        return Err(PayError::Shape("payment_url"));
    }
    Ok(Checkout {
        // GMPay 回的是收银台跳转地址(payment_url)
        kind: CheckoutKind::Redirect,
        payment_url,
        provider_trade_no: Some(trade_id),
    })
}

/// 主动查询(GMPay 独有能力;`GET /pay/check-status/{trade_id}`,状态 2 = 已支付)。
pub(crate) async fn query_paid(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    provider_trade_no: &str,
    timeout: std::time::Duration,
) -> Result<Option<String>, PayError> {
    let url = format!(
        "{}/pay/check-status/{}",
        cfg.api_base_url.trim_end_matches('/'),
        provider_trade_no
    );
    let resp = http
        .get(url)
        .timeout(timeout)
        .send()
        .await
        .map_err(PayError::Transport)?;
    let body: Value = resp.json().await.map_err(|_| PayError::Shape("envelope"))?;
    let status_code = body
        .get("status_code")
        .and_then(Value::as_i64)
        .ok_or(PayError::Shape("status_code"))?;
    if status_code != 200 {
        return Err(PayError::Rejected {
            code: status_code,
            message: body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        });
    }
    let status = body
        .get("data")
        .and_then(|d| d.get("status"))
        .and_then(Value::as_i64)
        .ok_or(PayError::Shape("status"))?;
    // 已付 ⇒ 回带来的 PSP 交易号(本轮就是用它寻址的,原样交回让结算腿不必再猜);
    // 未付 ⇒ None(呈现层不动账)
    Ok((status == 2).then(|| provider_trade_no.to_string()))
}

/// 回调解析:POST JSON(上游 `worker.go:225-235` 形态)或 form(同键同权)。
pub(crate) fn parse_notify(
    cfg: &ProviderConfig,
    raw: &NotifyRaw,
) -> Result<(PaymentFact, String), Reject> {
    let (pairs, _digest_src): (Vec<(String, String)>, String) = match raw {
        NotifyRaw::Pairs(p) => (p.clone(), canonical(p)),
        NotifyRaw::Json(v) => {
            let obj = v.as_object().ok_or(Reject::BadParams)?;
            let mut pairs = Vec::new();
            for (k, val) in obj {
                if let Some(s) = json_scalar_to_string(val) {
                    pairs.push((k.clone(), s));
                }
            }
            let canon = canonical(&pairs);
            (pairs, canon)
        }
    };
    // 金额可能以 JSON number 出现(form 形态已是字符串)
    let mut fact = verify(cfg, &pairs)?;
    if let NotifyRaw::Json(v) = raw {
        if let Some(amount) = v.get("amount") {
            fact.captured_micros = json_amount_to_micros(amount).ok_or(Reject::BadParams)?;
        }
    }
    let digest = digest_of(&gmpay_canonical(&pairs));
    Ok((fact, digest))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "gmpay_secret_key";

    /// 金向量(AC-06):上游协议文档实值
    #[test]
    fn hmac_matches_reference_vector() {
        let canonical_str = "amount=100&currency=cny&name=VIP&network=tron&\
notify_url=https://merchant.example/notify&order_id=ORD202605230001&pid=1000&\
redirect_url=https://merchant.example/return&token=usdt";
        let signature = sign_hmac(canonical_str, SECRET);
        assert_eq!(
            signature,
            "6a0c1fb85b2598e2aac642ecf419ab7a26eb76bdbe68f48e7a92794234607d9a"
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

    fn notify_pairs(amount: &str) -> Vec<(String, String)> {
        vec![
            ("pid".into(), "1000".into()),
            ("trade_id".into(), "20260523171652123456001".into()),
            ("order_id".into(), "ORD202605230001".into()),
            ("amount".into(), amount.into()),
            ("actual_amount".into(), "14.29".into()),
            ("receive_address".into(), "TTestTronAddress001".into()),
            ("token".into(), "USDT".into()),
            ("block_transaction_id".into(), "0xabc123".into()),
            ("status".into(), "2".into()),
        ]
    }

    #[test]
    fn notify_json_parses_to_fact_and_field_set_matches_gmpay_shape() {
        // JSON 形态:PSP 签的是**它发送的标量形态**(amount = 数字 100 ⇒ "100",
        // 复刻 Go FormatFloat('f',-1));签名必须按同一归一形态计算,见任务书 §5.4-1
        let pairs = notify_pairs("100");
        let signature = sign_hmac(&gmpay_canonical(&pairs), SECRET);
        let mut obj = serde_json::Map::new();
        for (k, v) in &pairs {
            obj.insert(
                k.clone(),
                if k == "amount" {
                    serde_json::json!(100.0)
                } else {
                    serde_json::Value::String(v.clone())
                },
            );
        }
        obj.insert("signature".into(), serde_json::Value::String(signature));
        let (fact, digest) =
            parse_notify(&cfg(), &NotifyRaw::Json(serde_json::Value::Object(obj))).unwrap();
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
    fn notify_form_parses_and_tampered_amount_is_rejected() {
        let pairs = notify_pairs("100.0000");
        let signature = sign_hmac(&gmpay_canonical(&pairs), SECRET);
        let mut signed = pairs.clone();
        signed.push(("signature".into(), signature));
        let (fact, _) = parse_notify(&cfg(), &NotifyRaw::Pairs(signed.clone())).unwrap();
        assert_eq!(fact.captured_micros, 100_000_000);
        // 篡改金额 ⇒ 规范化串变化 ⇒ 验签必败(金额在签名覆盖面内)
        let mut tampered = pairs.clone();
        tampered[3] = ("amount".into(), "0.01".into());
        let bad_sig = sign_hmac(&gmpay_canonical(&notify_pairs("100.0000")), SECRET);
        tampered.push(("signature".into(), bad_sig));
        assert_eq!(
            parse_notify(&cfg(), &NotifyRaw::Pairs(tampered)).unwrap_err(),
            Reject::BadSignature
        );
    }

    #[test]
    fn notify_rejects_missing_and_mismatched_material() {
        // 缺签名
        assert_eq!(
            parse_notify(&cfg(), &NotifyRaw::Pairs(notify_pairs("100"))).unwrap_err(),
            Reject::NoSignature
        );
        // 错签名
        let mut pairs = notify_pairs("100");
        pairs.push(("signature".into(), "00".repeat(32)));
        assert_eq!(
            parse_notify(&cfg(), &NotifyRaw::Pairs(pairs)).unwrap_err(),
            Reject::BadSignature
        );
        // pid 不符(他人通道的签名密钥也算不过身份闸)
        let mut other_cfg = cfg();
        other_cfg.pid = "2000".into();
        let mut pairs = notify_pairs("100");
        let signature = sign_hmac(&gmpay_canonical(&pairs), SECRET);
        pairs.push(("signature".into(), signature));
        assert_eq!(
            parse_notify(&other_cfg, &NotifyRaw::Pairs(pairs)).unwrap_err(),
            Reject::BadSignature
        );
        // 非成功态
        let mut pairs = vec![
            ("pid".into(), "1000".into()),
            ("trade_id".into(), "t".into()),
            ("order_id".into(), "o".into()),
            ("amount".into(), "100".into()),
            ("status".into(), "1".into()),
        ];
        let signature = sign_hmac(&gmpay_canonical(&pairs), SECRET);
        pairs.push(("signature".into(), signature));
        assert_eq!(
            parse_notify(&cfg(), &NotifyRaw::Pairs(pairs)).unwrap_err(),
            Reject::NotSuccess
        );
    }

    /// SM-04(V-SM-04 金额轴纪律):CNY 通道出站金额 = **通道侧轴**
    /// (`provider_amount_micros`,含汇率),USD 入账轴永不直接出站。
    /// 旧形态取 `amount_micros` ⇒ CNY 单发 USD 数值且结算谓词必拒(P0 V-SM-16)。
    /// 测试宿主 = axum 仓内惯例(tests/common 同式),零新依赖。
    #[test]
    fn create_sends_provider_axis_amount_and_usd_axis_stays_equal() {
        use std::sync::Mutex;

        struct CapturedBody(Mutex<Option<String>>);

        async fn spawn_capture(body: std::sync::Arc<CapturedBody>) -> String {
            let app = axum::Router::new().route(
                "/payments/gmpay/v1/order/create-transaction",
                axum::routing::post(move |req: axum::extract::Request| {
                    let body = std::sync::Arc::clone(&body);
                    async move {
                        let payload = axum::body::to_bytes(req.into_body(), 1 << 20)
                            .await
                            .unwrap();
                        *body.0.lock().unwrap() =
                            Some(String::from_utf8_lossy(&payload).into_owned());
                        use axum::response::IntoResponse;
                        (
                            axum::http::StatusCode::OK,
                            axum::Json(serde_json::json!({
                                "status_code": 200,
                                "data": {
                                    "trade_id": "T1",
                                    "payment_url": "/pay/counter/T1"
                                }
                            })),
                        )
                            .into_response()
                    }
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            format!("http://{addr}")
        }

        // CNY 通道:入账 $10,汇率 7.2 ⇒ 通道侧 ¥72;出站 amount 必须是 72
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let captured = std::sync::Arc::new(CapturedBody(Mutex::new(None)));
            let base = spawn_capture(std::sync::Arc::clone(&captured)).await;
            let mut cny_cfg = cfg();
            cny_cfg.currency = "cny".into();
            cny_cfg.api_base_url = base;
            let order = CreateOrder {
                topup_no: "TR-AXIS-1",
                amount_micros: 10_000_000,
                provider_amount_micros: 72_000_000,
                name: Some("axis"),
                notify_url: "https://merchant.example/notify",
                return_url: Some("https://merchant.example/return"),
            };
            let checkout = create(
                &reqwest::Client::new(),
                &cny_cfg,
                &order,
                std::time::Duration::from_secs(5),
            )
            .await
            .unwrap();
            assert_eq!(checkout.provider_trade_no.as_deref(), Some("T1"));
            let body = captured.0.lock().unwrap().take().unwrap();
            assert!(
                body.contains("amount=72"),
                "CNY 出站金额必须是通道侧轴(¥72),实际 body: {body}"
            );
            assert!(!body.contains("amount=10"), "入账轴 $10 永不出站: {body}");
        });
        // USD 通道:两轴恒等(provider_amount == amount),出站值不变
        rt.block_on(async {
            let captured = std::sync::Arc::new(CapturedBody(Mutex::new(None)));
            let base = spawn_capture(std::sync::Arc::clone(&captured)).await;
            let mut usd_cfg = cfg();
            usd_cfg.api_base_url = base;
            let order = CreateOrder {
                topup_no: "TR-AXIS-2",
                amount_micros: 10_000_000,
                provider_amount_micros: 10_000_000,
                name: Some("axis"),
                notify_url: "https://merchant.example/notify",
                return_url: Some("https://merchant.example/return"),
            };
            create(
                &reqwest::Client::new(),
                &usd_cfg,
                &order,
                std::time::Duration::from_secs(5),
            )
            .await
            .unwrap();
            let body = captured.0.lock().unwrap().take().unwrap();
            assert!(body.contains("amount=10"), "USD 两轴相等,出站 $10: {body}");
        });
    }
}
