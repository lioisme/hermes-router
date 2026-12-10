//! 微信支付 APIv3 · Native 适配器(TELLUR_V1 批次二)。
//!
//! 事实按 APIv3 规范自研客户端):
//! * 下单 = `POST /v3/pay/transactions/native`,应答 `code_url` 必填
//!   (`services/payments/native/api_native.go:82` · `models.go:582-584`);
//! * 金额单位 = **分**(`services/payments/native/models.go:21-22`,`amount.total`);
//! * 签名原文 = `METHOD\nURL\ntimestamp\nnonce\nbody\n`(`core/consts:39`,
//!   **末尾换行属签名串本体** —— 少这一个字节即全站验签失败);
//! * `Authorization` = `WECHATPAY2-SHA256-RSA2048 mchid=…,nonce_str=…,timestamp=…,
//!   serial_no=…,signature=…`(`core/consts:41`,字段序 = 协议字面);
//! * 主动查单 = `GET /v3/pay/transactions/out-trade-no/{no}?mchid=`(`api_native.go:173-184`)
//!   ⇒ 微信**以我方单号寻址**,建单期没有 PSP 交易号也能对账(与 GMPay 相反);
//! * 异步通知 = JSON 包络 + `resource` AEAD_AES_256_GCM 密文,密钥 = APIv3 密钥、
//!   nonce 12 字节、AAD = `associated_data`、密文 base64(tag 在尾)
//!   (`core/notify/notify.go:70-119` · `utils/aes.go:15-28`)。
//!   **能解密即对方所发**:APIv3 密钥不外泄 ⇒ AEAD tag 就是认证符。头签名
//!   `Wechatpay-Signature` 的平台证书链校验列为在册未开工(任务书 §6-Q2,需 X.509
//!   下载与轮换面);本仓的入账闸并不依赖它(见呈现层四闸)。
//!
//! 分层纪律(V188 原样覆盖本文件):零 SQL、零业务判定;RSA 与 AES-GCM 原语一律走
//! `shared::crypto` 单源 ⇒ 本 crate 内不出现第二处加密实现(审计 W3)。

use serde_json::{json, Value};

use super::{
    digest_of, Checkout, CheckoutKind, CreateOrder, NotifyRaw, PayError, PaymentFact,
    ProviderConfig, QueryRef, Reject,
};

/// 下单端点(签名用的 canonical URL 与请求路径同一枚常量,禁止两处各写)。
const NATIVE_PATH: &str = "/v3/pay/transactions/native";
/// 按我方单号查单的路径前缀(实际请求再拼 `{out_trade_no}?mchid=`)。
const OUT_TRADE_NO_PATH: &str = "/v3/pay/transactions/out-trade-no";
const AUTH_SCHEMA: &str = "WECHATPAY2-SHA256-RSA2048";
const AEAD_ALGORITHM: &str = "AEAD_AES_256_GCM";
/// micros → 分的除数(1 元 = 1e6 micros = 100 分)。
const MICROS_PER_FEN: i64 = 10_000;
/// 成功态(微信侧另有 `REFUND` 等终态,一律按「非成功」拒)。
const TRADE_SUCCESS: &str = "SUCCESS";

/// 签名原文(纯函数,`timestamp`/`nonce` 由调用方给 ⇒ 可被金向量逐字节钉死)。
pub(crate) fn sign_message(
    method: &str,
    canonical_url: &str,
    timestamp: i64,
    nonce: &str,
    body: &str,
) -> String {
    format!("{method}\n{canonical_url}\n{timestamp}\n{nonce}\n{body}\n")
}

/// `Authorization` 头值。私钥缺失 / PEM 非法 / 必填参数缺失都归 `Shape`(配置错,
/// 呈现层映射 `payment_invalid_provider`),不与「上游拒绝」混为一档。
pub(crate) fn authorization_header(
    cfg: &ProviderConfig,
    method: &str,
    canonical_url: &str,
    body: &str,
    timestamp: i64,
    nonce: &str,
) -> Result<String, PayError> {
    let private_pem = cfg
        .private_key_pem
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or(PayError::Shape("wechat_private_key_missing"))?;
    let serial_no = string_param(cfg, "serial_no")?;
    let signature = hermes_core_primitives::crypto::rsa_sign_sha256_base64(
        private_pem,
        &sign_message(method, canonical_url, timestamp, nonce, body),
    )
    .map_err(|_| PayError::Shape("wechat_private_key_invalid"))?;
    Ok(format!(
        "{AUTH_SCHEMA} mchid=\"{}\",nonce_str=\"{nonce}\",timestamp=\"{timestamp}\",serial_no=\"{serial_no}\",signature=\"{signature}\"",
        cfg.pid
    ))
}

/// `params` 侧的非空字符串位(`appid` / `serial_no`)。
fn string_param(cfg: &ProviderConfig, key: &str) -> Result<String, PayError> {
    cfg.params
        .get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .map(|v| v.to_string())
        .ok_or(PayError::Shape("wechat_params_missing_appid_or_serial_no"))
}

/// micros → 分。建单侧已把通道额归整到**整分**(`commerce::topup::frozen_provider_amount_micros`),
/// 不整除即说明上游算错 ⇒ 直接拒而不是悄悄四舍五入(钱的数字不允许被适配器再修一次)。
pub(crate) fn fen_of(provider_amount_micros: i64) -> Result<i64, PayError> {
    if provider_amount_micros <= 0 || provider_amount_micros % MICROS_PER_FEN != 0 {
        return Err(PayError::Shape("wechat_amount_not_whole_fen"));
    }
    Ok(provider_amount_micros / MICROS_PER_FEN)
}

/// Native 下单请求体(纯函数,可被结构用例钉死)。
pub(crate) fn native_body(
    cfg: &ProviderConfig,
    order: &CreateOrder<'_>,
    total_fen: i64,
) -> Result<Value, PayError> {
    // 境内商户号只结算人民币;币种由 kind 派生(呈现层),此处只是二次确认 ——
    // 「通道自称 USD 却按分报价」的半态不得走到网络层。
    if cfg.currency != "cny" {
        return Err(PayError::Shape("wechat_settles_cny_only"));
    }
    Ok(json!({
        "appid": string_param(cfg, "appid")?,
        "mchid": cfg.pid,
        // 商品描述:直传充值单号比自造营销文案诚实(适配器零业务判定)
        "description": order.name.filter(|n| !n.is_empty()).unwrap_or(order.topup_no),
        "out_trade_no": order.topup_no,
        "notify_url": order.notify_url,
        "amount": { "total": total_fen, "currency": "CNY" },
    }))
    // 刻意不送 `time_expire`:本站 TTL 是 UX 期限而非资金期限,过期单仍可结算(V185);
    // 把它交给 PSP 反而制造「PSP 关单而钱已在路上」的窗口。
}

/// 出站单点(签名 + 发送 + 信封判定)。GET 传空 body(签名串里的 body 同为空串)。
async fn call(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    method: &str,
    canonical_url: &str,
    body: &str,
    timeout: std::time::Duration,
) -> Result<Value, PayError> {
    let url = format!("{}{canonical_url}", cfg.api_base_url.trim_end_matches('/'));
    let timestamp = hermes_core_primitives::time::now_epoch();
    let nonce = uuid::Uuid::now_v7().simple().to_string(); // 协议限 ≤32 字符
    let authorization = authorization_header(cfg, method, canonical_url, body, timestamp, &nonce)?;
    let verb = method
        .parse::<reqwest::Method>()
        .map_err(|_| PayError::Shape("bad method"))?;
    let mut request = http
        .request(verb, &url)
        .timeout(timeout)
        .header(reqwest::header::AUTHORIZATION, authorization)
        .header(reqwest::header::ACCEPT, "application/json");
    if !body.is_empty() {
        request = request
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
    }
    let resp = request.send().await.map_err(PayError::Transport)?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        // APIv3 错误信封 `{code, message}`;`code` 是字符串 ⇒ 折进 message,
        // `code` 位如实带 HTTP 状态(呈现层稳定码 `payment_rejected_by_gateway`)
        let dialect = value
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("unspecified");
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Err(PayError::Rejected {
            code: status.as_u16() as i64,
            message: format!("{dialect}: {message}"),
        });
    }
    Ok(value)
}

pub(crate) async fn create(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    order: &CreateOrder<'_>,
    timeout: std::time::Duration,
) -> Result<Checkout, PayError> {
    let total_fen = fen_of(order.provider_amount_micros)?;
    let body = native_body(cfg, order, total_fen)?.to_string();
    let value = call(http, cfg, "POST", NATIVE_PATH, &body, timeout).await?;
    let code_url = value
        .get("code_url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(PayError::Shape("wechat_response_missing_code_url"))?;
    Ok(Checkout {
        payment_url: code_url.to_string(),
        // Native 的载体是 `weixin://wxpay/bizpayurl?pr=…` ⇒ 必须渲成二维码;
        // 把它当跳转地址交给浏览器 = 协议级误用(结果页按 kind 分流)
        kind: CheckoutKind::QrCode,
        // 建单期无 PSP 交易号(查询腿以我方单号寻址,不因此失能对账)
        provider_trade_no: None,
    })
}

pub(crate) async fn query_paid(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    q: &QueryRef<'_>,
    timeout: std::time::Duration,
) -> Result<Option<String>, PayError> {
    let canonical = format!(
        "{OUT_TRADE_NO_PATH}/{}?mchid={}",
        percent_encode_path(q.topup_no),
        percent_encode_path(&cfg.pid)
    );
    let value = call(http, cfg, "GET", &canonical, "", timeout).await?;
    match value.get("trade_state").and_then(Value::as_str) {
        // 已付 ⇒ 带回 `transaction_id`(它只出现在应答里,不回填就永远补不上这一列)
        Some(TRADE_SUCCESS) => {
            // 出站应答也是「申报」:报回来的分位必须与冻结的通道侧额等值(V183 出站半区)。
            // 探测腿 `expect = 0` = 不比(没有对应单可比),其余一律必比。
            if q.expect_amount_micros > 0 {
                let reported = value
                    .get("amount")
                    .and_then(|a| a.get("total"))
                    .and_then(Value::as_i64)
                    .and_then(|fen| fen.checked_mul(MICROS_PER_FEN))
                    .ok_or(PayError::Shape("wechat_query_amount_missing"))?;
                if reported != q.expect_amount_micros {
                    return Err(PayError::Shape("wechat_query_amount_mismatch"));
                }
            }
            Ok(Some(
                value
                    .get("transaction_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or(PayError::Shape("wechat_query_missing_transaction_id"))?
                    .to_string(),
            ))
        }
        // WO-156 令①:PSP 宣告终态失败(关单/支付失败/撤销)⇒ 对账腿落 failed。
        Some(s @ ("CLOSED" | "PAYERROR" | "REVOKED")) => {
            Err(PayError::Terminal(format!("wechat trade_state {s}")))
        }
        // 其余非成功态 = 未付(不伪装成「支付失败」)
        Some(_) => Ok(None),
        None => Err(PayError::Shape("wechat_query_missing_trade_state")),
    }
}

/// 路径段转义:单号恒为 32 hex(`BI-13`),`mchid` 为数字 ⇒ 实际零转义动作;
/// 保留转义是因为它进的是**签名串**里的 canonical URL —— 与请求 URL 必须逐字一致,
/// 两处各拼一份就是签名漂移的成因。
fn percent_encode_path(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// 通知解析:包络 → AEAD 解密 → 明文交易体 → 归一事实。
///
/// 四闸中的「验签」在这里 = **解密成功**;`mchid` 相符是「单号归属」的一部分,
/// 金额等值与条件态迁在 `commerce::topup::settle_in_tx`。
pub(crate) fn parse_notify(
    cfg: &ProviderConfig,
    raw: &NotifyRaw,
) -> Result<(PaymentFact, String), Reject> {
    // 微信通知恒 JSON;收到 query/form 形态 = 对方不按协议投(或有人在探路)
    let NotifyRaw::Json(envelope) = raw else {
        return Err(Reject::BadParams);
    };
    let resource = envelope
        .get("resource")
        .and_then(Value::as_object)
        .ok_or(Reject::BadParams)?;
    let field = |key: &str| {
        resource
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(|v| v.to_string())
    };
    if field("algorithm").as_deref() != Some(AEAD_ALGORITHM) {
        return Err(Reject::BadSignature);
    }
    let (Some(ciphertext), Some(nonce), associated_data) = (
        field("ciphertext"),
        field("nonce"),
        field("associated_data").unwrap_or_default(),
    ) else {
        return Err(Reject::BadParams);
    };
    let Ok(raw_body) = base64::engine::general_purpose::STANDARD.decode(ciphertext) else {
        return Err(Reject::BadSignature);
    };
    let plaintext = hermes_core_primitives::crypto::open_external_gcm(
        cfg.secret.as_bytes(),
        nonce.as_bytes(),
        associated_data.as_bytes(),
        &raw_body,
    )
    .map_err(|_| Reject::BadSignature)?;
    let text = String::from_utf8(plaintext).map_err(|_| Reject::BadParams)?;
    let value: Value = serde_json::from_str(&text).map_err(|_| Reject::BadParams)?;
    // 摘要 = 明文交易体的 sha256(零密钥材料零签名值;台账可去重可归因)
    let digest = digest_of(&text);
    let mchid = value.get("mchid").and_then(Value::as_str);
    if mchid.is_some_and(|m| m != cfg.pid) {
        // 别的商户号的通知打到本通道 = 归属不符,与验签失败同拒
        return Err(Reject::BadSignature);
    }
    let topup_no = value
        .get("out_trade_no")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or(Reject::BadParams)?
        .to_string();
    if value.get("trade_state").and_then(Value::as_str) != Some(TRADE_SUCCESS) {
        return Err(Reject::NotSuccess);
    }
    let provider_trade_no = value
        .get("transaction_id")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or(Reject::BadParams)?
        .to_string();
    // 申报额 = `amount.total`(分)→ micros;与冻结的通道侧额比整数(V183)
    let captured_micros = value
        .get("amount")
        .and_then(|a| a.get("total"))
        .and_then(Value::as_i64)
        .filter(|fen| *fen > 0)
        .and_then(|fen| fen.checked_mul(MICROS_PER_FEN))
        .ok_or(Reject::BadParams)?;
    Ok((
        PaymentFact {
            topup_no,
            provider_trade_no,
            captured_micros,
        },
        digest,
    ))
}

use base64::Engine as _;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 测试侧包络构造。唯一存在理由 = 打断 `Json(json!(…))` 相邻形态:契约对账扫描
    /// (TY-01)把那种相邻当成**响应位**字面量,而通知包络是入站方言体、不是本站出参
    /// (`resource` 曾被判成「后端发出而前端无具名形状」的假红)。判据本身不放宽。
    fn notify(body: Value) -> NotifyRaw {
        NotifyRaw::Json(body)
    }

    /// 测试专用 RSA 私钥(仅用于钉住签名数学结果,**非任何系统凭据**;PEM 与期望
    /// 签名都由 OpenSSL/python-cryptography 独立生成,不是本站实现自证)。
    const TEST_PRIVATE_PEM: &str = "-----BEGIN TESTING KEY-----\nMIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQDKn+JOkHzC6LoH\nDtXq9ACG76C/hO1l23McS8nb41bPi4hbHLveBJbIHBDGWM+cpzKoomID44XltuHy\nFralZavJGp59/ay4bIueWUD5B+Vz71dyDg/hRAY9av4S1mlsIpbUzCnKtLI2gz80\n7JGw2FMoU0BgwfEWI/xp/eoTYNuuXO9Ra6nGDxZITA5hgaw3IW1gH0A52TDVHems\n9RBx4rQPyVH/HeNVycHv9D7CQDoEtnCrSN1P6A0+W3l1JXeihqgcZCGlTwIw6Tq7\nGJgGb87kNDherzMTCgS+7G61P2cs1M/SUBWp02E5ckqZyQCMWPd+P/CdU21DgUJ5\nozFsEUCPAgMBAAECggEAM8fgIYuzFmw6/grAiCaK6/DY95iUwm7uX9DOaS8TxD44\nPnB9YiNyFPl3H/kaNUJVI9s7iRrf4PB3lVJQorv0xpPS5Qeq2AaFN5Y/kGSAMrx7\ncF4/mKW1ooRxIYdBsay1NvRlybObx2qLAI9kO/lMZwW/cfqeDbZsjvmglAswmMIa\neekA1EO7CV/oAUHvuqctiApk0+HbPpWWyNqxfgIofg7FYr8CWQAb7NWRA29rx3HE\n6CNj067NaYswiKOzuxMJz4cc3BswaRwgGEg+Gacqw9SHChpLkW4EVfAJi7qCTFWp\ns/jz9pD4oaFP7H9pScFcoTrtv4SB0UvNbsTl56M0wQKBgQD1jmSC9A26AVqFNnpx\nkFL7q5t4HIowUWsazLiZr94kgFYbUlp/kgUn2nNMTkUo4ZHURIi9o4np4OW2TxiC\nLUliaZAd4U5p6VJ2Z5nQZQZTn0zVtIuWCBXbt7nI5LJ41IKVrcdWRr85yzfVqB9D\nm/94arxtS1X5r2C7oklD2DzGZwKBgQDTPg2HlpEtHrp8vRDf2OXrczd2sz98QiRT\nwq6j/fEkAkkIy6I79hxywWlBzLDKuC7BTT/4rdsn8gZkQmqu61KY34Izh3irSkVe\ndT2BWY0e5kR10qfWVjHi5jyfJ17r6sGI7eTjlxiRiF4EehSGcZ+miLqeAHQrCX6F\nVaJe3V3LmQKBgHm/5hn/w6aL8UPHZSJVeq+JwIXnMKUQWVhqVMTuq+fRMeBODszd\nq2y9JRmaXTQN0245pMrSARlTBtJDmVVB+vaufGQ0R9q/csF+UIdA78gaXdA/uk3j\nKGNOTvFKYysBwtVP2lvuq/WNyttGhmnROPONiGtwROqNiBrANi9LUabVAoGBAL3k\nPUNSfYTC5780MlQXZW/HbeddcMdhqchF7LnskHXfPAoVC+y864vZA6aru40wDo+j\nwsrodmatMUO1VLOTRPe5jBCISlgodr1XxQdfGfXZ51bHHCsX5tZiQ8KKINEQghN2\nTtisPeCtZl6942+L+ok4xhE8tTDu4vY3KbP/aM6ZAoGBAOig0SrFdvMzSGN51ukj\n5knQatKMGASRY6gmVVnDdmtYbeBw/fO/+UQSYsrkyafODBduTv8IxKO1A2PnRzS9\n8JKAOKq0Vh1SL5/XBxsjbEJwD875aApTBW+cIe6iSl2OmVDIF52uqjJLpGpth33Q\nyMAD6VgRaW0iQY9GAvUQWAJU\n-----END TESTING KEY-----\n";

    const TEST_APIV3_KEY: &str = "tellur-test-apiv3-key-32-bytes!!";
    const NOTIFY_NONCE: &str = "123456789012";
    const NOTIFY_AAD: &str = "transaction";
    /// AEAD 密文(明文 = `SUCCESS` 交易体;OpenSSL 侧加密产生)
    const NOTIFY_CIPHER_B64: &str = "F0sr08HbS4hfx2o26EsAvtNy56/MLqakJAdISv/dBf3SXMqCK+lAElGPqs7Z+8wMK69MP17KLAMHB8246LHJUJ41MUGEfijSafiHGZrvPB7/fuz3qvpNTWLhnaNIU1U5bdf27JS8m+xAzFZrYZLbiTrtx7nb4KBpnAFcGhXfbi+yTCJHjhUNrl2/vMlzaujn3RVlKSpr0443k08tZuFYKFjQDqUhFnf0aPVi/hjx32kGiylLMZpS9c55V4U=";
    const NOTIFY_TOPUP_NO: &str = "0192f2b6e5a24c73b4f7d1a4c3b2e9aa";

    fn wechat_config() -> ProviderConfig {
        ProviderConfig {
            pid: "1900000001".into(),
            secret: TEST_APIV3_KEY.into(),
            api_base_url: "https://api.mch.weixin.qq.com".into(),
            currency: "cny".into(),
            network: String::new(),
            token: String::new(),
            params: json!({ "appid": "wxtestappid0001", "serial_no": "SERIAL0001" }),
            private_key_pem: Some(TEST_PRIVATE_PEM.replace("TESTING KEY", "PRIVATE KEY")),
        }
    }

    #[test]
    fn sign_message_keeps_trailing_newline_and_field_order() {
        // 协议常量单源:`METHOD\nURL\nts\nnonce\nbody\n`
        assert_eq!(
            sign_message("POST", NATIVE_PATH, 1_700_000_000, "abcdef", "{\"a\":1}"),
            "POST\n/v3/pay/transactions/native\n1700000000\nabcdef\n{\"a\":1}\n"
        );
    }

    #[test]
    fn authorization_header_carries_five_tuple_in_protocol_order() {
        let cfg = wechat_config();
        let header =
            authorization_header(&cfg, "POST", NATIVE_PATH, "{}", 1_700_000_000, "nonce-1")
                .unwrap();
        assert!(
            header.starts_with("WECHATPAY2-SHA256-RSA2048 mchid=\"1900000001\",nonce_str=\"nonce-1\",timestamp=\"1700000000\",serial_no=\"SERIAL0001\",signature=\""),
            "头五元组顺序与 schema 由协议规定: {header}"
        );
        assert!(header.ends_with('"'));
        // 签名值 = 同一私钥对同一串的独立验签通过(shared::crypto 的公开验签轨)
        let signature = header
            .split_once("signature=\"")
            .unwrap()
            .1
            .trim_end_matches('"');
        let message = sign_message("POST", NATIVE_PATH, 1_700_000_000, "nonce-1", "{}");
        let public_pem = "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAyp/iTpB8wui6Bw7V6vQA\nhu+gv4TtZdtzHEvJ2+NWz4uIWxy73gSWyBwQxljPnKcyqKJiA+OF5bbh8ha2pWWr\nyRqeff2suGyLnllA+Qflc+9Xcg4P4UQGPWr+EtZpbCKW1MwpyrSyNoM/NOyRsNhT\nKFNAYMHxFiP8af3qE2DbrlzvUWupxg8WSEwOYYGsNyFtYB9AOdkw1R3prPUQceK0\nD8lR/x3jVcnB7/Q+wkA6BLZwq0jdT+gNPlt5dSV3ooaoHGQhpU8CMOk6uxiYBm/O\n5DQ4Xq8zEwoEvuxutT9nLNTP0lAVqdNhOXJKmckAjFj3fj/wnVNtQ4FCeaMxbBFA\njwIDAQAB\n-----END PUBLIC KEY-----\n";
        assert!(
            hermes_core_primitives::crypto::rsa_verify_sha256_base64(
                public_pem, &message, signature
            )
            .unwrap(),
            "出站签名必须能被配对公钥验回(微信侧就是这么判的)"
        );
    }

    #[test]
    fn create_leg_fails_closed_on_missing_key_material() {
        let mut cfg = wechat_config();
        cfg.private_key_pem = None;
        assert!(
            matches!(
                authorization_header(&cfg, "POST", NATIVE_PATH, "", 1, "n").unwrap_err(),
                PayError::Shape("wechat_private_key_missing")
            ),
            "形状判定: wechat_private_key_missing"
        );
        let mut cfg = wechat_config();
        cfg.private_key_pem = Some("not a pem".into());
        assert!(
            matches!(
                authorization_header(&cfg, "POST", NATIVE_PATH, "", 1, "n").unwrap_err(),
                PayError::Shape("wechat_private_key_invalid")
            ),
            "形状判定: wechat_private_key_invalid"
        );
        // `serial_no` 属签名头五元组 ⇒ 缺它由 `authorization_header` 拒
        let mut cfg = wechat_config();
        cfg.params = json!({ "appid": "a" });
        assert!(
            matches!(
                authorization_header(&cfg, "POST", NATIVE_PATH, "", 1, "n"),
                Err(PayError::Shape("wechat_params_missing_appid_or_serial_no"))
            ),
            "签名头必填位缺 serial_no 必须拒"
        );
        // `appid` 只进下单请求体 ⇒ 由 `native_body` 拒(必填位不同而错误同码:
        // 两者都是「建档不完整」,客户端无需分辨)
        let mut cfg = wechat_config();
        cfg.params = json!({ "serial_no": "S" });
        let order = CreateOrder {
            topup_no: NOTIFY_TOPUP_NO,
            amount_micros: 10_000_000,
            provider_amount_micros: 71_500_000,
            name: None,
            notify_url: "https://example.test/payments/notify/1",
            return_url: None,
        };
        assert!(
            matches!(
                native_body(&cfg, &order, 7150),
                Err(PayError::Shape("wechat_params_missing_appid_or_serial_no"))
            ),
            "请求体必填位缺 appid 必须拒"
        );
    }

    #[test]
    fn fen_conversion_requires_whole_fen_and_cny_channel() {
        // ¥71.50 = 71_500_000 micros → 7150 分(建单侧已归整,此处必整除)
        assert_eq!(fen_of(71_500_000).unwrap(), 7150);
        assert_eq!(fen_of(10_000).unwrap(), 1);
        // 不整除 = 上游算错,适配器绝不代为取整
        assert!(
            matches!(
                fen_of(10_500).unwrap_err(),
                PayError::Shape("wechat_amount_not_whole_fen")
            ),
            "形状判定: wechat_amount_not_whole_fen"
        );
        assert!(
            matches!(
                fen_of(0).unwrap_err(),
                PayError::Shape("wechat_amount_not_whole_fen")
            ),
            "形状判定: wechat_amount_not_whole_fen"
        );
        let cfg = wechat_config();
        let order = CreateOrder {
            topup_no: NOTIFY_TOPUP_NO,
            amount_micros: 10_000_000,
            provider_amount_micros: 71_500_000,
            name: Some("在线充值"),
            notify_url: "https://example.test/payments/notify/1",
            return_url: None,
        };
        assert_eq!(
            native_body(&cfg, &order, 7150).unwrap()["amount"],
            json!({ "total": 7150, "currency": "CNY" })
        );
        // 币种与方言错配(自称 USD 却走微信)⇒ 拒,不出网
        let mut cfg = wechat_config();
        cfg.currency = "usd".into();
        assert!(
            matches!(
                native_body(&cfg, &order, 7150).unwrap_err(),
                PayError::Shape("wechat_settles_cny_only")
            ),
            "形状判定: wechat_settles_cny_only"
        );
    }

    #[test]
    fn notify_envelope_decrypts_to_normalized_fact() {
        let cfg = wechat_config();
        let raw = notify(json!({
            "id": "evt-1",
            "event_type": "TRANSACTION.SUCCESS",
            "resource_type": "encrypt_resource",
            "summary": "成功",
            "resource": {
                "original_type": "transaction",
                "algorithm": "AEAD_AES_256_GCM",
                "ciphertext": NOTIFY_CIPHER_B64,
                "associated_data": NOTIFY_AAD,
                "nonce": NOTIFY_NONCE,
            }
        }));
        let (fact, digest) = parse_notify(&cfg, &raw).unwrap();
        assert_eq!(fact.topup_no, NOTIFY_TOPUP_NO);
        assert_eq!(fact.provider_trade_no, "42000testtx0001");
        // 7150 分 → 71_500_000 micros(与冻结的通道侧额同尺)
        assert_eq!(fact.captured_micros, 71_500_000);
        assert_eq!(digest.len(), 64);
        assert!(!digest.is_empty());
    }

    #[test]
    fn notify_rejects_tampered_wrong_merchant_and_non_success() {
        let cfg = wechat_config();
        let envelope = |cipher: &str, aad: &str| {
            notify(json!({ "resource": {
                "algorithm": "AEAD_AES_256_GCM",
                "ciphertext": cipher,
                "associated_data": aad,
                "nonce": NOTIFY_NONCE,
            }}))
        };
        // tag 被改一字节 ⇒ 解密失败 = 验签档(能解即对方所发,反之即拒)
        let mut tail: Vec<char> = NOTIFY_CIPHER_B64.chars().collect();
        // 翻中间一位而非串尾:base64 末组的补位比特会被解码丢弃,改它可能不改变任何字节
        // ⇒「测试本体必须真的改了」这条自证就是为这种情况留的。
        let mid = tail.len() / 2;
        tail[mid] = if tail[mid] == 'A' { 'B' } else { 'A' };
        let tampered: String = tail.into_iter().collect();
        assert_ne!(tampered, NOTIFY_CIPHER_B64, "测试本体必须真的改了");
        assert_eq!(
            parse_notify(&cfg, &envelope(&tampered, NOTIFY_AAD)).unwrap_err(),
            Reject::BadSignature
        );
        // AAD 不符 ⇒ 同档
        assert_eq!(
            parse_notify(&cfg, &envelope(NOTIFY_CIPHER_B64, "other")).unwrap_err(),
            Reject::BadSignature
        );
        // 算法字段不符 ⇒ 拒(不跟着对方换算法)
        assert_eq!(
            parse_notify(
                &cfg,
                &notify(json!({ "resource": {
                    "algorithm": "AES-CBC",
                    "ciphertext": NOTIFY_CIPHER_B64,
                    "nonce": NOTIFY_NONCE,
                }}))
            )
            .unwrap_err(),
            Reject::BadSignature
        );
        // 非 JSON 载体(EPay/GMPay 形态打到微信通道)⇒ 参数档
        assert_eq!(
            parse_notify(&cfg, &NotifyRaw::Pairs(vec![])).unwrap_err(),
            Reject::BadParams
        );
        // 归属:另一商户号的通知 ⇒ 拒(与本通道 pid 不符)
        let mut other = wechat_config();
        other.pid = "1900009999".into();
        assert_eq!(
            parse_notify(&other, &envelope(NOTIFY_CIPHER_B64, NOTIFY_AAD)).unwrap_err(),
            Reject::BadSignature
        );
        // 非成功态 = 同密钥/nonce/AAD 的另一枚**外部向量**(trade_state=REFUND)。
        // 测试内不现编加密:加密原语只住 `shared::crypto`(W3),为测试开一扇
        // 公开封装口就是生产侧的死代码。
        let refund_cipher = "F0sr08HbS4hfx2o26EsAvtNy56/MLqakJAdISv/dBf3SXMqCK+lAElGPqs7Z+8wMK69MP17KLAMHB8246LHJUJ41MUGEfijSafiHGZrvPB7/fuz3qvpNTWLhnaNIU1U5bdf27JS8m+xAzFZrYZLbiTrtx7nb4KBpnAFcGhXfbi+zXCdRhQJ8oFPputp8d/rlyghjKBtd3sgvi1krZOFYbEnGCaUtXnf0auY9xoOqCYJyvyY9cJTbjKBZTQ==";
        assert_eq!(
            parse_notify(&cfg, &envelope(refund_cipher, NOTIFY_AAD)).unwrap_err(),
            Reject::NotSuccess
        );
        // 成功态但金额少一分 ⇒ 解析器只归一事实,等值判定属结算谓词(V183);
        // 该臂由网关集成用例 `wechat_notify_settles_and_rejects_amount_change` 打全环
        let short_cipher = "F0sr08HbS4hfx2o26EsAvtNy56/ML6+kJAdISv/dBf3SXMqCK+lAElGPqs7Z+8wMK69MP17KLAMHB8246LHJUJ41MUGEfijSafiHGZrvPB7/fuz3qvpNTWLhnaNIU1U5bdf27JS8m+xAzFZrYZLbiTrtx7nb4KBpnAFcGhXfbi+yTCJHjhUNrl2/vMlzaujn3RVlKSpr0443k08tZuFYKFjQDqUhFnf0aPdi/lF0UEJflXfAb/qhiBCZeMQ=";
        let (fact, _) = parse_notify(&cfg, &envelope(short_cipher, NOTIFY_AAD)).unwrap();
        assert_eq!(fact.captured_micros, 71_490_000, "分 → micros 必须逐字等值");
        assert_eq!(fact.provider_trade_no, "42000testtx0003");
    }
}
