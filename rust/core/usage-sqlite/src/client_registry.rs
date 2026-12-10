//! 客户端身份注册表(OPAL_V1 D11 建立;**RUBIDIUM_V1 D6 改判:白名单权威**)。
//!
//! **快照模型**:不可变快照(`RwLock<Arc<Snapshot>>`)= 有序规则表 + 名称投影表
//! (display_name / color)。写路径(端点族)改表后调 [`reload`] 热重建,读侧零锁
//! 等待 —— 同 OAuthRegistry / senders 范式;启动装载 + 管理写后即时生效
//! (D11 判据「改 display_name 后无需重启即见」)。
//!
//! **RUBIDIUM_V1 D6(第五十一次业主后令⑧,不变量 V365)**:分类**仅以
//! `client_whitelist` active 行为准**(DB `priority, id` 序)。内置 40 键由
//! `db_init` 启动幂等种入进表(restore 同律:缺名补名、不覆盖定制),管理员
//! 停用/删除内置键 = 该 UA 归 `other` —— 「客户端列表中没有的统一算其它」由
//! 构造保证。**内置兜底 ∪ 退役**(原 OPAL 形态 = DB active 行 ∪ 内置无条件兜底,
//! 管理员删键后统计仍按内置归类 = 业主令点名的缺口);空表/未命中 → `other`,
//! `unknown`(空 UA)→ other 并桶(spec.rs `GroupDim::Client` CASE 不变)。
//!
//! **哨兵不变**:空 UA → `unknown`(未上报不猜)、未命中 → `other`(不伪造),
//! 与 `shared::client` 静态面同律;分类为纯内存读。冷启动(未 reload)零规则
//! = 全部归 `other`(测试夹具与 migration 前窗口的诚实面)。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use hermes_core_ai_lexicon::client::{classify_with, Mode, Rule};
use parking_lot::RwLock;

/// 名称投影(管理面与排行榜共用同一份;color 可空 = 前端落 `deriveColorOf`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameInfo {
    pub display_name: String,
    pub color: Option<String>,
}

/// 不可变快照(整表重建替换,读侧零锁等待)。
#[derive(Debug, Default)]
struct Snapshot {
    /// 写路径分类:仅 active 行(停用行不得影响新调用)。
    rules: Vec<Rule>,
    /// 读路径归因:含停用行 —— 历史事实的 key 不因事后停用而改写。
    historical_rules: Vec<Rule>,
    names: HashMap<String, NameInfo>,
}

/// 全局注册表(进程内单例;`OnceLock` 首取即空快照)。
struct ClientRegistry {
    inner: RwLock<Arc<Snapshot>>,
}

static GLOBAL: OnceLock<ClientRegistry> = OnceLock::new();

/// 取全局实例(幂等;未 reload 前为零规则快照 ⇒ 未命中全归 `other`)。
fn install() -> &'static ClientRegistry {
    GLOBAL.get_or_init(|| ClientRegistry {
        inner: RwLock::new(Arc::new(Snapshot::default())),
    })
}

impl ClientRegistry {
    /// 热重建(启动钩子 + 管理写后;整表读 active 行,幂等)。返回 active 行数。
    ///
    /// RUBIDIUM_V1 D6:快照 = **仅 DB active 行**(停用行只占名投影、不产规则 ——
    /// 「停用必须生效」);零内置兜底。`builtin` 标记行与自定义行同律。
    pub async fn reload(&self, pool: &sqlx::SqlitePool) -> Result<usize, sqlx::Error> {
        let rows: Vec<DbRow> = sqlx::query_as(
            "SELECT name, display_name, ua_pattern, is_active, color \
             FROM client_whitelist ORDER BY priority, id",
        )
        .fetch_all(pool)
        .await?;
        let mut rules: Vec<Rule> = Vec::new();
        let mut historical_rules: Vec<Rule> = Vec::new();
        let mut names: HashMap<String, NameInfo> = HashMap::new();
        let mut active_count = 0usize;
        for r in &rows {
            let parsed = parse_pattern(&r.ua_pattern);
            if !r.is_active {
                // 停用行保留名投影(管理面仍可点名)且保留历史读路径规则,
                // 但不产写路径规则 —— 新调用归 other,历史归因不改写。
                if let Some(pairs) = parsed {
                    for (mode, needle) in pairs {
                        historical_rules.push(Rule {
                            mode,
                            needle,
                            key: r.name.clone(),
                        });
                    }
                }
                names.insert(
                    r.name.clone(),
                    NameInfo {
                        display_name: r.display_name.clone(),
                        color: r.color.clone(),
                    },
                );
                continue;
            }
            active_count += 1;
            names.insert(
                r.name.clone(),
                NameInfo {
                    display_name: r.display_name.clone(),
                    color: r.color.clone(),
                },
            );
            // ua_pattern = `contains:…` / `prefix:…`(锚定/包含,needle 可 `|`
            // 分隔多枚备选);写路径校验(`invalid_ua_pattern`),此处容错解析,
            // 坏行仅跳过规则(名投影保留)。
            if let Some(pairs) = parsed {
                for (mode, needle) in pairs {
                    let rule = Rule {
                        mode,
                        needle,
                        key: r.name.clone(),
                    };
                    historical_rules.push(rule.clone());
                    rules.push(rule);
                }
            }
        }
        *self.inner.write() = Arc::new(Snapshot {
            rules,
            historical_rules,
            names,
        });
        Ok(active_count)
    }
}

/// DB 行视图(`sqlx::FromRow`;SQL 列序与 INSERT_COLS 同构)。
#[derive(Debug, Clone, sqlx::FromRow)]
struct DbRow {
    name: String,
    display_name: String,
    ua_pattern: String,
    is_active: bool,
    color: Option<String>,
}

/// UA 原串 → 键字符串(**落账写路径唯一入口**;读全局快照)。
///
/// 空串 → "unknown";未命中 → "other"(哨兵契约与静态面同律,禁伪造)。
pub fn classify(ua: &str) -> String {
    let reg = install();
    let snap = reg.inner.read();
    classify_with(ua, &snap.rules)
}

/// 读路径归因:UA 原串 → 历史条目键(含停用行)。
///
/// 写路径用 [`classify`](仅 active,新调用停用即归 other);读路径必须用本函数,
/// 否则停用一条规则会把**历史**调用一起折入 other,违反「存量事实不可改写」。
pub fn classify_historical(ua: &str) -> String {
    let reg = install();
    let snap = reg.inner.read();
    classify_with(ua, &snap.historical_rules)
}

/// 键 → 名称投影(注册表有记 → Some;`other`/`unknown` 双哨兵与未登记键 → None,
/// 由前端回落 i18n —— D11 §5 契约)。
pub fn name_of(key: &str) -> Option<NameInfo> {
    let reg = install();
    let snap = reg.inner.read();
    snap.names.get(key).cloned()
}

/// 热重建入口(启动钩子与端点族共用)。
pub async fn reload(pool: &sqlx::SqlitePool) -> Result<usize, sqlx::Error> {
    install().reload(pool).await
}

/// `ua_pattern` 解析(`contains:…` / `prefix:…`;非法形态 → None)。
/// needle 归一小写 —— UA 匹配恒大小写不敏感(`classify_with` 对 UA 做
/// `to_ascii_lowercase`,needle 侧不同步归一 = 大写 needle 静默失配,
/// 同键两态(rust 注册表)失和,见 D11 j32 负控)。
///
/// **RUBIDIUM_V1 D6 扩展**:needle 可为 `|` 分隔的**多枚备选**
/// (`contains:claude-code|claude-cli|claude` = 任一命中即该键;`|` 空段非法)。
/// 存在理由 = DB 行单 pattern 契约 vs 内置多 needle 键(claude-code 三枚/
/// python 五枚等 12 键):启动种入把同键全部 needle 折叠进一行,语义与
/// 原内置规则表逐枚等价。
fn parse_pattern(p: &str) -> Option<Vec<(Mode, String)>> {
    let (mode, needle) = p.trim().split_once(':')?;
    let mode = mode.trim();
    if needle.trim().is_empty() {
        return None;
    }
    let needles: Option<Vec<String>> = needle
        .split('|')
        .map(|n| {
            let n = n.trim().to_ascii_lowercase();
            if n.is_empty() {
                None
            } else {
                Some(n)
            }
        })
        .collect();
    let needles = needles?;
    match mode {
        "contains" => Some(needles.into_iter().map(|n| (Mode::Contains, n)).collect()),
        "prefix" => Some(needles.into_iter().map(|n| (Mode::Prefix, n)).collect()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RUBIDIUM_V1 D6 负控:冷启动零规则面 —— 任何 UA(含内置 golden 键)未命中
    /// = `other`(空 UA = `unknown`)。原 OPAL「冷启动 = 纯内置面」语义随内置兜底
    /// 一起退役;生产路径由 db_init 启动种入保证表非空。
    #[test]
    fn cold_start_empty_snapshot_yields_other() {
        for ua in [
            "ZCode/1.4.2 (linux)",
            "claude-code/2.1.5",
            "Mozilla/5.0 Chrome/126",
            "MySecretAgent/9.9",
        ] {
            assert_eq!(classify(ua), "other", "冷启动零规则必须归 other: UA {ua:?}");
        }
        // 哨兵契约:空串/全空白 = unknown(未上报不猜)
        assert_eq!(classify(""), "unknown");
        assert_eq!(classify("   "), "unknown");
        assert!(name_of("zcode").is_none());
    }

    /// RUBIDIUM_V1 D6 主判据:**分类仅以 DB active 行为准**。纯内存模拟 reload 后
    /// 快照:DB 行(含 builtin 标记键)产规则;停用键与未种入键不命中 ⇒ other。
    #[test]
    fn snapshot_whitelist_authoritative() {
        // 模拟快照:两条 active 规则(其中 "claude-code" 模拟启动种入的内置行被
        // 管理员改写 needle)+ 一枚停用键(仅占名投影)。
        let reg = ClientRegistry {
            inner: RwLock::new(Arc::new(Snapshot::default())),
        };
        let rules = vec![
            Rule {
                mode: Mode::Contains,
                needle: "claude-agent".into(),
                key: "claude-code".into(),
            },
            Rule {
                mode: Mode::Contains,
                needle: "my-".into(),
                key: "myagent".into(),
            },
        ];
        let mut names = HashMap::new();
        names.insert(
            "claude-code".into(),
            NameInfo {
                display_name: "Claude (改)".into(),
                color: None,
            },
        );
        names.insert(
            "myagent".into(),
            NameInfo {
                display_name: "MyAgent".into(),
                color: Some("#123456".into()),
            },
        );
        names.insert(
            "jan".into(),
            NameInfo {
                display_name: "Jan".into(),
                color: None,
            },
        );
        let historical_rules = rules.clone();
        *reg.inner.write() = Arc::new(Snapshot {
            rules,
            historical_rules,
            names,
        });

        // active 行命中
        assert_eq!(reg_classify(&reg, "claude-agent/2.0"), "claude-code");
        assert_eq!(reg_classify(&reg, "my-agent/1.0"), "myagent");
        assert_eq!(
            reg_name_of(&reg, "myagent").unwrap().color.as_deref(),
            Some("#123456")
        );
        // 未种入/被删键不兜底 ⇒ other(V365 本体;原 OPAL 形态此处回 "jan")
        assert_eq!(reg_classify(&reg, "Jan/0.5.5"), "other");
        // 覆盖后的内置 needle 不再命中(管理收窄生效)
        assert_eq!(reg_classify(&reg, "claude/2.0"), "other");
        // 停用键仅占名投影(点名可见),规则侧不命中
        assert!(reg_name_of(&reg, "jan").is_some());
        assert_eq!(reg_name_of(&reg, "other"), None);
        assert_eq!(reg_name_of(&reg, "unknown"), None);
    }

    fn reg_classify(reg: &ClientRegistry, ua: &str) -> String {
        let snap = reg.inner.read();
        classify_with(ua, &snap.rules)
    }
    fn reg_classify_historical(reg: &ClientRegistry, ua: &str) -> String {
        let snap = reg.inner.read();
        classify_with(ua, &snap.historical_rules)
    }

    /// 停用行仍留在历史规则集:新调用归 other,存量归因保持原键。
    #[test]
    fn historical_rules_keep_inactive_attribution() {
        let reg = ClientRegistry {
            inner: RwLock::new(Arc::new(Snapshot::default())),
        };
        *reg.inner.write() = Arc::new(Snapshot {
            rules: vec![],
            historical_rules: vec![Rule {
                mode: Mode::Contains,
                needle: "j32agent".into(),
                key: "j32agent".into(),
            }],
            names: HashMap::new(),
        });
        assert_eq!(reg_classify(&reg, "J32Agent/1.0"), "other");
        assert_eq!(reg_classify_historical(&reg, "J32Agent/1.0"), "j32agent");
    }
    fn reg_name_of(reg: &ClientRegistry, key: &str) -> Option<NameInfo> {
        reg.inner.read().names.get(key).cloned()
    }

    /// parse_pattern 契约(写路径校验与快照解析同源;RUBIDIUM D6 多 needle)。
    #[test]
    fn pattern_parse_contract() {
        let pairs = parse_pattern("contains:claude-code").unwrap();
        assert_eq!(pairs, vec![(Mode::Contains, "claude-code".into())]);
        let pairs = parse_pattern("prefix:ai/").unwrap();
        assert_eq!(pairs, vec![(Mode::Prefix, "ai/".into())]);
        // 多枚备选(`|` 分隔;RUBIDIUM D6):全部展开、小写归一
        let pairs = parse_pattern("contains:claude-code|Claude-CLI|claude").unwrap();
        assert_eq!(
            pairs,
            vec![
                (Mode::Contains, "claude-code".into()),
                (Mode::Contains, "claude-cli".into()),
                (Mode::Contains, "claude".into()),
            ]
        );
        assert!(parse_pattern("contains:").is_none());
        assert!(parse_pattern(":foo").is_none());
        assert!(parse_pattern("regex:foo").is_none());
        assert!(parse_pattern("").is_none());
        // `|` 空段非法(禁静默吞段)
        assert!(parse_pattern("contains:a||b").is_none());
        assert!(parse_pattern("contains:a|").is_none());
        // needle 大小写不敏感归一(分类面 UA 恒转小写;大写 needle 不同步归一
        // = 静默失配,负控实录 D11 j32 首跑)。
        let pairs = parse_pattern("contains:J32Agent").unwrap();
        assert_eq!(pairs, vec![(Mode::Contains, "j32agent".into())]);
        let pairs = parse_pattern("prefix:MyAgent/").unwrap();
        assert_eq!(pairs, vec![(Mode::Prefix, "myagent/".into())]);
        // 归一后经 classify_with 全链命中(大小写混合 UA;多枚逐枚试)
        let rules: Vec<Rule> = parse_pattern("contains:J32Agent|other-agent")
            .unwrap()
            .into_iter()
            .map(|(mode, needle)| Rule {
                mode,
                needle,
                key: "j32agent".into(),
            })
            .collect();
        assert_eq!(classify_with("J32Agent/1.0", &rules), "j32agent");
        assert_eq!(classify_with("x-other-agent/2.0", &rules), "j32agent");
    }
}
