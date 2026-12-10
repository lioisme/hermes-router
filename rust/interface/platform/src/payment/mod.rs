//! 支付协议端口与防腐层(BISMUTH_V1,任务书 §7.4)。
//!
//! 分层纪律:
//! * 本模块**零 SQL、零业务判定**(V188)—— 只做「协议方言 ⇄ 内部事实」的翻译;
//! * 协议字面量(epay/gmpay 的路径、参数名、签名算法)只住 `epay.rs`/`gmpay.rs`;
//! * 业务侧(commerce::topup / platform::payments)只消费 [`PaymentFact`],
//!   两方言产出的字段集逐字相等(AC-05);
//! * 出站 HTTP 复用装配层注入的 `reqwest::Client`(`AppState.http`,零第二份通道),
//!   超时经每请求 `RequestBuilder::timeout`(settings 注入,不重建 client)。
//!
//! 与任务书 §7.4 的两处施工修正(如实登记):
//! 1. 端口用枚举分派而非 trait 对象 —— 恰两实现,`dyn` 与 `async_trait` 都是纯开销;
//! 2. EPay `create` **零服务端往返**:经典易支付腿的应答是 302/HTML(非 JSON),
//!    无法可靠取回 trade_id ⇒ 采取「签名即创建」形态,把**完整签名的 submit.php URL**
//!    交给浏览器,PSP 在浏览器到访时才建单;`provider_trade_no` 在回调时才产生。
//!    GMPay 保持服务端创建(JSON 应答,trade_id 即取即存,对账腿可用)。

pub(crate) mod alipay;
pub(crate) mod epay;
pub(crate) mod gmpay;
pub(crate) mod wechat;

use subtle::ConstantTimeEq;

/// SAMARIUM_V1 D8(第六十次业主要求⑥):支付驱动注册表 —— wire 名 + 能力
/// 声明的编译期清单(新驱动 = 枚举加变体 + 此处登记一行,零迁移零底座改动;
/// `payment_providers.kind` CHECK 已随 2073 放开,合法性收口本表)。
pub struct PaymentDriverSpec {
    pub kind: &'static str,
    /// 主动查单腿(对账 sweep 消费;epay 类「签名即创建」方言 = false)
    pub has_query: bool,
    /// 建单是否必须先有 PSP 交易号(对账守卫归协议,V192)
    pub requires_provider_trade_no: bool,
    /// 建单腿形态(收银台载体呈现依据):服务端建单返回跳转/出码,或签名即创建
    pub server_side_create: bool,
}

/// 内置支付驱动注册表(首批四协议;声明序 = 展示序)。
pub const PAYMENT_DRIVER_REGISTRY: &[PaymentDriverSpec] = &[
    PaymentDriverSpec {
        kind: "epay",
        has_query: false,
        requires_provider_trade_no: false,
        server_side_create: false,
    },
    PaymentDriverSpec {
        kind: "gmpay",
        has_query: true,
        requires_provider_trade_no: true,
        server_side_create: true,
    },
    PaymentDriverSpec {
        kind: "wechat",
        has_query: true,
        requires_provider_trade_no: false,
        server_side_create: true,
    },
    PaymentDriverSpec {
        kind: "alipay",
        has_query: true,
        requires_provider_trade_no: false,
        server_side_create: false,
    },
];

/// 注册表查询(wire 名 → 声明条目)。
pub fn payment_driver_spec(kind: &str) -> Option<&'static PaymentDriverSpec> {
    PAYMENT_DRIVER_REGISTRY.iter().find(|s| s.kind == kind)
}

/// 协议方言(首批四驱动 = 注册表同集;DB CHECK 已放开,合法性收口注册表)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Epay,
    Gmpay,
    Wechat,
    Alipay,
}

impl Protocol {
    pub fn from_kind(kind: &str) -> Option<Self> {
        match kind {
            "epay" => Some(Self::Epay),
            "gmpay" => Some(Self::Gmpay),
            "wechat" => Some(Self::Wechat),
            "alipay" => Some(Self::Alipay),
            _ => None,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Epay => "epay",
            Self::Gmpay => "gmpay",
            Self::Wechat => "wechat",
            Self::Alipay => "alipay",
        }
    }

    /// 主动对账腿是否**必须**有 PSP 交易号(单源 = 注册表声明;V192)。
    pub fn requires_provider_trade_no(&self) -> bool {
        payment_driver_spec(self.kind()).is_some_and(|s| s.requires_provider_trade_no)
    }
}

/// 收银台载体 URL 守卫(V-SM-19 / SM-05):PSP 回包的 `payment_url` 落库前必过 ——
/// 上游同款 SSRF 面(url_guard.go:21-74):scheme 白名单 + 主机不得为
/// loopback/私网/link-local/未指定。非法 URL = 用户会被引导到攻击者(或内网)
/// 地址,宁建单失败如实报错,不落库。**校验在此处而非呈现层**:这是协议适配
/// 输出的形状契约(防腐层出口),与协议方言无关。
///
/// `guard_bypassed` = `payment_checkout_guard_bypassed` settings 读值:
/// 自建/内网部署 PSP(GMPay 实测就回 `http://192.0.2.10:8000/...`)可显式
/// 关守卫 —— 豁免是**显式管理员决定**且经四端对等 settings 键审计,不是按
/// 编译目标/测试特征静默放行。
pub(crate) fn validate_checkout_url(raw: &str, guard_bypassed: bool) -> Result<(), PayError> {
    if guard_bypassed {
        return Ok(());
    }
    let url = url::Url::parse(raw.trim()).map_err(|_| PayError::Shape("checkout_url_parse"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(PayError::Shape("checkout_url_scheme"));
    }
    let Some(host) = url.host_str() else {
        return Err(PayError::Shape("checkout_url_host"));
    };
    // url crate 对 IPv6 host 返回**带方括号**形态(`[::1]`),剥后才能 parse。
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = host.trim_end_matches('.');
    if host.eq_ignore_ascii_case("localhost") {
        return Err(PayError::Shape("checkout_url_loopback"));
    }
    // IP 字面量直接判;域名交 std 解析(解析失败/私网 = 拒)。
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        if !is_public_ip(ip) {
            return Err(PayError::Shape("checkout_url_private"));
        }
        return Ok(());
    }
    // 域名解析(同步阻塞仅测试面可容忍;生产调用点已在 tokio worker,标准库
    // getaddrinfo 有系统超时;禁为守卫引入 async DNS 依赖)。
    match std::net::ToSocketAddrs::to_socket_addrs(&(host, url.port().unwrap_or(80))) {
        Ok(addrs) => {
            let mut any = false;
            for a in addrs {
                any = true;
                if !is_public_ip(a.ip()) {
                    return Err(PayError::Shape("checkout_url_private"));
                }
            }
            if !any {
                return Err(PayError::Shape("checkout_url_resolve"));
            }
            Ok(())
        }
        Err(_) => Err(PayError::Shape("checkout_url_resolve")),
    }
}

/// 与上游 `isUnsafeIP` 同集:loopback/私网/未指定/link-local/组播/非全局单播皆拒。
fn is_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_unspecified()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.octets()[0] == 0)
        }
        std::net::IpAddr::V6(v6) => {
            !(v6.is_loopback()
                || v6.is_unspecified()
                // IPv4-mapped:取内嵌 v4 判(防 `::ffff:192.168.1.1` 绕过)
                || v6.to_ipv4_mapped().is_some_and(|v4| !is_public_v4(v4))
                // 唯一本地 fc00::/7
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                // link-local fe80::/10
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                // 组播 ff00::/8
                || v6.is_multicast())
        }
    }
}

fn is_public_v4(v4: std::net::Ipv4Addr) -> bool {
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_unspecified()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.octets()[0] == 0)
}

/// 适配器视角的通道配置(密文已由呈现层解密;本模块不碰库、不持密钥之外的状态)。
#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub pid: String,
    /// 协议规定的对称/验签密钥:epay+gmpay = 验签密钥,wechat = **APIv3 密钥**
    pub secret: String,
    pub api_base_url: String,
    /// 通道级结算币种(`usd`/`cny`;UNHEXTRIUM W5 起管理员可显式指定)
    pub currency: String,
    /// 通道级收款链/代币(两者同有同无;空 = PSP 自选/占位单)
    pub network: String,
    pub token: String,
    /// 非密文侧参数 JSON(形状归适配器:微信取 `{appid,serial_no,scene}`);
    /// 本层只保证「是合法 JSON」,不认识任何键名 ⇒ 新协议零改呈现层(V188 同规)
    pub params: serde_json::Value,
    /// 商户 RSA 私钥 PEM(微信 `apiclient_key`;空 = 未配置,适配器如实报配置错)
    pub private_key_pem: Option<String>,
}

/// 创建收款请求(金额 = 冻结报价的 micros;串化见 [`amount_string`])。
#[derive(Debug)]
pub struct CreateOrder<'a> {
    pub topup_no: &'a str,
    /// 入账轴(USD micros,永不在此改写)
    pub amount_micros: i64,
    /// 通道侧应收额(该通道币种的 micros;微信按分报价,EPay/GMPay 与 `amount_micros` 同值)
    pub provider_amount_micros: i64,
    pub name: Option<&'a str>,
    pub notify_url: &'a str,
    pub return_url: Option<&'a str>,
}

/// 收款载体形态(TELLUR_V1:微信 Native 出的是 `weixin://` 串,须渲成二维码而非跳转)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutKind {
    Redirect,
    QrCode,
}

impl CheckoutKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Redirect => "redirect",
            Self::QrCode => "qrcode",
        }
    }
}

/// 创建结果。`provider_trade_no`:GMPay = 响应 trade_id;EPay/微信 = None(创建期无号)。
#[derive(Debug)]
pub struct Checkout {
    pub payment_url: String,
    pub kind: CheckoutKind,
    pub provider_trade_no: Option<String>,
}

/// 归一后的回调事实(两方言唯一出口;字段集逐字相等 = AC-05)。
#[derive(Debug, PartialEq, Eq)]
pub struct PaymentFact {
    /// 我方商户单号(EPay `out_trade_no` / GMPay `order_id`)
    pub topup_no: String,
    /// PSP 交易号(EPay `trade_no` / GMPay `trade_id`)
    pub provider_trade_no: String,
    /// 申报金额(micros;结算谓词要求 == 冻结额,V183)
    pub captured_micros: i64,
}

/// 验签/解析拒绝(呈现层映射 `payment_notify_attempts.outcome` 闭集)。
#[derive(Debug, PartialEq, Eq)]
pub enum Reject {
    /// 缺签名字段
    NoSignature,
    /// 验签不过 / pid 不符(身份即验签的一部分)
    BadSignature,
    /// 关键字段缺失或非法
    BadParams,
    /// 签名有效但非成功态(EPay `trade_status` ≠ TRADE_SUCCESS / GMPay status ≠ 2)
    NotSuccess,
}

impl Reject {
    pub fn outcome(&self) -> &'static str {
        match self {
            Self::NoSignature | Self::BadSignature => "rejected_signature",
            Self::BadParams => "rejected_unknown",
            Self::NotSuccess => "rejected_state",
        }
    }
}

/// 出站错误(任务书 §7.4 三档,呈现层映射稳定码)。
/// `Shape` 载体档参与测试等值断言(SM-05)⇒ 派生 PartialEq;Transport 档含
/// reqwest::Error 亦无碍(reqwest::Error 无 PartialEq,但枚举 derive 只要求
/// 各变体字段 —— Transport 在测试断言里只用 matches!,derive 需全变体 ⇒ 改
/// 手工实现 PartialEq 只比 Shape/Rejected,Transport 恒不等)。
#[derive(Debug)]
pub enum PayError {
    Transport(reqwest::Error),
    /// PSP 业务码原样携带(GMPay 10001–10019;EPay 腿无 JSON 应答不产生此档)
    Rejected {
        code: i64,
        message: String,
    },
    /// 应答形状非预期(`payment_response_unrecognized`)
    Shape(&'static str),
    /// PSP 明确宣告终态失败(关单/支付失败):对账腿据此落 `failed`,
    /// 不再无限等待(WO-156 令①);迟到成功仍可经结算单点入账。
    Terminal(String),
    /// 能力诚实声明:该方言无此腿(EPay 无主动查询,V192)
    Unsupported,
}

/// 手工 PartialEq(Transport 含非等值 reqwest::Error):Shape/Rejected 逐值,
/// Unsupported 恒等,Transport 恒不等(仅 matches! 断言,等值语义无消费面)。
impl PartialEq for PayError {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Shape(a), Self::Shape(b)) => a == b,
            (
                Self::Rejected {
                    code: c1,
                    message: m1,
                },
                Self::Rejected {
                    code: c2,
                    message: m2,
                },
            ) => c1 == c2 && m1 == m2,
            (Self::Unsupported, Self::Unsupported) => true,
            (Self::Terminal(a), Self::Terminal(b)) => a == b,
            _ => false,
        }
    }
}

/// 查单入参(对账腿)。`expect_amount_micros` = 该行冻结的**通道侧应收额**:同步应答
/// 同样是「申报」,凡应答带金额就必须与之等值(V183 在出站腿的同一形态)。缺这道闸的
/// 后果 = 一次伪造/错配的查单响应凭空放款 —— 而 `settle_manual` 的等值判定是行内
/// 自洽的(它传的就是本行冻结额),所以唯一的外部约束就在这一层。
#[derive(Debug)]
pub struct QueryRef<'a> {
    pub topup_no: &'a str,
    pub provider_trade_no: Option<&'a str>,
    pub expect_amount_micros: i64,
}

/// 回调原始载体(同一路由 GET=query / POST=json|form,双形态并存是 V-005 的解)。
#[derive(Debug)]
pub enum NotifyRaw {
    Pairs(Vec<(String, String)>),
    Json(serde_json::Value),
}

/// 规范化参数串:非空值按「k=v」整体 ASCII 升序排序后 `&` 连接。
/// 上游对「k=v」**整串**排序(而非按键排序)—— 键含前缀关系的极端场景两者有别,
pub(crate) fn canonical(pairs: &[(String, String)]) -> String {
    let mut parts: Vec<String> = pairs
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    parts.sort();
    parts.join("&")
}

pub(crate) fn constant_time_eq_hex(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// 金额串化(出站):micros → 最短精确十进制,零浮点参与。
/// `100_000_000 → "100"`,`10_500_000 → "10.5"`,`10_000_001 → "10.000001"`。
pub(crate) fn amount_string(micros: i64) -> String {
    debug_assert!(micros > 0);
    let dollars = micros / 1_000_000;
    let frac = micros % 1_000_000;
    if frac == 0 {
        return dollars.to_string();
    }
    let frac6 = format!("{frac:06}");
    let frac6 = frac6.trim_end_matches('0');
    format!("{dollars}.{frac6}")
}

/// 金额解析(入站):十进制串 → micros,第 7 位小数四舍五入;非数字/负数 = None。
/// 通知侧 `money` 以 `%.4f` 出站(如 `"100.0000"`),**禁字符串比对**,一律归一到
/// micros 再与冻结额比整数(任务书 §5.4-2)。
pub(crate) fn parse_amount_micros(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (int_part, frac_part) = match raw.split_once('.') {
        Some((i, f)) => (i, f),
        None => (raw, ""),
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let dollars: i64 = int_part.parse().ok()?;
    let mut micros = dollars.checked_mul(1_000_000)?;
    let mut digits = frac_part.bytes();
    let mut scale = 100_000i64;
    let mut round_up = false;
    loop {
        let d = match digits.next() {
            None => break,
            Some(b) if b.is_ascii_digit() => (b - b'0') as i64,
            Some(_) => return None,
        };
        if scale > 0 {
            micros = micros.checked_add(d * scale)?;
            scale /= 10;
        } else {
            // 第 7 位起:≥5 进位(半进位;与 shared::money 同档)
            if d >= 5 {
                round_up = true;
            }
            if round_up {
                break;
            }
        }
    }
    if round_up {
        micros += 1;
    }
    Some(micros)
}

/// JSON 数值 → 参与签名的字符串(复刻 Go `FormatFloat('f',-1)` 的可观测行为:
/// 整数值无尾零;`100.0` → `"100"`)。
pub(crate) fn json_scalar_to_string(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(i.to_string())
            } else if n.as_f64().is_some_and(|f| f.is_finite()) {
                // Go `FormatFloat('f',-1)` 同形:Rust f64 Display 恒十进制最短
                // (100.0 ⇒ "100",0.01 ⇒ "0.01";serde_json 的 Ryu 会出 "100.0"
                // 破坏 PSP 签名归一形态)。gmpay notify JSON 金向量即此依赖。
                n.as_f64().map(|f| format!("{f}"))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// JSON 金额 → micros(`Number` 整数直乘,浮点走最短表示再解析)。
/// V-SM-18:浮点走 Go `FormatFloat('f',-1)` 同形的最短十进制(Display),
/// 禁手写科学计数形态;负数/非有限值 = None(资金额恒正)。
pub(crate) fn json_amount_to_micros(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i < 0 {
                    return None;
                }
                i.checked_mul(1_000_000)
            } else {
                let f = n.as_f64()?;
                if !f.is_finite() || f < 0.0 {
                    return None;
                }
                parse_amount_micros(&format!("{f}"))
            }
        }
        serde_json::Value::String(s) => parse_amount_micros(s),
        _ => None,
    }
}

/// 台账摘要:规范化串的 sha256(零密钥材料;签名值不入 digest —— 它由参数派生)。
/// 摘要原语走 `shared::crypto::sha256_hex` 单源(STACK_V1 S1.1:网关侧零第二份
/// SHA-256 实现),本函数只负责「取哪一段做摘要」。
pub(crate) fn digest_of(canonical: &str) -> String {
    hermes_core_primitives::crypto::sha256_hex(canonical.as_bytes())
}

/// 台账摘录:≤512B、签名值置 `***`(V195/C-6:密钥材料与签名不入日志与台账)。
pub(crate) fn redacted_excerpt(pairs: &[(String, String)]) -> String {
    let mut buf = String::new();
    for (k, v) in pairs {
        let shown = match k.as_str() {
            "sign" | "signature" | "sign_type" => "***",
            _ => v.as_str(),
        };
        if !buf.is_empty() {
            buf.push('&');
        }
        buf.push_str(k);
        buf.push('=');
        buf.push_str(shown);
        if buf.len() > 512 {
            break;
        }
    }
    buf.truncate(512);
    buf
}

impl Protocol {
    /// 创建收款单:GMPay = 服务端创建(JSON 应答);EPay = 签名即创建(零往返);
    /// 微信 = 服务端 Native 下单取 `code_url`(qrcode 载体);支付宝 = 签名即创建(跳转)。
    pub async fn create(
        &self,
        http: &reqwest::Client,
        cfg: &ProviderConfig,
        order: &CreateOrder<'_>,
        timeout: std::time::Duration,
    ) -> Result<Checkout, PayError> {
        match self {
            Self::Gmpay => gmpay::create(http, cfg, order, timeout).await,
            Self::Epay => epay::create_url(cfg, order),
            Self::Wechat => wechat::create(http, cfg, order, timeout).await,
            // 支付宝电脑网站支付与 EPay 同形态(签名即创建),但**有**查单腿 ⇒ 两码事
            Self::Alipay => alipay::page_pay_url(cfg, order),
        }
    }

    /// 主动查询(对账腿):`Ok(Some(号))` = 已付并带回 PSP 交易号;`Ok(None)` = 未付;
    /// `Err(Unsupported)` = 该方言无此腿(V192 诚实声明)。GMPay 以 `trade_id` 寻址,
    /// 微信/支付宝以**我方单号**寻址 ⇒ 建单期没有 PSP 号也能对账。
    pub async fn query_paid(
        &self,
        http: &reqwest::Client,
        cfg: &ProviderConfig,
        q: &QueryRef<'_>,
        timeout: std::time::Duration,
    ) -> Result<Option<String>, PayError> {
        match self {
            Self::Gmpay => {
                let Some(no) = q.provider_trade_no else {
                    return Err(PayError::Shape("gmpay query needs trade_id"));
                };
                gmpay::query_paid(http, cfg, no, timeout).await
            }
            Self::Epay => epay::query_paid(http, cfg, q.topup_no, timeout).await,
            Self::Wechat => wechat::query_paid(http, cfg, q, timeout).await,
            Self::Alipay => alipay::query_paid(http, cfg, q, timeout).await,
        }
    }

    /// 回调解析(纯函数,验签先于一切写库 —— V184 第一闸)。
    pub fn parse_notify(
        &self,
        cfg: &ProviderConfig,
        raw: &NotifyRaw,
    ) -> Result<(PaymentFact, String), Reject> {
        match self {
            Self::Gmpay => gmpay::parse_notify(cfg, raw),
            Self::Epay => epay::parse_notify(cfg, raw),
            Self::Wechat => wechat::parse_notify(cfg, raw),
            Self::Alipay => alipay::parse_notify(cfg, raw),
        }
    }

    /// 回执 ack 的成功判据(EPay/GMPay 判 `ok|success` 纯文本;微信判 JSON
    /// `code == SUCCESS`,且**非 2xx 才触发重投** ⇒ 失败臂不得伪装成功)。
    pub fn ack_success(&self) -> (&'static str, &'static str) {
        match self {
            Self::Wechat => (
                "application/json",
                "{\"code\":\"SUCCESS\",\"message\":\"成功\"}",
            ),
            _ => ("text/plain; charset=utf-8", "success"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SM-05(V-SM-19):收银台 URL 守卫 —— scheme 白名单 + 私网/loopback 拒 +
    /// IPv4-mapped v6 绕过拒 + 公网过。封闭性:公网断言一律用 IP 字面量
    /// (域名解析依赖环境 DNS,TEST-NET 203.0.113.10 属 documentation 段
    /// 会被正确拒,故公网正例用 1.1.1.1)。
    #[test]
    fn checkout_url_guard_rejects_private_and_allows_public() {
        // 豁免位:显式 bypass 直通(内网 PSP 部署形态;GMPay 实测即回私网)
        assert_eq!(
            validate_checkout_url("http://192.0.2.10:8000/pay/1", true),
            Ok(())
        );
        // 合法公网(IP 字面量,零 DNS 依赖)
        assert_eq!(
            validate_checkout_url("https://1.1.1.1/pay/1", false),
            Ok(())
        );
        assert_eq!(
            validate_checkout_url("http://8.8.8.8:8080/x", false),
            Ok(())
        );
        // 非法 scheme / 解析失败
        assert!(matches!(
            validate_checkout_url("ftp://pay.example.com", false),
            Err(PayError::Shape("checkout_url_scheme"))
        ));
        assert!(matches!(
            validate_checkout_url("not a url", false),
            Err(PayError::Shape("checkout_url_parse"))
        ));
        // IP 字面量:私网 / loopback / 未指定
        assert!(matches!(
            validate_checkout_url("http://192.0.2.10:8000/pay/1", false),
            Err(PayError::Shape("checkout_url_private"))
        ));
        assert!(matches!(
            validate_checkout_url("http://127.0.0.1:8000", false),
            Err(PayError::Shape("checkout_url_private"))
        ));
        assert!(matches!(
            validate_checkout_url("http://10.0.0.1", false),
            Err(PayError::Shape("checkout_url_private"))
        ));
        assert!(matches!(
            validate_checkout_url("http://0.0.0.0", false),
            Err(PayError::Shape("checkout_url_private"))
        ));
        // IPv4-mapped IPv6 绕过
        assert!(matches!(
            validate_checkout_url("http://[::ffff:192.0.2.10]/", false),
            Err(PayError::Shape("checkout_url_private"))
        ));
        // localhost 域名(不触发解析,字面拒)
        assert!(matches!(
            validate_checkout_url("http://localhost:8080/pay", false),
            Err(PayError::Shape("checkout_url_loopback"))
        ));
    }

    /// SM-05(V-SM-18):JSON 金额定点解析 —— Ryu 最短表示,禁科学计数形态;
    /// 整数直乘零浮点参与。
    #[test]
    fn json_amount_micros_parses_exact_and_rejects_exotic() {
        // 整数直乘
        assert_eq!(
            json_amount_to_micros(&serde_json::json!(100)),
            Some(100_000_000)
        );
        // 小数走字符串解析(Ryu 输出 "0.01")
        assert_eq!(
            json_amount_to_micros(&serde_json::json!(0.01)),
            Some(10_000)
        );
        // 字符串形态
        assert_eq!(
            json_amount_to_micros(&serde_json::json!("100.0000")),
            Some(100_000_000)
        );
        // 非数字 / 负数
        assert_eq!(json_amount_to_micros(&serde_json::json!(true)), None);
        assert_eq!(json_amount_to_micros(&serde_json::json!(-1)), None);
    }

    #[test]
    fn amount_string_is_shortest_exact_decimal() {
        assert_eq!(amount_string(100_000_000), "100");
        assert_eq!(amount_string(10_500_000), "10.5");
        assert_eq!(amount_string(10_000_001), "10.000001");
        assert_eq!(amount_string(10_000), "0.01");
    }

    #[test]
    fn amount_parse_round_trips_and_rejects_garbage() {
        // 上游出站形态:%.4f(任务书 §5.4-2)
        assert_eq!(parse_amount_micros("100.0000"), Some(100_000_000));
        assert_eq!(parse_amount_micros("100"), Some(100_000_000));
        assert_eq!(parse_amount_micros("0.01"), Some(10_000));
        assert_eq!(parse_amount_micros("0.0100004"), Some(10_000));
        assert_eq!(parse_amount_micros("0.0100005"), Some(10_001));
        assert_eq!(parse_amount_micros("14.29"), Some(14_290_000));
        assert_eq!(parse_amount_micros(""), None);
        assert_eq!(parse_amount_micros("-1"), None);
        assert_eq!(parse_amount_micros("abc"), None);
        assert_eq!(parse_amount_micros("1.2.3"), None);
        // 出站串化 ↔ 入站解析 round-trip
        for micros in [1i64, 10_000, 10_000_001, 100_000_000, 1_234_567_890_123] {
            assert_eq!(parse_amount_micros(&amount_string(micros)), Some(micros));
        }
    }

    #[test]
    fn canonical_skips_empty_and_sorts_whole_pair_strings() {
        let pairs = vec![
            ("b".to_string(), "2".to_string()),
            ("a".to_string(), String::new()),
            ("a1".to_string(), "0".to_string()),
            ("a".to_string(), "1".to_string()),
        ];
        // 整串排序:'1'(0x31) < '='(0x3D) ⇒ `a1=0` 在 `a=1` 前,与上游 sort.Strings 同构
        assert_eq!(canonical(&pairs), "a1=0&a=1&b=2");
    }

    #[test]
    fn digest_and_excerpt_leak_no_signature_material() {
        let pairs = vec![
            ("pid".to_string(), "1000".to_string()),
            ("sign".to_string(), "deadbeef".to_string()),
            ("signature".to_string(), "cafebabe".to_string()),
        ];
        let excerpt = redacted_excerpt(&pairs);
        assert!(!excerpt.contains("deadbeef"));
        assert!(!excerpt.contains("cafebabe"));
        assert!(excerpt.contains("***"));
        // 已知答案(非「长度对就算过」):摘要必须等于标准 SHA-256,
        // 否则台账的 digest 去重会随实现漂移而失去意义。
        assert_eq!(
            digest_of(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            digest_of("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

#[cfg(test)]
mod registry_tests {
    use super::*;

    /// SM-03(V-SM-03):支付驱动注册表 = 编译期闭集,首批四驱动;DB CHECK
    /// 已放开(2073),合法性收口本表 —— 新驱动 = 变体 + 登记一行。
    #[test]
    fn payment_registry_covers_builtin_four() {
        assert_eq!(PAYMENT_DRIVER_REGISTRY.len(), 4);
        for kind in ["epay", "gmpay", "wechat", "alipay"] {
            assert!(payment_driver_spec(kind).is_some(), "{kind} 必须在册");
        }
        assert!(payment_driver_spec("bogus").is_none());
    }

    /// requires_provider_trade_no 与注册表声明单源(Protocol 方法 = 表的投影)。
    #[test]
    fn trade_no_guard_is_registry_projected() {
        assert!(Protocol::from_kind("gmpay")
            .unwrap()
            .requires_provider_trade_no());
        assert!(!Protocol::from_kind("epay")
            .unwrap()
            .requires_provider_trade_no());
        assert!(!Protocol::from_kind("wechat")
            .unwrap()
            .requires_provider_trade_no());
        assert!(!Protocol::from_kind("alipay")
            .unwrap()
            .requires_provider_trade_no());
    }
}
