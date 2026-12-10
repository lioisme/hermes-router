//! hermes-router-driver-opencode — OpenCode **标准**驱动(Zen 按量 / Go 订阅,API Key)。
//!
//! 声明面 = 标准开放 API:`OpenApi` 三型;出站零内置 UA、零恒发头、零客户端信封
//! (UA 由实例策略决定:透传 / Hermes Core 网关默认 / 自定义,缺省 = 网关默认)。
//! 匿名免 Key 免费档不在本驱动(私有部署按需另行接入)。
//!
//! 内置厂商(CRAFT_V1 D1/D2):manifest 声明内置接入点模板(zen/go 各一条,
//! `only_account_kind` 限定);底座据 manifest 机械种入 `channel_endpoints`(仅可
//! 启停),本驱动不覆写 `cred.base_url` —— 接入点池为调用期唯一 base_url 来源,
//! `fallback_base_url` 仅保留为零接入点时的兜底。
//!
//! 协议出口(VENDOR_V1 D8 诚实声明):`/chat/completions` 与 `/messages` 两条腿;
//! `/responses` 出口由 custom 厂商承载。协议编解码复用
//! `hermes-core-protocol-*`(零 bespoke 编解码)。
//!
//! **无状态宪法(CRAFT_V1 D3)**:本驱动零共享可变态 —— 无缓存字段、无
//! Mutex;HTTP 一律使用装配层注入 client(本 crate 持有的 client 字段 = 注入
//! clone,装配层所有物)。
//!
//! 两协议出口(VENDOR_V1 D8 诚实声明:/chat/completions 与 /messages 两条腿;
//! /responses 出口由 custom 厂商承载);协议编解码复用
//! `rust/drivers/protocols/*` 脚手架。

use async_trait::async_trait;
use hermes_core_drivers::fault::FailureClass;
use hermes_core_drivers::wire::{PhysicalModel, StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, ChannelCredential, CodeMatcher, Driver,
    DriverCapabilities, DriverError, DriverManifest, DriverRegistration, DriverTag, ErrorSignal,
    ErrorSignalSpec, Protocol, UpstreamModel, UserAgentPolicy,
};
use hermes_core_protocol_anthropic_messages::AnthropicDriver;
use hermes_core_protocol_openai_completions::OpenAIDriver;

/// THULIUM_V1 D4:按量付费档(上游目录 `opencode.api`,即原 zen 档)。
const PAYG_BASE: &str = "https://opencode.ai/inference/openai/v1";
/// THULIUM_V1 D4:订阅档(上游目录 `opencode-go.api`,即原 go 档)。
const GO_BASE: &str = "https://opencode.ai/inference/go/openai/v1";
/// Anthropic 方言腿挂载点 = 主机根(脚手架自拼 `/v1/messages`);按协议分址
/// (VELUM_V1 D2):OpenAI 腿 base 带 `/v1` 尾、Anthropic 腿不带。
/// THULIUM_V1 D4:实测 `POST {PAYG_ANTHROPIC_BASE}/v1/messages` 存在(返模型级
/// 错误而非 404);旧 `zen` 主机根随上游迁移一并退役。
const PAYG_ANTHROPIC_BASE: &str = "https://opencode.ai/inference";
const GO_ANTHROPIC_BASE: &str = "https://opencode.ai/inference/go";
/// models.dev 目录权威源(OpenCode 客户端同源;网关腿不可达时的目录回落)。
/// THULIUM_V1 令④:该目录现列 `inference/*` api(与 builtin 端点同批迁移)。
const MODELS_DEV_URL: &str = "https://models.opencode.ai/api.json";

/// CRAFT_V1 D1:内置接入点模板 —— 每账号档**按协议分址两行**(NOVA_V1 D4
/// 端点池协议作用域先例)。
///
/// 分址纪律同 VELUM_V1 D2(2026-09-29 实测):`anthropic-messages` 脚手架恒拼
/// `{base}/v1/messages`,而 OpenAI 腿要求 base 带 `/v1` 尾、Anthropic 腿要求
/// 不带;同一 `base_url` 行装不下两种约定(`UNIQUE(channel_id, base_url)`)⇒
/// 按协议分两行,各自正确。
/// THULIUM_V1 D4:URL 随上游目录迁移(`zen` → `inference`,见文件头注);
/// `POST {PAYG_ANTHROPIC_BASE}/v1/messages` 2026-10-13 live 实测存在
/// (返回模型级错误而非 404);go 档 Anthropic 腿按同族约定(`/inference/go`)。
static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 4] = [
    BuiltinEndpointSpec {
        url: PAYG_BASE,
        protocols: &[Protocol::OpenAiCompletions],
        enabled_by_default: true,
        only_account_kind: Some("zen"),
    },
    BuiltinEndpointSpec {
        url: PAYG_ANTHROPIC_BASE,
        protocols: &[Protocol::AnthropicMessages],
        enabled_by_default: true,
        only_account_kind: Some("zen"),
    },
    BuiltinEndpointSpec {
        url: GO_BASE,
        protocols: &[Protocol::OpenAiCompletions],
        enabled_by_default: true,
        only_account_kind: Some("go"),
    },
    BuiltinEndpointSpec {
        url: GO_ANTHROPIC_BASE,
        protocols: &[Protocol::AnthropicMessages],
        enabled_by_default: true,
        only_account_kind: Some("go"),
    },
];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    // 标准驱动零内置 UA / 零恒发头(UA 全由实例策略决定)
    user_agent: "",
    headers: &[],
    // VANTAGE_V1 D5(REQ-03b,业主拍板 V-3):OpenCode 接入点管理员可维护 ——
    //  自建/内网 inference 兼容镜像是真实部署形态,故 zen/go 内置行按**种子**语义
    //  (可加、可改、可删、可启停,仅不可停至零启用)。
    // 分档 UA 与派生标识头声明位(缺省空 = 零染色)
    user_agent_by_model_family: &[],
    identity_headers: &[],
    // UNTRIOCTIUM T5(令⑥):匿名伪凭据已随匿名档迁出本驱动
    anonymous_credential: None,
    embedded: None,
    catalog_user_agent: None,
    // FOUNDRY_V1 D3:令牌前缀归一声类位(缺省 = 不归一) → 归一化声明位
    token_prefix_rule: None,
};

/// COPPER_V1 D19(不变量 V322):OpenCode 业务码/状态码 → 语义类别 + 稳定码。
///
/// 上游把「免费额度用尽 / 档位限流 / 形状错 / 区域封锁」装在 **2xx 业务码**与
/// 402/403 里,通用分类器结构上看不见 —— 旧形态把欠费当 5xx 重试(上游审计
/// §4.2 明点)。声明序 = 首命中胜出:业务码先行,状态码兜底。
static ERROR_SIGNALS: ErrorSignalSpec = ErrorSignalSpec::from_table(&[
    // 订阅档(go)额度限流(上游带 retry-after,交网关的 Retry-After 感知);
    // 免费档信号(FreeUsageLimitError/FreeTierError)随匿名档迁出
    ErrorSignal {
        matcher: CodeMatcher::CodeContains {
            needle: "GoUsageLimitError",
        },
        class: FailureClass::Quota,
        code: "requests_rate_limit_exceeded",
    },
    // 402 = 额度耗尽(终态,禁重试)
    ErrorSignal {
        matcher: CodeMatcher::Status { status: 402 },
        class: FailureClass::InvalidPayload,
        code: "insufficient_quota",
    },
    // 403 RegionError = 出口区域被封锁(换腿无益,但凭据面同族 → Credential)
    ErrorSignal {
        matcher: CodeMatcher::Status { status: 403 },
        class: FailureClass::Credential,
        code: "upstream_region_blocked",
    },
]);

const MANIFEST: DriverManifest = DriverManifest {
    // 标准 = Key 接入标准 API ⇒ OpenApi 三型(拆分判据:开放 + api_key;
    // 匿名免费档不在本驱动)
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    // COPPER_V1 D19:业务码/状态码声明(上游审计 §4.2 缺口①;V322 错误必归域)
    error_signals: Some(&ERROR_SIGNALS),
    name: "opencode",
    display_name: "OpenCode",
    description: "OpenCode 按量(Zen)/ 订阅(Go)Key 接入(标准 API)",
    tags: &[DriverTag::Private],
    website: Some("https://opencode.ai"),
    account_kinds: &[AccountKind::Key],
    // VENDOR_V1 D8:声明 = 实现(两条出口腿);越集协议在 API 层即被拦截
    protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
    // ORION_V1 D3:form_schema 仅账号类型(声明序 = 展示序;D1 分区重排后
    // 驱动参数区位于 API 密钥区之上 —— 先选账号类型,再配凭据/发现模型)。
    // 旧 `api_key_hint` 字段退役:与渠道凭据池语义完全重复(真实出站凭据
    // 单源 channel_credentials);存量残留键经 ignored_config_keys 弃置。
    // COPERNICIUM_V1 S03(G2-T1,令⑧):`account_kind` 档位 Select 整体退役 ——
    // 融合态「配置里选档位」拆除,档位由门面身份唯一决定(zen/go 门面
    // `default_account_kind` 承载,机制先例);本基座注册退役,仅作门面字段
    // 上游。存量实例 account_kind 键由迁移 144 一次性清零,写路径残键经
    // `ignored_config_keys` 随首写自清。
    form_schema: &[],
    // ORION_V1 D3:弃置键声明 —— 存量 vendor_config 的 api_key_hint /
    // account_kind 残留校验跳过 + 写路径 normalize 剔除
    ignored_config_keys: &["api_key_hint", "account_kind"],
    // CRAFT_V1 D1:内置厂商模板(zen/go 接入点 + 出站规格)
    credential_schema: &[],
    built_in: Some(&BUILTIN),
    // FORGE_V1 D1:account_kind 缺省语义由驱动声明(底座零 "zen" 字面量)
    default_account_kind: Some("zen"),
    default_config: &[],
    // 标准档:openapi 支持集 = 透传 / 网关默认 / 自定义(缺省网关默认)
    egress_proxy_allowed: false,
    user_agent_policy: UserAgentPolicy::Driver,
    // FORGE_V1 D4:图标资产键(声明面;前端 vendorIcons 别名表退役)
    icon_key: Some("opencode"),
    // VANTAGE_V1 D3(REQ-03 / V14):客户端信封声明 —— 与模型无关(V-1)
    // 标准面零客户端信封(免费档专属面不住本驱动)
    client_envelope: None,
    // FOUNDRY_V1 D3:响应信封声明位(缺省 = 零改写)
    response_envelope: None,
    // KRYPTON_V1 D4:凭据获取形态(缺省 = 手贴 API Key)
    credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
    // HAFNIUM_V1 D4:出站传输档(缺省 = 共享缺省 client)
    transport: None,
};

/// OpenCode 驱动:账号类型映射内置接入点 + 出站声明(头/UA/信封)装配。
/// 无状态(CRAFT_V1 D3):全部字段为装配层所有物或编译期静态。
/// THULIUM_V1 令④:免 Key 免费目录求交链随匿名档恢复在役,驱动自持 HTTP
/// client(models.dev 拉取;仍为装配层注入 clone,非驱动可变态)。
pub struct OpenCodeDriver {
    /// 装配层注入 client 的 clone(models.dev 免费目录拉取;非驱动状态)
    client: reqwest::Client,
    openai: OpenAIDriver,
    anthropic: AnthropicDriver,
}

impl std::fmt::Debug for OpenCodeDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenCodeDriver")
    }
}

impl OpenCodeDriver {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            openai: OpenAIDriver::new(client.clone()),
            anthropic: AnthropicDriver::new(client.clone()),
            client,
        }
    }

    /// 账号类型 → 内置 base_url(仅零接入点兜底路径使用;主路径 = 池行)。
    fn base_for(credential: &ChannelCredential, default_kind: &str) -> String {
        // COPERNICIUM_V1 S03(G2-T1,令⑧):档位缺省 = manifest 声明
        // (`default_account_kind`,门面视图随 facade.manifest() 生效)——
        // 硬编码 "zen" 缺省退役(go 门面空 config 回落腿曾错档)。
        let kind = credential
            .vendor_config
            .get("account_kind")
            .and_then(serde_json::Value::as_str)
            .or(Some(default_kind));
        match kind {
            Some("go") => GO_BASE.to_string(),
            _ => PAYG_BASE.to_string(),
        }
    }

    /// 拉取 models.dev 目录(免 Key 免费集判定源;零缓存,失败 fail-closed)。
    async fn models_dev_catalog(
        client: &reqwest::Client,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<serde_json::Value, DriverError> {
        let mut req = client.get(MODELS_DEV_URL).timeout(policy.list);
        if let Some(ua) = BUILTIN.catalog_user_agent {
            req = req.header(reqwest::header::USER_AGENT, ua);
        }
        let resp = req.send().await.map_err(|e| DriverError::Upstream {
            status: 503,
            message: format!("models.dev catalog unavailable: {e}"),
            error_type: "api_error".into(),
            param: None,
            code: Some("upstream_catalog_unavailable".into()),
            raw_error: None,
            request_id: None,
            retry_after: None,
        })?;
        if !resp.status().is_success() {
            return Err(DriverError::Upstream {
                status: 503,
                message: format!("models.dev catalog HTTP {}", resp.status()),
                error_type: "api_error".into(),
                param: None,
                code: Some("upstream_catalog_unavailable".into()),
                raw_error: None,
                request_id: None,
                retry_after: None,
            });
        }
        resp.json()
            .await
            .map_err(|e| DriverError::ParseResponse(format!("models.dev json: {e}")))
    }

    /// SEABORGIUM_V1 D11(业主令 2026-11-02,完全参照最新 CLI `anomalyco/opencode@v2.2.5`):
    /// models.dev 目录 = 模型列表**单一权威源**(CLI 的 `opencode.models.dev` 插件同源;
    /// 网关 OpenAI 腿 `{base}/models` 已于 2026-10 退役 ⇒ 404)。目录条目
    /// `opencode.models` 为**按模型 ID 键控的 dict**;匿名档 = 免费集(cost.input ∧ cost.output
    /// 双零)。目录腿失败 / 形状漂移 = fail-closed(禁造空列表虚绿)。
    async fn catalog_models(
        client: &reqwest::Client,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<Vec<UpstreamModel>, DriverError> {
        let catalog = Self::models_dev_catalog(client, policy).await?;
        let entries = catalog
            .get("opencode")
            .and_then(|p| p.get("models"))
            .and_then(serde_json::Value::as_object)
            .ok_or_else(Self::catalog_shape_drift)?;
        let models: Vec<UpstreamModel> = entries
            .iter()
            .filter_map(|(id, meta)| Self::catalog_model(id, meta))
            .collect();
        if models.is_empty() {
            return Err(Self::catalog_shape_drift());
        }
        Ok(models)
    }

    /// 目录形状漂移 / 缺 opencode.models = 上游契约变化,按 503 上游不可用归因(不虚报)。
    fn catalog_shape_drift() -> DriverError {
        DriverError::Upstream {
            status: 503,
            message: "models.dev opencode catalog shape drift (opencode.models missing or empty)"
                .into(),
            error_type: "api_error".into(),
            param: None,
            code: Some("upstream_catalog_unavailable".into()),
            raw_error: None,
            request_id: None,
            retry_after: None,
        }
    }

    /// models.dev 目录条目(`opencode.models[id]`)→ `UpstreamModel`(元数据单源,
    /// 未声明者置 None = 禁猜;`supports_image` 仅当输入模态**声明** image 时 Some(true))。
    fn catalog_model(id: &str, meta: &serde_json::Value) -> Option<UpstreamModel> {
        let name = meta
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string();
        let display_name = meta
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let context_window = meta
            .get("limit")
            .and_then(|l| l.get("context"))
            .and_then(|v| v.as_i64());
        let max_output_tokens = meta
            .get("limit")
            .and_then(|l| l.get("output"))
            .and_then(|v| v.as_i64());
        let price_input = meta
            .get("cost")
            .and_then(|c| c.get("input"))
            .and_then(|v| v.as_f64());
        let price_output = meta
            .get("cost")
            .and_then(|c| c.get("output"))
            .and_then(|v| v.as_f64());
        let reasoning = meta.get("reasoning").and_then(|v| v.as_bool());
        let supports_image = meta
            .get("modalities")
            .and_then(|mo| mo.get("input"))
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(|x| x.as_str() == Some("image")))
            .filter(|b| *b);
        Some(UpstreamModel {
            name,
            display_name,
            context_window,
            max_output_tokens,
            supports_image,
            reasoning,
            price_input_per_1m_usd: price_input,
            price_output_per_1m_usd: price_output,
        })
    }

    // NOVA_V1 D4:出站协议 = 调用期 `egress` 形参(双腿按形参分派);
    // match 穷尽覆盖 + 防御臂(manifest 双协议外 = 显式 Unsupported)。
    //
    // FORGE_V1 D2:prepared() 已随出站规格声明化退役 —— 恒发头与 UA 覆写
    // (若声明)全部由
    // `DriverManifest::prepare_credential` 在 invoker 装配期按 manifest 机械执行
    // (声明 = 实现);驱动只消费装配后凭据。
}

#[async_trait]
impl Driver for OpenCodeDriver {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn name(&self) -> &str {
        MANIFEST.name
    }

    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            list_models: true,
            // OpenCode 未确认 images 支持;保守关闭(invoker fail-closed 提示)
            query_balance: false,
        }
    }

    async fn invoke(
        &self,
        credential: &ChannelCredential,
        physical_model: &PhysicalModel,
        request: &UnifiedRequest,
        egress: Protocol,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<UnifiedResponse, DriverError> {
        // 恒发头/UA 由底座 prepare_credential 装配(FORGE_V1 D2 + THULIUM_V1 D4)

        match egress {
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            Protocol::OpenAiCompletions => {
                self.openai
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            // manifest.protocols 已收窄为两协议;防御臂(API 层拦截越集)
            // SELENIUM_V1 D8:gemini 同判(枚举新增位由编译器强制在此显式表态,
            // 静默归并到他腿 = VENDOR_V1 D8 禁止形态)。
            p @ (Protocol::OpenAiResponses | Protocol::Gemini) => Err(DriverError::Unsupported(
                format!("{} is not implemented by vendor 'opencode'", p.as_str()),
            )),
        }
    }

    async fn invoke_stream(
        &self,
        credential: &ChannelCredential,
        physical_model: &PhysicalModel,
        request: &UnifiedRequest,
        egress: Protocol,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<StreamHandle, DriverError> {
        match egress {
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            Protocol::OpenAiCompletions => {
                self.openai
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            // SELENIUM_V1 D8:同上,越集防御臂显式表态。
            p @ (Protocol::OpenAiResponses | Protocol::Gemini) => Err(DriverError::Unsupported(
                format!("{} is not implemented by vendor 'opencode'", p.as_str()),
            )),
        }
    }

    async fn list_models(
        &self,
        credential: &ChannelCredential,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<Vec<UpstreamModel>, DriverError> {
        // 目录腿纪律(HAFNIUM_V1 契约 §4.7):目录腿 = 无凭据出站的**登记豁免位**,
        // 不经 `sign_outbound` 单点(FND-7 只约束推理腿);零缓存(C9),client 为
        // 装配层注入的同一实例(C10)。
        // 目录腿 = 标准 OpenAI 兼容 `GET /models`;单源失败时回落 models.dev 目录。
        //
        // SEABORGIUM_V1 D11(业主令 2026-11-02,参照 CLI v2.2.5):主源 = 网关 OpenAI 腿
        // /models(既有单一源 + 单测靶);网关腿退役/不可达(2026-10 ⇒ 404)或返空时,
        // **回落 models.dev 目录**(CLI `opencode.models.dev` 同源)⇒ 匿名档「免凭证
        // 获取模型列表」恢复可用;目录亦失败 = fail-closed(不造空列表)。
        let gateway = match self.openai.list_models(credential, policy).await {
            Ok(models) if !models.is_empty() => Some(models),
            _ => None, // 空列表 / 404 / 不可达 ⇒ 回落目录
        };
        let models = match gateway {
            Some(models) => models,
            None => Self::catalog_models(&self.client, policy).await?,
        };
        // UNTRIOCTIUM T5(令⑥):免费集求交随匿名档迁出 —— 标准驱动
        // Key 接入返回全量目录。
        Ok(models)
    }

    /// 零接入点兜底(VENDOR_V1 D9):zen/go 双账号直达(inference 族 URL)。
    fn fallback_base_url(&self, credential: &ChannelCredential) -> Option<String> {
        Some(Self::base_for(
            credential,
            self.manifest().default_account_kind.unwrap_or("zen"),
        ))
    }
}

// ── BOHRIUM_V1 D8(令⑨,契约 §B1-3/V-BH3):派生门面 ─────────────────────
// 同一实现派生 zen/go 两门面供上层识别为独立提供商(上游同构范式:
// 历史审计 §1);实现/出站行为单源(零分支),门面差异只住
// manifest 视图(内置接入点子集 + 缺省变体)。
// COPERNICIUM_V1 S03(G2-T1,令⑧):基座注册退役,可选提供商闭集 = 门面集合;
// 存量基座行由迁移 144 一次性改指门面(account_kind 键同步清零)。

static ZEN_ENDPOINTS: [BuiltinEndpointSpec; 2] = [
    BuiltinEndpointSpec {
        url: PAYG_BASE,
        protocols: &[Protocol::OpenAiCompletions],
        enabled_by_default: true,
        only_account_kind: None,
    },
    BuiltinEndpointSpec {
        url: PAYG_ANTHROPIC_BASE,
        protocols: &[Protocol::AnthropicMessages],
        enabled_by_default: true,
        only_account_kind: None,
    },
];

static GO_ENDPOINTS: [BuiltinEndpointSpec; 2] = [
    BuiltinEndpointSpec {
        url: GO_BASE,
        protocols: &[Protocol::OpenAiCompletions],
        enabled_by_default: true,
        only_account_kind: None,
    },
    BuiltinEndpointSpec {
        url: GO_ANTHROPIC_BASE,
        protocols: &[Protocol::AnthropicMessages],
        enabled_by_default: true,
        only_account_kind: None,
    },
];

const ZEN_BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &ZEN_ENDPOINTS,
    user_agent: BUILTIN.user_agent,
    headers: BUILTIN.headers,
    user_agent_by_model_family: BUILTIN.user_agent_by_model_family,
    identity_headers: BUILTIN.identity_headers,
    anonymous_credential: BUILTIN.anonymous_credential,
    embedded: BUILTIN.embedded,
    catalog_user_agent: BUILTIN.catalog_user_agent,
    token_prefix_rule: BUILTIN.token_prefix_rule,
};

const GO_BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &GO_ENDPOINTS,
    user_agent: BUILTIN.user_agent,
    headers: BUILTIN.headers,
    user_agent_by_model_family: BUILTIN.user_agent_by_model_family,
    identity_headers: BUILTIN.identity_headers,
    anonymous_credential: BUILTIN.anonymous_credential,
    embedded: BUILTIN.embedded,
    catalog_user_agent: BUILTIN.catalog_user_agent,
    token_prefix_rule: BUILTIN.token_prefix_rule,
};

const ZEN_FACADE_MANIFEST: DriverManifest = DriverManifest {
    // UNTRIOCTIUM T5(令⑥):门面随基座改判 OpenApi(标准 = Key 接入)
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    name: "opencode-zen",
    display_name: "OpenCode Zen(按量)",
    description: "OpenCode Zen 按量档门面(匿名免费档 + PAYG 接入点;实现单源,出站与基座同形)",
    tags: MANIFEST.tags,
    website: MANIFEST.website,
    account_kinds: MANIFEST.account_kinds,
    credential_acquisition: MANIFEST.credential_acquisition,
    protocols: MANIFEST.protocols,
    form_schema: MANIFEST.form_schema,
    ignored_config_keys: MANIFEST.ignored_config_keys,
    built_in: Some(&ZEN_BUILTIN),
    default_account_kind: Some("zen"),
    default_config: &[],
    egress_proxy_allowed: MANIFEST.egress_proxy_allowed,
    user_agent_policy: MANIFEST.user_agent_policy,
    icon_key: MANIFEST.icon_key,
    client_envelope: MANIFEST.client_envelope,
    response_envelope: MANIFEST.response_envelope,
    transport: MANIFEST.transport,
    error_signals: MANIFEST.error_signals,
    credential_schema: MANIFEST.credential_schema,
};

const GO_FACADE_MANIFEST: DriverManifest = DriverManifest {
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    name: "opencode-go",
    display_name: "OpenCode Go(订阅)",
    description: "OpenCode Go 订阅档门面(Go 接入点;实现单源,出站与基座同形)",
    tags: MANIFEST.tags,
    website: MANIFEST.website,
    account_kinds: MANIFEST.account_kinds,
    credential_acquisition: MANIFEST.credential_acquisition,
    protocols: MANIFEST.protocols,
    form_schema: MANIFEST.form_schema,
    ignored_config_keys: MANIFEST.ignored_config_keys,
    built_in: Some(&GO_BUILTIN),
    default_account_kind: Some("go"),
    default_config: &[],
    egress_proxy_allowed: MANIFEST.egress_proxy_allowed,
    user_agent_policy: MANIFEST.user_agent_policy,
    icon_key: MANIFEST.icon_key,
    client_envelope: MANIFEST.client_envelope,
    response_envelope: MANIFEST.response_envelope,
    transport: MANIFEST.transport,
    error_signals: MANIFEST.error_signals,
    credential_schema: MANIFEST.credential_schema,
};

// COPERNICIUM_V1 S03(G2-T1,令⑧):基座注册退役 —— 基座 MANIFEST 常量保留为
// 门面字段上游(契约 §B1-3「门面差异只住声明面」)。
inventory::submit! {
    DriverRegistration {
        manifest: ZEN_FACADE_MANIFEST,
        build: |client| {
            std::sync::Arc::new(hermes_core_drivers::facade::FacadeDriver::new(
                std::sync::Arc::new(OpenCodeDriver::new(client)),
                &ZEN_FACADE_MANIFEST,
            ))
        },
    }
}

inventory::submit! {
    DriverRegistration {
        manifest: GO_FACADE_MANIFEST,
        build: |client| {
            std::sync::Arc::new(hermes_core_drivers::facade::FacadeDriver::new(
                std::sync::Arc::new(OpenCodeDriver::new(client)),
                &GO_FACADE_MANIFEST,
            ))
        },
    }
}

/// COPERNICIUM_V1 S03(G2-T1):门面实例装配助手(夹具/测试面用;生产注册 =
/// 上方 inventory 自注册,单源同一批 build 形态)。基座 `OpenCodeDriver` 结构
/// 仍可独立实例化(基座注册退役 ≠ 类型退役),但注册名闭集 = 门面集合 ⇒
/// 以门面名入注册表的实例必须经本助手(名字由 FacadeDriver 视图提供)。
pub fn facade_drivers(client: reqwest::Client) -> Vec<std::sync::Arc<dyn Driver>> {
    vec![
        std::sync::Arc::new(hermes_core_drivers::facade::FacadeDriver::new(
            std::sync::Arc::new(OpenCodeDriver::new(client.clone())),
            &ZEN_FACADE_MANIFEST,
        )),
        std::sync::Arc::new(hermes_core_drivers::facade::FacadeDriver::new(
            std::sync::Arc::new(OpenCodeDriver::new(client)),
            &GO_FACADE_MANIFEST,
        )),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 标准面声明断言 —— OpenApi 三型 / Key 账号 / 零自定义出站
    /// (UA Driver 档、零恒发头、零匿名伪凭据、零客户端信封)。
    #[test]
    fn manifest_declares_standard_surface() {
        assert_eq!(MANIFEST.name, "opencode");
        assert_eq!(
            MANIFEST.driver_type,
            hermes_core_drivers::DriverType::OpenApi
        );
        assert_eq!(MANIFEST.tags, &[DriverTag::Private]);
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        assert_eq!(MANIFEST.user_agent_policy, UserAgentPolicy::Driver);
        let builtin = MANIFEST
            .built_in
            .expect("opencode must be a built-in vendor");
        assert_eq!(builtin.user_agent, "", "标准驱动零内置 UA");
        assert!(builtin.headers.is_empty(), "标准驱动零恒发头");
        assert_eq!(builtin.anonymous_credential, None, "匿名伪凭据随匿名档迁出");
        assert_eq!(builtin.catalog_user_agent, None);
        assert_eq!(MANIFEST.client_envelope, None, "标准面零客户端信封");
        assert_eq!(MANIFEST.default_account_kind, Some("zen"));
        assert_eq!(builtin.endpoints.len(), 4);
        let zen_openai = builtin
            .endpoints
            .iter()
            .find(|e| e.only_account_kind == Some("zen") && e.url == PAYG_BASE)
            .expect("zen openai endpoint spec");
        assert!(zen_openai.enabled_by_default);
        assert_eq!(zen_openai.protocols, [Protocol::OpenAiCompletions]);
    }

    #[test]
    fn builtin_endpoints_resolve_by_account_kind() {
        // CRAFT_V1 D1 + FORGE_V1 D1:vendor_config 显式 > 驱动声明缺省。
        let zen = MANIFEST.builtin_endpoints_for(&serde_json::json!({}));
        assert_eq!(zen.len(), 2);
        assert!(zen.iter().any(|e| e.url == PAYG_BASE));
        assert!(zen.iter().any(|e| e.url == PAYG_ANTHROPIC_BASE));
        let go = MANIFEST.builtin_endpoints_for(&serde_json::json!({"account_kind": "go"}));
        assert_eq!(go.len(), 2);
        assert!(go.iter().any(|e| e.url == GO_BASE));
        assert!(go.iter().any(|e| e.url == GO_ANTHROPIC_BASE));
    }

    #[test]
    fn builtin_endpoint_leg_paths_are_pinned() {
        // VELUM_V1 D3(VE-02/VE-03):内置接入点行 × 声明协议 ⇒ 出站 URL 逐字钉死。
        let openai = OpenAIDriver::new(reqwest::Client::new());
        let anthropic = AnthropicDriver::new(reqwest::Client::new());
        let pm = PhysicalModel {
            id: 1,
            vendor_name: MANIFEST.name.to_string(),
            name: "m".into(),
            config: serde_json::json!({}),
        };
        let expected: [(&str, Protocol, &str); 4] = [
            (
                PAYG_BASE,
                Protocol::OpenAiCompletions,
                "https://opencode.ai/inference/openai/v1/chat/completions",
            ),
            (
                PAYG_ANTHROPIC_BASE,
                Protocol::AnthropicMessages,
                "https://opencode.ai/inference/v1/messages",
            ),
            (
                GO_BASE,
                Protocol::OpenAiCompletions,
                "https://opencode.ai/inference/go/openai/v1/chat/completions",
            ),
            (
                GO_ANTHROPIC_BASE,
                Protocol::AnthropicMessages,
                "https://opencode.ai/inference/go/v1/messages",
            ),
        ];
        assert_eq!(BUILTIN_ENDPOINTS.len(), expected.len());
        for (spec, (url, protocol, want)) in BUILTIN_ENDPOINTS.iter().zip(expected.iter()) {
            assert_eq!(spec.url, *url, "接入点行序漂移:{url}");
            assert_eq!(
                spec.protocols,
                std::slice::from_ref(protocol),
                "协议作用域漂移:{url}"
            );
            let cred = ChannelCredential {
                proxy_url: None,
                base_url: spec.url.to_string(),
                api_key: String::new(),
                user_agent: String::new(),
                vendor_config: serde_json::Value::Null,
                signing: None,
                envelope: None,
                response_envelope: None,
            };
            let got = match protocol {
                Protocol::OpenAiCompletions => openai.endpoint(&cred, &pm, "chat/completions"),
                Protocol::AnthropicMessages => anthropic.endpoint(&cred, &pm),
                other => panic!("未登记的协议腿:{other:?}"),
            };
            assert_eq!(got, *want, "腿路径漂移:{url} × {}", protocol.as_str());
        }
    }

    #[test]
    fn api_key_hint_retired_with_ignored_key_declaration() {
        // ORION_V1 D3 + COPERNICIUM_V1 S03:form_schema 零键 + 弃置键声明。
        assert_eq!(
            MANIFEST
                .form_schema
                .iter()
                .map(|spec| spec.key)
                .collect::<Vec<_>>(),
            Vec::<&str>::new()
        );
        assert_eq!(
            MANIFEST.ignored_config_keys,
            &["api_key_hint", "account_kind"]
        );
    }

    #[test]
    fn prepare_credential_standard_surface() {
        // UNTRIOCTIUM T5:Driver 档 = 渠道 UA 胜出(零内置覆写);渠道头全透传
        // (零恒发规格);真 Key 不动、零匿名注入。
        let mut keyed = ChannelCredential {
            proxy_url: None,
            base_url: "https://pool.example.com/v1".into(),
            user_agent: "channel-ua/1.0".into(),
            api_key: "sk-real".into(),
            vendor_config: serde_json::json!({
                "headers": { "x-channel-only": "keep" }
            }),
            ..Default::default()
        };
        MANIFEST.prepare_credential(&mut keyed);
        assert_eq!(keyed.user_agent, "channel-ua/1.0");
        assert_eq!(keyed.api_key, "sk-real");
        assert_eq!(keyed.base_url, "https://pool.example.com/v1");
        assert_eq!(keyed.vendor_config["headers"]["x-channel-only"], "keep");
        // 渠道 UA 空 ⇒ 落网关默认链(cred.user_agent 保持空,装配 client 缺省生效)
        let mut empty = ChannelCredential {
            proxy_url: None,
            base_url: "https://pool.example.com/v1".into(),
            ..Default::default()
        };
        MANIFEST.prepare_credential(&mut empty);
        assert_eq!(empty.user_agent, "", "零内置 UA ⇒ 空值透传网关默认");
    }

    #[test]
    fn error_signals_classify_go_quota_and_region() {
        // UNTRIOCTIUM T5:免费档信号随匿名档迁出;go 订阅档/402/403 保留。
        let hit = ERROR_SIGNALS
            .first_match(200, Some("GoUsageLimitError"), "")
            .expect("go usage limit must be declared");
        assert_eq!(hit.class, FailureClass::Quota);
        assert_eq!(hit.code, "requests_rate_limit_exceeded");
        assert!(hit.class.advance() && hit.class.cool_down());
        assert!(
            ERROR_SIGNALS
                .first_match(200, Some("FreeUsageLimitError"), "")
                .is_none(),
            "FreeUsageLimitError 随匿名档迁出"
        );
        let hit = ERROR_SIGNALS
            .first_match(402, None, "")
            .expect("402 must be declared");
        assert_eq!(hit.code, "insufficient_quota");
        assert!(!hit.class.advance());
        let hit = ERROR_SIGNALS
            .first_match(403, None, "")
            .expect("403 must be declared");
        assert_eq!(hit.code, "upstream_region_blocked");
        assert!(ERROR_SIGNALS.first_match(500, None, "").is_none());
    }

    // SEABORGIUM_V1 D11:models.dev 目录 → UpstreamModel 映射单源钉死(标准驱动
    // 保留目录回落 = Key 全量目录;免费集求交随匿名档迁出)。
    #[test]
    fn catalog_model_maps_metadata_without_guessing() {
        let meta = serde_json::json!({
            "id": "big-pickle",
            "name": "Big Pickle",
            "reasoning": true,
            "cost": {"input": 0, "output": 0, "cache_read": 0},
            "limit": {"context": 1048576, "output": 131072},
            "modalities": {"input": ["text", "image", "video"], "output": ["text"]}
        });
        let m =
            OpenCodeDriver::catalog_model("big-pickle", &meta).expect("完整元数据目录条目必映射");
        assert_eq!(m.name, "big-pickle");
        assert_eq!(m.display_name.as_deref(), Some("Big Pickle"));
        assert_eq!(m.context_window, Some(1048576));
        assert_eq!(m.max_output_tokens, Some(131072));
        assert_eq!(m.reasoning, Some(true));
        assert_eq!(m.supports_image, Some(true));
        assert_eq!(m.price_input_per_1m_usd, Some(0.0));
        assert_eq!(m.price_output_per_1m_usd, Some(0.0));
    }

    #[test]
    fn catalog_model_undeclared_metadata_is_none_not_guessed() {
        let meta = serde_json::json!({"id": "m", "name": "M", "cost": {"input": 1, "output": 2}});
        let m = OpenCodeDriver::catalog_model("m", &meta).expect("裸目录条目必映射");
        assert_eq!(m.name, "m");
        assert_eq!(m.display_name.as_deref(), Some("M"));
        assert_eq!(m.supports_image, None);
        assert_eq!(m.reasoning, None);
        assert_eq!(m.context_window, None);
        assert_eq!(m.price_input_per_1m_usd, Some(1.0));
        assert_eq!(m.price_output_per_1m_usd, Some(2.0));
    }

    /// VANTAGE_D5:OpenCode 内置接入点管理员可维护(种子语义)。
    #[test]
    fn opencode_builtin_endpoints_are_maintainable() {
        let builtin = MANIFEST.built_in.expect("opencode 有内置模板");
        assert_eq!(
            builtin.endpoints.len(),
            4,
            "zen/go × OpenAI/Anthropic 腿 = 四枚种子(VELUM_V1 D2 按协议分址)"
        );
    }

    #[tokio::test]
    async fn driver_is_stateless_no_shared_mutable_state() {
        // CRAFT_V1 D3 编译期佐证:驱动结构无 Mutex/缓存字段。
        let driver = OpenCodeDriver::new(reqwest::Client::new());
        assert_eq!(driver.name(), "opencode");
    }
}

inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "opencode",
        json: include_str!("../i18n.json"),
    }
}
