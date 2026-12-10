//! 营销条件驱动框架(WO-165 令②⑥⑩)。
//!
//! 本模块只定义**统一接口与注册表**：任务类型与门槛类型各自是驱动模块，
//! 经 `inventory` 编译期自注册；框架/API/页面不感知任何具体类型。
//!
//! 边界：
//! * 驱动是纯判定端口：只吃宿主构造的 [`FactSource`]，不持连接池/HTTP/缓存；
//! * 参数 schema 由驱动 `manifest()` 声明，前端按 schema 泛化渲染；
//! * 新增类型 = 新驱动模块 + `inventory::submit!` + 五语标签，不改宿主分派。

use std::collections::HashMap;

use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;

/// 字段输入形态(前端泛化渲染的闭集)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldInput {
    Text,
    Integer,
    Select,
    /// 多选集合:一个条件内携带数组参数(不展开成多条条件)。
    MultiSelect,
    Boolean,
}

/// 条件字段声明(一个任务/门槛驱动的参数面)。
#[derive(Debug, Clone, Serialize)]
pub struct FieldSpec {
    pub key: &'static str,
    /// 前端 i18n 键(驱动源码单源;门禁校验五语齐备)。
    pub label_key: &'static str,
    pub input: FieldInput,
    /// 选项来源(`providers` / `clients` / `instances` / `models`;静态枚举为 None)。
    pub options: Option<&'static str>,
    /// 静态枚举值(如 visibility 的 public/private)。
    pub values: Option<&'static [&'static str]>,
    pub required: bool,
    /// 数值轨字段(Select 的 id 型选项需转数字)。
    pub numeric: bool,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub default_int: Option<i64>,
    pub default_bool: Option<bool>,
}

impl FieldSpec {
    pub const fn new(key: &'static str, label_key: &'static str, input: FieldInput) -> Self {
        Self {
            key,
            label_key,
            input,
            options: None,
            values: None,
            required: true,
            numeric: false,
            min: None,
            max: None,
            default_int: None,
            default_bool: None,
        }
    }

    pub const fn options(mut self, source: &'static str) -> Self {
        self.options = Some(source);
        self
    }

    pub const fn values(mut self, values: &'static [&'static str]) -> Self {
        self.values = Some(values);
        self
    }

    pub const fn optional(mut self) -> Self {
        self.required = false;
        self
    }

    pub const fn numeric(mut self) -> Self {
        self.numeric = true;
        self
    }

    pub const fn min(mut self, value: i64) -> Self {
        self.min = Some(value);
        self
    }

    pub const fn default_int(mut self, value: i64) -> Self {
        self.default_int = Some(value);
        self
    }

    pub const fn default_bool(mut self, value: bool) -> Self {
        self.default_bool = Some(value);
        self
    }
}

/// 驱动清单(名称 + 参数 schema)。
#[derive(Debug, Clone, Serialize)]
pub struct DriverManifest {
    pub kind: &'static str,
    pub label_key: &'static str,
    pub fields: &'static [FieldSpec],
}

/// 一次条件判定的结果。
#[derive(Debug, Clone)]
pub struct ConditionProgress {
    pub current: i64,
    pub target: i64,
    /// false = 当前上下文无法判定(如页面视图不下发外部请求)。
    pub known: bool,
    pub evidence: Value,
}

impl ConditionProgress {
    pub fn flag(passed: bool, evidence: Value) -> Self {
        Self {
            current: i64::from(passed),
            target: 1,
            known: true,
            evidence,
        }
    }

    pub fn count(current: i64, target: i64, evidence: Value) -> Self {
        Self {
            current,
            target,
            known: true,
            evidence,
        }
    }

    pub fn unknown(target: i64, evidence: Value) -> Self {
        Self {
            current: 0,
            target,
            known: false,
            evidence,
        }
    }

    pub fn passed(&self) -> bool {
        self.known && self.target > 0 && self.current >= self.target
    }
}

/// 宿主事实查询结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactValue {
    Flag(bool),
    Count(i64),
    /// 当前上下文不查询(视图模式的外部事实;领取模式必须给实值)。
    Unknown,
}

/// 驱动判定错误(携带稳定错误码/HTTP 状态,宿主原样映射)。
#[derive(Debug, Clone, thiserror::Error)]
#[error("{code}: {message}")]
pub struct DriverError {
    pub code: &'static str,
    pub status: u16,
    pub message: String,
}

impl DriverError {
    pub fn new(code: &'static str, status: u16, message: impl Into<String>) -> Self {
        Self {
            code,
            status,
            message: message.into(),
        }
    }

    pub fn unavailable(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(code, 409, message)
    }
}

/// 宿主注入的事实面(实现住 API 组合层;驱动零连接池/HTTP 依赖)。
#[async_trait]
pub trait FactSource: Send + Sync {
    async fn fact(&self, key: &str, args: &Value) -> Result<FactValue, DriverError>;
}

/// 管理面配置期的实体存在性查询(选项来源闭集;驱动自带引用校验)。
#[async_trait]
pub trait CatalogSource: Send + Sync {
    /// `domain` ∈ `provider` / `client` / `instance` / `model`。
    async fn contains(&self, domain: &str, key: &str) -> Result<bool, DriverError>;
}

/// 条件驱动统一接口(任务与投放共用单一注册表)。
#[async_trait]
pub trait ConditionDriver: Send + Sync {
    fn manifest(&self) -> &'static DriverManifest;

    /// 解析并规范化落库参数;拒绝未知字段/非法值。
    fn parse(&self, params: &Value) -> Result<Value, String>;

    /// 管理面引用存在性校验(缺省 = 无外部引用)。
    async fn validate_refs(
        &self,
        _catalog: &dyn CatalogSource,
        _params: &Value,
    ) -> Result<(), DriverError> {
        Ok(())
    }

    /// 前端条件行附带的动作位(缺省 = 无;如需要绑定令牌回显)。
    fn ui_action(&self) -> Option<&'static str> {
        None
    }

    /// 判定一次条件(纯查询;副作用归宿主事务)。
    async fn evaluate(
        &self,
        facts: &dyn FactSource,
        user_id: &str,
        params: &Value,
    ) -> Result<ConditionProgress, DriverError>;
}

/// WO-166 令③:单一条件驱动注册表(任务/投放/门槛同吃;kind 全局唯一)。
pub struct ConditionDriverRegistration {
    pub driver: &'static dyn ConditionDriver,
}
inventory::collect!(ConditionDriverRegistration);

/// 事实键闭集(驱动与宿主共享的唯一字符串契约)。
pub mod facts {
    pub const PROVIDER_BOUND: &str = "provider_bound";
    pub const CLIENT_CALLED: &str = "client_called";
    pub const INVITEE_COUNT: &str = "invitee_count";
    pub const VERIFIED_INSTANCE: &str = "verified_instance";
    pub const TOKEN_USAGE: &str = "token_usage";
    pub const GITHUB_STAR: &str = "github_star";
    pub const CALLS_IN_WINDOW: &str = "calls_in_window";
    pub const EMAIL_BOUND: &str = "email_bound";
    pub const ACCOUNT_AGE_DAYS: &str = "account_age_days";
    pub const INVITED: &str = "invited";
}

fn sorted(mut drivers: Vec<&'static dyn ConditionDriver>) -> Vec<&'static dyn ConditionDriver> {
    drivers.sort_by_key(|d| d.manifest().kind);
    drivers
}

/// 全部条件驱动(按 kind 排序;inventory 每次收集,零共享可变态)。
pub fn condition_drivers() -> Vec<&'static dyn ConditionDriver> {
    sorted(
        inventory::iter::<ConditionDriverRegistration>()
            .map(|r| r.driver)
            .collect(),
    )
}

pub fn condition_driver(kind: &str) -> Option<&'static dyn ConditionDriver> {
    condition_drivers()
        .into_iter()
        .find(|d| d.manifest().kind == kind)
}

/// 注册表唯一性自检(单测/启动期可用;重复 kind = 红)。
pub fn duplicate_kinds(drivers: &[&'static dyn ConditionDriver]) -> Vec<&'static str> {
    let mut seen = HashMap::new();
    let mut dup = Vec::new();
    for d in drivers {
        let kind = d.manifest().kind;
        if seen.insert(kind, ()).is_some() {
            dup.push(kind);
        }
    }
    dup
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_registry_covers_ten_kinds_unique() {
        assert_eq!(condition_drivers().len(), 10, "条件驱动数");
        assert!(duplicate_kinds(&condition_drivers()).is_empty());
        for kind in [
            "provider_bound",
            "github_star",
            "client_call",
            "credential_verified",
            "token_usage",
            "invite_count",
            "email_bound",
            "account_age",
            "activity",
            "invited",
        ] {
            assert!(condition_driver(kind).is_some(), "缺条件驱动 {kind}");
        }
    }

    #[test]
    fn manifests_have_unique_field_keys_and_label_keys() {
        for d in condition_drivers() {
            let m = d.manifest();
            assert!(!m.label_key.is_empty());
            let mut keys = std::collections::HashSet::new();
            for f in m.fields {
                assert!(keys.insert(f.key), "{} 字段键重复 {}", m.kind, f.key);
                assert!(
                    f.label_key.starts_with("marketing."),
                    "{} 标签键须住 marketing.*",
                    m.kind
                );
            }
        }
    }
}
