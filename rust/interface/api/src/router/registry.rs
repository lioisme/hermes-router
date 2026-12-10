// 供应商驱动注册表(BP 5.3;VENDOR_V1 D2 正名):仅供 ModelInvoker 使用,不对外暴露。
//
// 可见性即不变量:get 为 pub(crate),且仅 router::invoker 调用
// (宪法审计静态断言);其他 crate 无法取得注册表句柄,更无法绕过计费。

use hermes_core_drivers::{Driver, DriverCapabilities, DriverManifest};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default, Clone)]
pub struct DriverRegistry {
    /// 键 = (驱动名, 是否校验 TLS 证书)。WO-156 D8:同一驱动可有两份实例,
    /// 各自持有不同 client(证书校验开/关);缺关档 = 回落开档。
    drivers: Arc<HashMap<(String, bool), Arc<dyn Driver>>>,
}

impl DriverRegistry {
    /// 由装配层(bootstrap)构造全部编译驱动后注入(CHANNEL_V1 D2)。
    /// 测试/单档注入:同一实例同时服务「校验开/关」两键(零行为变化)。
    pub fn new(drivers: Vec<Arc<dyn Driver>>) -> Self {
        let mut map = HashMap::new();
        for d in drivers {
            let name = d.name().to_string();
            map.insert((name.clone(), true), d.clone());
            map.insert((name, false), d);
        }
        Self {
            drivers: Arc::new(map),
        }
    }

    /// WO-156 D8:装配层双档注入(`true` = 校验证书)。
    pub fn new_variants(drivers: Vec<(bool, Arc<dyn Driver>)>) -> Self {
        Self {
            drivers: Arc::new(
                drivers
                    .into_iter()
                    .map(|(verify, d)| ((d.name().to_string(), verify), d))
                    .collect(),
            ),
        }
    }

    /// 仅供 ModelInvoker 使用(BP 6.2)。RADON_V1 D4:按实例 `driver_name` 取驱动
    /// (`sole()`/`sole_manifest()` 已物理删除;22 家共存)。
    pub(crate) fn get(&self, name: &str) -> Option<Arc<dyn Driver>> {
        self.get_for(name, true)
    }

    /// 按实例证书校验位取驱动(缺关档回落开档)。
    pub(crate) fn get_for(&self, name: &str, tls_verify: bool) -> Option<Arc<dyn Driver>> {
        self.drivers
            .get(&(name.to_string(), tls_verify))
            .or_else(|| self.drivers.get(&(name.to_string(), true)))
            .cloned()
    }

    /// RADON_V1 D4:实例管理/凭据校验按名取驱动(不绕过 invoker 计费;
    /// 仅用于 validate/catalog/probe 三类只读能力调用)。
    pub fn driver_for(&self, name: &str) -> Option<Arc<dyn Driver>> {
        self.get(name)
    }

    /// WO-156 D8:实例态校验位取驱动(validate/catalog/probe 与调用同源)。
    pub fn driver_for_instance(&self, name: &str, tls_verify: bool) -> Option<Arc<dyn Driver>> {
        self.get_for(name, tls_verify)
    }

    /// 启动同步 / 管理端校验用:已注册厂商名(有序)。
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .drivers
            .keys()
            .filter(|(_, verify)| *verify)
            .map(|(name, _)| name.clone())
            .collect();
        v.sort();
        v
    }

    /// 厂商目录(VENDOR_V1 D3):DriverManifest 全量 + 能力声明,
    /// `GET /admin/vendors` 原样下发(前端据 form_schema 泛化渲染)。
    pub fn manifests(&self) -> Vec<(String, &'static DriverManifest, DriverCapabilities)> {
        let mut v: Vec<(String, &'static DriverManifest, DriverCapabilities)> = self
            .drivers
            .iter()
            .filter(|((_, verify), _)| *verify)
            .map(|((name, _), d)| (name.clone(), d.manifest(), d.capabilities()))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// HYDRARGYUM_V1 D4(第七十次业主令① / 审计 L-14):厂商的 `max_tokens`
    /// 协议收敛声明(声明 = 实现 = 可见;`None` = 零收敛的透明代理)。
    pub fn max_tokens_convergence(
        &self,
        name: &str,
    ) -> Option<hermes_core_drivers::MaxTokensConvergence> {
        self.get(name).and_then(|d| d.max_tokens_convergence())
    }

    /// HYDRARGYUM_V1 D4(L-15):厂商请求体硬上限声明(`None` = 无驱动级闸)。
    pub fn max_request_body_bytes(&self, name: &str) -> Option<u64> {
        self.get(name).and_then(|d| d.max_request_body_bytes())
    }

    /// 厂商 manifest 查询(VENDOR_V1 D4:vendor_config 校验数据源;
    /// 只读静态数据,不暴露驱动实例——C3 不变量不受影响)。
    pub fn manifest_of(&self, name: &str) -> Option<&'static DriverManifest> {
        self.get(name).map(|d| d.manifest())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.drivers.contains_key(&(name.to_string(), true))
    }
}
