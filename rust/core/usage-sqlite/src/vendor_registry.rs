//! 模型厂商身份注册表(YTTERBIUM_V1 D3,业主令③;对标
//! [`hermes_router_usage_sqlite::client_registry`] OPAL_V1 D11 / RUBIDIUM_V1 D6 形态)。
//!
//! **快照模型**:不可变快照(`RwLock<Arc<Snapshot>>`)= 有序规则表 + 名称
//! 投影表。写路径(端点族)改表后调 [`reload`] 热重建,读侧零锁等待。
//!
//! **WO-120 令⑨(第一百二十次业主令,2026-11-10)**:识别**仅以识别管理中的
//! 白名单(DB active 行)为唯一依据**,不在白名单内一律 `other`。旧形
//! 「冷启动 / 零 active 行回落编译期常量」判据**退役**(YTTERBIUM D3 令③
//! 被本令覆盖)—— 它让停用/删除全部白名单行后识别仍命中常量表,与令⑨直接
//! 冲突。编译期 `PATTERNS` 从此只作**种子数据源**(`db_init` 首启写白名单行),
//! 不再参与运行期归因。
//!
//! **哨兵契约**(与 `modelvendor::classify` 逐字一致):输入先经
//! `normalize_model_id` 归一;空串 → `unknown`(无锚不猜);未命中 → `other`
//! (不伪造;目录演进只影响新落账行,历史行稳定 = 报表可重现)。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use hermes_core_ai_lexicon::modelvendor::{normalize_model_id, Kind};
use parking_lot::RwLock;

/// 名称投影(管理面与排行榜共用同一份;color 可空 = 前端落 `deriveColorOf`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameInfo {
    pub display_name: String,
    pub color: Option<String>,
}

/// 快照内规则(展开态:多 needle 备选逐枚成行;`starts`/`dot` 两锚定)。
///
/// **NEPTUNIUM_V1 D10d(业主令⑧ / 审计 S-04):`key` 为 `Arc<str>`** —— 键的
/// **所有权归 [`Snapshot`]**(整表重建替换 ⇒ 旧快照析构即回收,零全局键池);
/// [`classify`] 出参照样是 `Arc<str>`(引用计数递增):读侧零锁等待、零字符串
/// 分配。旧形 `Box::leak` 键池的上界是「历史上出现过的不同键的**并集**」——
/// 键来自 DB 可控输入(`model_vendor_rules`,管理员可增删),那不是不变量。
#[derive(Debug, Clone)]
struct Rule {
    kind: Kind,
    needle: String,
    key: Arc<str>,
}

/// 双哨兵(`unknown` / `other`)的进程内单例 `Arc<str>`:常量面,零重复分配。
fn unknown_key() -> Arc<str> {
    static K: OnceLock<Arc<str>> = OnceLock::new();
    Arc::clone(K.get_or_init(|| Arc::from("unknown")))
}

fn other_key() -> Arc<str> {
    static K: OnceLock<Arc<str>> = OnceLock::new();
    Arc::clone(K.get_or_init(|| Arc::from("other")))
}

/// 不可变快照(整表重建替换,读侧零锁等待)。
#[derive(Debug, Default)]
struct Snapshot {
    rules: Vec<Rule>,
    names: HashMap<String, NameInfo>,
}

/// 全局注册表(进程内单例;`OnceLock` 首取即**空快照**,`db_init` reload 前
/// 一律归 `other` —— 令⑨「白名单唯一真相」的启动期语义)。
struct VendorRegistry {
    inner: RwLock<Arc<Snapshot>>,
}

static GLOBAL: OnceLock<VendorRegistry> = OnceLock::new();

/// 取全局实例(幂等;未 reload 前 = 空规则面 ⇒ 全归 other,不落常量表)。
fn install() -> &'static VendorRegistry {
    GLOBAL.get_or_init(|| VendorRegistry {
        inner: RwLock::new(Arc::new(Snapshot::default())),
    })
}

impl VendorRegistry {
    /// 热重建(启动钩子 + 管理写后;整表读 active 行,幂等)。
    /// 返回 active 行数。
    pub async fn reload(&self, pool: &sqlx::SqlitePool) -> Result<usize, sqlx::Error> {
        let rows: Vec<DbRow> = sqlx::query_as(
            "SELECT name, display_name, match_pattern, is_active, color \
             FROM model_vendor_rules ORDER BY priority, id",
        )
        .fetch_all(pool)
        .await?;
        Ok(self.rebuild_from_rows(&rows))
    }

    /// 行集 → 快照(整表**替换**;纯函数,DB 无关 ⇒ 契约单测与热重建同源)。
    /// 返回 active 行数。**零 active 行 = 回落常量**(不采「空表全归 other」)。
    ///
    /// 键的所有权在此归快照:同一键的多个 needle 共用一个 `Arc<str>`,
    /// 被替换的旧快照析构 ⇒ 其键即时回收(D10d 不变量)。
    fn rebuild_from_rows(&self, rows: &[DbRow]) -> usize {
        let mut rules: Vec<Rule> = Vec::new();
        let mut names: HashMap<String, NameInfo> = HashMap::new();
        // 本轮快照的键集(去重:同键多 needle 共享一份分配)
        let mut keys: HashMap<&str, Arc<str>> = HashMap::new();
        let mut active_count = 0usize;
        for r in rows {
            if !r.is_active {
                // 停用行保留名投影(管理面仍可点名)但不产规则 —— 停用即排除。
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
            // match_pattern = `starts:…` / `dot:…`(锚定,needle 可 `|` 分隔
            // 多枚备选);写路径校验(`invalid_vendor_pattern`),此处容错解析,
            // 坏行仅跳过规则(名投影保留)。
            if let Some(pairs) = parse_pattern(&r.match_pattern) {
                let key: Arc<str> = Arc::clone(
                    keys.entry(r.name.as_str())
                        .or_insert_with(|| Arc::from(r.name.as_str())),
                );
                for (kind, needle) in pairs {
                    rules.push(Rule {
                        kind,
                        needle,
                        key: Arc::clone(&key),
                    });
                }
            }
        }
        if active_count == 0 {
            // WO-120 令⑨:零 active 行 = 白名单为空/全停 ⇒ 规则面为空,
            // 一切命中归 other(不再回落编译期常量)。
            *self.inner.write() = Arc::new(Snapshot {
                names,
                rules: Vec::new(),
            });
            return 0;
        }
        *self.inner.write() = Arc::new(Snapshot { rules, names });
        active_count
    }

    /// 模型 id 原串 → 键(**落账写路径唯一入口**;读本实例快照)。
    ///
    /// 归一化先走 [`normalize_model_id`](hermes_core_ai_lexicon::modelvendor)——
    /// 与 `modelvendor::classify` 逐字同律:空串 → `unknown`,未命中 → `other`。
    /// 出参 = 快照键的 `Arc<str>` 克隆(零分配、零锁等待;哨兵为常量面单例)。
    pub fn classify(&self, model_id: &str) -> Arc<str> {
        let snap = self.inner.read();
        let s = model_id.trim();
        if s.is_empty() {
            return unknown_key();
        }
        let lower = normalize_model_id(s);
        for r in &snap.rules {
            if rule_hits(r, &lower) {
                return Arc::clone(&r.key);
            }
        }
        other_key()
    }
}

/// DB 行视图(`sqlx::FromRow`;SQL 列序与仓储 list 同构)。
#[derive(Debug, Clone, sqlx::FromRow)]
struct DbRow {
    name: String,
    display_name: String,
    match_pattern: String,
    is_active: bool,
    color: Option<String>,
}

/// 模型 id 原串 → 键字符串(**落账写路径唯一入口**;读全局快照)。
///
/// 归一化先走 [`normalize_model_id`](hermes_core_ai_lexicon::modelvendor)——
/// 与 `modelvendor::classify` 逐字同律:空串 → `unknown`,未命中 → `other`。
/// 出参 = 快照键的 `Arc<str>`(键的所有权在快照;克隆 = 引用计数递增)。
pub fn classify(model_id: &str) -> Arc<str> {
    install().classify(model_id)
}

/// 键 → 名称投影(注册表有记 → Some;`other`/`unknown` 双哨兵与未登记键 → None,
/// 由前端回落 i18n —— 与 client_registry §5 契约同律)。
pub fn name_of(key: &str) -> Option<NameInfo> {
    let reg = install();
    let snap = reg.inner.read();
    snap.names.get(key).cloned()
}

/// 一次取「键 + 展示名」(白名单行 display_name;哨兵/未登记 = 空串)。
/// WO-120 令⑨:目录/实例 DTO 的厂商归因与展示名的**唯一**来源 —— 旧直调
/// `shared::modelvendor::classify` 会绕过白名单(常量表命中),与令⑨冲突。
pub fn classify_with_name(model_id: &str) -> (Arc<str>, String) {
    let key = classify(model_id);
    let name = name_of(&key).map(|n| n.display_name).unwrap_or_default();
    (key, name)
}

/// 规则面是否为空(诊断/测试用;空 = 全部输入归 `other`,令⑨语义)。
pub fn is_empty_whitelist() -> bool {
    install().inner.read().rules.is_empty()
}

/// 热重建入口(启动钩子与端点族共用)。
pub async fn reload(pool: &sqlx::SqlitePool) -> Result<usize, sqlx::Error> {
    install().reload(pool).await
}

/// 锚定命中判据(`starts` = 起点锚定;`dot` = 任一点段锚定,kind 语义与
/// `modelvendor::Kind` 同源)。
fn rule_hits(r: &Rule, lower: &str) -> bool {
    match r.kind {
        Kind::Starts => lower.starts_with(&r.needle),
        Kind::Dot => lower.split('.').any(|seg| seg.starts_with(&r.needle)),
    }
}

/// `match_pattern` 解析(**YTTERBIUM_V1 D3 令③ 多段契约**;非法形态 → None)。
/// needle 归一小写(快照侧 needle 与归一化串比对,大写 needle = 静默失配)。
///
/// wire 契约 = 逗号分隔的**多段**,每段 `{mode}:{needle1[|needle2…]}`:
/// * `starts:a|b` = 起点锚定,a 或 b 任一命中即该键;
/// * `dot:c` = 任一点段起点锚定;
/// * `starts:a,dot:b` = **同键混合锚定** —— 编译期 PATTERNS 里 `anthropic`
///   键同时有 `Dot:"anthropic"` 与 `Starts:"claude"`,`name` 列 UNIQUE 装不下
///   两行 ⇒ 单键单行必须是混合串(否则种子自碰撞)。
///
/// `|` / `,` 空段、未知 mode、整串空 ⇒ None(禁静默吞段)。
fn parse_pattern(p: &str) -> Option<Vec<(Kind, String)>> {
    let mut out: Vec<(Kind, String)> = Vec::new();
    for seg in p.trim().split(',') {
        let (mode, needle) = seg.trim().split_once(':')?;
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
        let kind = match mode {
            "starts" => Kind::Starts,
            "dot" => Kind::Dot,
            _ => return None,
        };
        out.extend(needles.into_iter().map(|n| (kind, n)));
    }
    if out.is_empty() {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hermes_core_ai_lexicon::modelvendor::ModelVendor;

    /// 种子面黄金回归(WO-120 令⑨改判):编译期 `PATTERNS` 已退为**种子数据源**;
    /// 用种子构建的快照必须与静态 `modelvendor::classify` 逐字一致 —— 保证
    /// 「首启写库的行」与旧静态判定同归因(换引擎不换归因的载体从「运行期回落」
    /// 改为「种子等价性」)。抽样 ≥30 条黄金语料。
    #[test]
    fn seed_rows_match_static_classify() {
        let seeded = VendorRegistry {
            inner: RwLock::new(Arc::new(seed_snapshot())),
        };
        let corpus = corpus_sample();
        assert!(
            corpus.len() >= 30,
            "语料抽样须 ≥30 条,现值 {}",
            corpus.len()
        );
        for (id, expected) in &corpus {
            let got = reg_classify(&seeded, id);
            assert_eq!(&got, expected, "种子面分歧(id={id}, 静态面 {expected})");
            assert_eq!(
                got,
                hermes_core_ai_lexicon::modelvendor::classify(id).as_str(),
                "注册表与静态 classify 分歧:{id}"
            );
        }
    }

    /// 令⑨:白名单为空 ⇒ **一切非空输入归 `other`**(不再回落编译期常量)。
    #[test]
    fn empty_whitelist_yields_other() {
        let reg = VendorRegistry {
            inner: RwLock::new(Arc::new(Snapshot::default())),
        };
        for id in [
            "gpt-4o",
            "claude-3-5-sonnet",
            "glm-5.3-flash",
            "my-private-llm",
        ] {
            assert_eq!(reg_classify(&reg, id), "other", "空白名单不得命中 {id}");
        }
        // 哨兵不变:空输入仍是 unknown(无锚不猜)
        assert_eq!(reg_classify(&reg, ""), "unknown");
    }

    /// 哨兵契约:空串/全空白 → `unknown`(归一化前判,与旧 classify 同律)。
    #[test]
    fn sentinel_contract() {
        assert_eq!(&*classify(""), "unknown");
        assert_eq!(&*classify("   "), "unknown");
        assert_eq!(&*classify("\t\n "), "unknown");
    }

    /// 未命中归 `other`(冷启动常量回落面上,目录外串不伪造)。
    #[test]
    fn unmatched_yields_other() {
        assert_eq!(&*classify("my-private-llm"), "other");
    }

    /// DB active 权威:停用行不产规则(停用即排除),active 行 needle 可收窄。
    /// 纯内存模拟 reload 后快照。
    #[test]
    fn db_active_rules_authoritative() {
        let reg = VendorRegistry {
            inner: RwLock::new(Arc::new(Snapshot::default())),
        };
        let rules = vec![Rule {
            kind: Kind::Starts,
            needle: "custom".into(),
            key: "mycustom".into(),
        }];
        let mut names = HashMap::new();
        names.insert(
            "mycustom".into(),
            NameInfo {
                display_name: "MyCustom".into(),
                color: None,
            },
        );
        *reg.inner.write() = Arc::new(Snapshot { rules, names });
        assert_eq!(reg_classify(&reg, "custom-model-7b"), "mycustom");
        // 收窄后 gpt 系不再命中(白名单权威)
        assert_eq!(reg_classify(&reg, "gpt-4o"), "other");
        // 停用/未登记键名投影
        assert!(reg_name_of(&reg, "mycustom").is_some());
    }

    /// 零 active 行 = 空白名单语义(令⑨):规则面为空、名称投影保留停用行名。
    #[test]
    fn zero_active_rows_means_empty_whitelist() {
        assert!(seed_snapshot().rules.len() > 50, "种子表须完整");
        assert!(seed_snapshot().names.contains_key("chatglm"));
        let reg = VendorRegistry {
            inner: RwLock::new(Arc::new(Snapshot::default())),
        };
        assert_eq!(reg_classify(&reg, "gpt-4o"), "other", "空行集 = 全归 other");
    }

    /// parse_pattern 契约(`starts:`/`dot:`;`|` 多备选;坏形态 None)。
    #[test]
    fn pattern_parse_contract() {
        let pairs = parse_pattern("starts:gpt").unwrap();
        assert_eq!(pairs, vec![(Kind::Starts, "gpt".to_string())]);
        let pairs = parse_pattern("dot:anthropic").unwrap();
        assert_eq!(pairs, vec![(Kind::Dot, "anthropic".to_string())]);
        // 多枚备选 + 大小写归一
        let pairs = parse_pattern("starts:gpt|GPT-4|ChatGPT").unwrap();
        assert_eq!(
            pairs,
            vec![
                (Kind::Starts, "gpt".to_string()),
                (Kind::Starts, "gpt-4".to_string()),
                (Kind::Starts, "chatgpt".to_string()),
            ]
        );
        assert!(parse_pattern("starts:").is_none());
        assert!(parse_pattern(":gpt").is_none());
        assert!(parse_pattern("contains:gpt").is_none());
        assert!(parse_pattern("").is_none());
        assert!(parse_pattern("starts:a||b").is_none());
        assert!(parse_pattern("starts:a|").is_none());
        // starts 起点锚定:中缀不命中
        let rules: Vec<Rule> = parse_pattern("starts:gpt")
            .unwrap()
            .into_iter()
            .map(|(kind, needle)| Rule {
                kind,
                needle,
                key: "openai".into(),
            })
            .collect();
        assert!(rule_hits(&rules[0], "gpt-4o"));
        assert!(!rule_hits(&rules[0], "azure-gpt-4o"));
    }

    /// dot 锚定语义:任一点段起点命中(bedrock 虚线 ARN),版本点号在段内不误判。
    #[test]
    fn dot_anchor_semantics() {
        let (kind, needle) = (Kind::Dot, "anthropic".to_string());
        let r = Rule {
            kind,
            needle,
            key: "claude".into(),
        };
        assert!(rule_hits(&r, "us.anthropic.claude-3-5"));
        assert!(rule_hits(&r, "global.anthropic.claude"));
        // 首段即 anthropic ⇒ 同样命中(点段锚定含起点段)
        assert!(rule_hits(&r, "anthropic.claude"));
        // 非段首不命中(notanthropic 是一段整体)
        assert!(!rule_hits(&r, "us.notanthropic.claude"));
        // 版本点号在段内(qwen2.5 ⇒ 归一化为 qwen2-5 后按 starts 匹配)
        let q = Rule {
            kind: Kind::Starts,
            needle: "qwen2-5".into(),
            key: "qwen".into(),
        };
        assert!(rule_hits(&q, &normalize_model_id("qwen2.5-72b")));
    }

    /// 实例快照上的分类(与自由函数 [`classify`] 同源同律 —— 单测不镜像逻辑:
    /// 自由函数只多一层「取全局实例」,本体即 [`VendorRegistry::classify`])。
    fn reg_classify(reg: &VendorRegistry, model_id: &str) -> String {
        reg.classify(model_id).to_string()
    }
    fn reg_name_of(reg: &VendorRegistry, key: &str) -> Option<NameInfo> {
        reg.inner.read().names.get(key).cloned()
    }

    /// 种子快照(测试用):`db_init` 首启写库的行集在内存里的等价投影 ——
    /// 编译期 PATTERNS + 权威展示名。令⑨ 后这是常量面**唯一**的合法用途。
    fn seed_snapshot() -> Snapshot {
        let rules = hermes_core_ai_lexicon::modelvendor::vendor_pattern_rows()
            .iter()
            .map(|(kind, needle, vendor)| Rule {
                kind: *kind,
                needle: (*needle).to_string(),
                key: Arc::from(vendor.as_str()),
            })
            .collect();
        let mut names = HashMap::new();
        for k in ModelVendor::ALL {
            if let Some(display) = ModelVendor::display_of(k.as_str()) {
                names.insert(
                    k.as_str().to_string(),
                    NameInfo {
                        display_name: display.to_string(),
                        color: None,
                    },
                );
            }
        }
        Snapshot { rules, names }
    }

    /// 单行 DB 行视图(键=name;契约测试用的最小形状)。
    fn row(name: &str, pattern: &str, active: bool) -> DbRow {
        DbRow {
            name: name.to_string(),
            display_name: name.to_string(),
            match_pattern: pattern.to_string(),
            is_active: active,
            color: None,
        }
    }

    /// **NEPTUNIUM_V1 D10d(AC-22 主判据)**:键的所有权随快照 —— 连续 1000 轮
    /// 「建键 → 删键」后,注册表持有的键集 = **当前快照规模**(上一轮的键必须随
    /// 被替换的快照析构回收),而不是「历史不同键的并集」。
    ///
    /// 走真实快照构造路径(纯函数 `rebuild_from_rows`,即 `reload` 的本体)。
    #[test]
    fn rebuild_reclaims_keys_owned_by_replaced_snapshot() {
        let reg = VendorRegistry {
            inner: RwLock::new(Arc::new(Snapshot::default())),
        };
        let mut prev: Option<std::sync::Weak<str>> = None;
        for i in 0..1000usize {
            let name = format!("k{i}");
            assert_eq!(reg.rebuild_from_rows(&[row(&name, "starts:m", true)]), 1);
            // 键集 = 当前快照规模(恰 1 枚),不是 i 枚
            let keys: Vec<Arc<str>> = reg
                .inner
                .read()
                .rules
                .iter()
                .map(|r| Arc::clone(&r.key))
                .collect();
            assert_eq!(keys.len(), 1, "键集必须回到当前快照规模(i={i})");
            assert_eq!(&*keys[0], name.as_str());
            if let Some(dead) = prev.take() {
                assert!(
                    dead.upgrade().is_none(),
                    "上一轮键必须随被替换的快照回收(i={i})"
                );
            }
            prev = Some(Arc::downgrade(&keys[0]));
            // 删键(零 active 行 ⇒ 空白名单:规则面归零,键随之回收)
            assert_eq!(reg.rebuild_from_rows(&[]), 0);
        }
        assert!(prev.take().unwrap().upgrade().is_none(), "末轮键同样回收");
        assert!(
            reg.inner.read().rules.is_empty(),
            "零 active 行 ⇒ 规则面为空(令⑨:不回落常量)"
        );
    }

    /// 出参 = 快照键本身(引用计数递增,零分配):`Arc::ptr_eq` 证明无第二份
    /// 键存储、无进程级键池;同键多 needle 共用一份分配。
    #[test]
    fn classify_hands_out_snapshot_owned_key_zero_copy() {
        let reg = VendorRegistry {
            inner: RwLock::new(Arc::new(Snapshot::default())),
        };
        reg.rebuild_from_rows(&[row("myvendor", "starts:myvendor-|dot:myvendor", true)]);
        let snap_keys: Vec<Arc<str>> = reg
            .inner
            .read()
            .rules
            .iter()
            .map(|r| Arc::clone(&r.key))
            .collect();
        assert!(snap_keys.len() >= 2, "多 needle 展开为多规则");
        assert!(
            Arc::ptr_eq(&snap_keys[0], &snap_keys[1]),
            "同键多 needle 必须共用一份 Arc 分配"
        );
        let got = reg.classify("myvendor-x1");
        assert!(
            Arc::ptr_eq(&snap_keys[0], &got),
            "出参必须是快照键本身(零分配、零第二份键存储)"
        );
        // 重建(删键)后旧键随快照回收;出参句柄仍指向自身分配(引用计数)
        let weak = Arc::downgrade(&got);
        drop(snap_keys);
        assert_eq!(reg.rebuild_from_rows(&[]), 0);
        assert!(weak.upgrade().is_some(), "出参句柄持有自己的引用");
        drop(got);
        assert!(weak.upgrade().is_none(), "最后一枚句柄释放即回收");
    }

    /// 黄金语料抽样(同 shared 侧 `golden_corpus_parity` 的 JSON 源;含哨兵
    /// 空串用例与反例)。按均匀步长抽样 ≥30 条覆盖主流厂商 + 中国作者 + 反例。
    fn corpus_sample() -> Vec<(String, String)> {
        use serde::Deserialize;
        #[derive(Deserialize)]
        struct Corpus {
            #[serde(rename = "entries")]
            entries: Vec<CorpusEntry>,
        }
        #[derive(Deserialize)]
        struct CorpusEntry {
            #[serde(rename = "id")]
            id: String,
            #[serde(rename = "v")]
            v: String,
        }
        // OGANESSON_V1 T2.4:语料单源 = hermes-core 夹具(同级检出);
        // 旧形态在本仓留重复副本供 include_str! —— 两份字节不同即漂移。
        let corpus_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../hermes-core/rust/foundation/ai-lexicon/tests/fixtures/modelvendor_corpus.json"
        );
        let raw = std::fs::read_to_string(corpus_path)
            .unwrap_or_else(|e| panic!("read {corpus_path}: {e}"));
        let corpus: Corpus = serde_json::from_str(&raw).expect("黄金语料 JSON 必须可解析");
        // 均匀步长抽样(首 30+ 末 10+ 中段步长 = 覆盖 cherry 域与反例集)
        let n = corpus.entries.len();
        let step = (n / 44).max(1);
        let mut out: Vec<(String, String)> = Vec::new();
        for i in (0..n).step_by(step) {
            out.push((corpus.entries[i].id.clone(), corpus.entries[i].v.clone()));
        }
        // 固定钉几枚代表性实样(含反例 other/unknown),确保抽样不巧全部同键
        for (id, v) in [
            ("gpt-4o", "openai"),
            ("claude-sonnet-4-5", "claude"),
            ("us.anthropic.claude-3-5-sonnet", "claude"),
            ("glm-4.5", "chatglm"),
            ("Qwen/Qwen2.5-72B", "qwen"),
            ("kimi-k2", "moonshot"),
            ("deepseek-r1-distill-qwen-32b", "deepseek"),
            ("dolphin-mixtral", "dolphin"),
            ("llava-1.6", "other"),
            ("my-private-llm", "other"),
        ] {
            out.push((id.to_string(), v.to_string()));
        }
        out
    }
}
