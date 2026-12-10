//! 邮件模板集仓储与运行时覆盖(ORBIT_V1 D1/D2;GRANITE_V1 D6/D7 场景绑定)。
//!
//! 多套模板(`mail_template_sets`)+ **场景级绑定**(`mail_template_bindings`,
//! GRANITE_V1 D7):每个场景(purpose)绑定一个目标 = 自定义集 **或** 内置主题
//! (classic/minimal/bold,GRANITE_V1 D6);「全局单活集」机制已退役。
//! 槽位 = 场景 × 语种,每槽位 subject/html/txt 三字段独立可空(NULL = 回落
//! 绑定主题,合并发生在渲染期)。
//!
//! 运行时形态:绑定解析在装载期完成 —— 自定义集槽位**预编译**为 minijinja
//! 环境([`SlotOverride`]),主题绑定记录为场景 → 主题目录名;以整体快照
//! ([`OverlayMap`])驻留 [`OverlayHandle`]。装载失败/编译失败的槽位
//! fail-closed 跳过(回落内置,绝不阻断发信),与 `senders::reload_pool`
//! 同纪律。管理端写路径后调用 [`reload_overlay`] 热重建(进行中发送用旧快照)。
//!
//! 约束:本 crate 禁依赖 axum/网关类型(C11);本模块不含 HTTP 语义,
//! 呈现层见 `api::admin_settings`。

use std::collections::HashMap;
use std::sync::Arc;

use hermes_core_data::TimeStamp;
use sqlx::{FromRow, SqlitePool};

use crate::mailer::Locale;
use crate::verification::CodePurpose;

/// 主题长度上限(字符)
pub const LIMIT_SUBJECT_CHARS: usize = 256;
/// 单字段(HTML/文本)字节上限
pub const LIMIT_BODY_BYTES: usize = 512 * 1024;

/// 内置主题目录单源(GRANITE_V1 D6):classic = ORBIT 前原版字节级迁入;
/// minimal = 无卡片极简;bold = 深色页头高对比商务。目录 =
/// `templates/mail/{id}/`(13 文件:base + 3 purpose × 2 locale × html/txt)。
pub const BUILTIN_THEMES: [&str; 3] = ["classic", "minimal", "bold"];
/// 缺省主题(任何绑定缺失/非法时的最终回落)
pub const DEFAULT_THEME: &str = "classic";

/// 主题 id 校验(绑定 PUT 与装载期共用单一来源)。
pub fn is_builtin_theme(id: &str) -> bool {
    BUILTIN_THEMES.contains(&id)
}

// ─── 行类型 ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, FromRow)]
pub struct TemplateSetRow {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

#[derive(Debug, Clone, FromRow)]
pub struct TemplateSlotRow {
    pub id: i64,
    pub set_id: i64,
    pub purpose: String,
    pub locale: String,
    pub subject: Option<String>,
    pub html: Option<String>,
    pub txt: Option<String>,
}

impl TemplateSlotRow {
    /// 槽位是否承载任何覆盖字段(NULL/空白 = 纯回落,不算覆盖)。
    pub fn is_covered(&self) -> bool {
        [
            self.subject.as_deref(),
            self.html.as_deref(),
            self.txt.as_deref(),
        ]
        .iter()
        .any(|f| f.map(|s| !s.trim().is_empty()).unwrap_or(false))
    }
}

/// purpose 字面量校验(白名单;非法 → None)。
pub fn parse_purpose(s: &str) -> Option<CodePurpose> {
    CodePurpose::parse(s)
}

/// locale 字面量校验(白名单;非法 → None)。
pub fn parse_locale(s: &str) -> Option<Locale> {
    match s {
        "zh" => Some(Locale::Zh),
        "en" => Some(Locale::En),
        _ => None,
    }
}

// ─── 运行时覆盖(ORBIT_V1 D2)───────────────────────────────────────────────

type CompiledTemplate = Arc<minijinja::Environment<'static>>;

/// 单槽位覆盖:三字段各自预编译为单模板 minijinja 环境(装载期编译,
/// 发送期零解析开销);html 环境启用变量自动转义(模板标记保留)。
#[derive(Clone, Default)]
pub struct SlotOverride {
    subject: Option<CompiledTemplate>,
    html: Option<CompiledTemplate>,
    txt: Option<CompiledTemplate>,
}

impl SlotOverride {
    fn is_empty(&self) -> bool {
        self.subject.is_none() && self.html.is_none() && self.txt.is_none()
    }

    /// 测试构造器(字段级编译注入;生产路径经 compile_into)。
    #[cfg(test)]
    pub(crate) fn from_sources(
        subject: Option<&str>,
        html: Option<&str>,
        txt: Option<&str>,
    ) -> SlotOverride {
        let mut slot = SlotOverride::default();
        let compiled = (|| -> Result<(), String> {
            compile_into("subject", subject, &mut slot.subject)?;
            compile_into("html", html, &mut slot.html)?;
            compile_into("txt", txt, &mut slot.txt)?;
            Ok(())
        })();
        if let Err(e) = compiled {
            panic!("test template must compile: {e}");
        }
        slot
    }

    /// 渲染覆盖主题;未覆盖 → None,渲染失败 → Some(Err)。
    pub fn render_subject(&self, ctx: &minijinja::Value) -> Option<Result<String, String>> {
        self.subject.as_ref().map(|env| render_compiled(env, ctx))
    }

    /// 渲染覆盖 HTML(完整文档);未覆盖 → None。
    pub fn render_html(&self, ctx: &minijinja::Value) -> Option<Result<String, String>> {
        self.html.as_ref().map(|env| render_compiled(env, ctx))
    }

    /// 渲染覆盖文本;未覆盖 → None。
    pub fn render_txt(&self, ctx: &minijinja::Value) -> Option<Result<String, String>> {
        self.txt.as_ref().map(|env| render_compiled(env, ctx))
    }
}

fn render_compiled(
    env: &minijinja::Environment<'static>,
    ctx: &minijinja::Value,
) -> Result<String, String> {
    env.get_template("body")
        .and_then(|t| t.render(ctx.clone()))
        .map_err(|e| e.to_string())
}

/// 保存期编译校验(管理端 PUT 前调用;返回首个失败的字段与错误摘要)。
/// 校验语义与装载期完全同源(同一编译函数),杜绝「保存过、装载败」漂移。
pub fn validate_slot_sources(
    subject: Option<&str>,
    html: Option<&str>,
    txt: Option<&str>,
) -> Result<(), (String, String)> {
    for (kind, src) in [("subject", subject), ("html", html), ("txt", txt)] {
        let Some(src) = src.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        match kind {
            "subject" if src.chars().count() > LIMIT_SUBJECT_CHARS => {
                return Err((
                    kind.to_string(),
                    format!("subject exceeds {LIMIT_SUBJECT_CHARS} chars"),
                ));
            }
            "html" | "txt" if src.len() > LIMIT_BODY_BYTES => {
                return Err((
                    kind.to_string(),
                    format!("{kind} exceeds {LIMIT_BODY_BYTES} bytes"),
                ));
            }
            _ => {}
        }
        compile_field(kind, src).map_err(|e| (kind.to_string(), e))?;
    }
    Ok(())
}

pub(crate) fn compile_field(kind: &str, source: &str) -> Result<CompiledTemplate, String> {
    let kind_owned = kind.to_string();
    let mut env: minijinja::Environment<'static> = minijinja::Environment::new();
    // 变量自动转义:仅完整 HTML 文档启用(邮件标记本身即模板主体);
    // subject/txt 纯文本语义,不转义。
    env.set_auto_escape_callback(move |name| {
        if name == "body" && kind_owned == "html" {
            minijinja::AutoEscape::Html
        } else {
            minijinja::AutoEscape::None
        }
    });
    // DB 来源模板非 'static 字面量:add_template_owned 复制为自有存储
    env.add_template_owned("body".to_string(), source.to_string())
        .map_err(|e| format!("{kind}: {e}"))?;
    Ok(Arc::new(env))
}

/// 生效快照(整体替换语义;键 = purpose × locale;GRANITE_V1 D7 另持
/// 场景 → 内置主题映射)。
#[derive(Clone, Default)]
pub struct OverlayMap {
    slots: Arc<HashMap<(CodePurpose, Locale), SlotOverride>>,
    /// 场景 → 内置主题目录名(GRANITE_V1 D7;缺省 = DEFAULT_THEME)
    themes: Arc<HashMap<CodePurpose, &'static str>>,
}

impl OverlayMap {
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn get(&self, purpose: CodePurpose, locale: Locale) -> Option<&SlotOverride> {
        self.slots.get(&(purpose, locale))
    }

    /// 场景绑定的内置主题(GRANITE_V1 D7);无绑定/绑定为自定义集 → classic。
    pub fn theme_for(&self, purpose: CodePurpose) -> &'static str {
        self.themes.get(&purpose).copied().unwrap_or(DEFAULT_THEME)
    }
}

/// 覆盖快照句柄:RwLock<Arc<OverlayMap>> 整体替换(与 SenderPool::rebuild
/// 同范式 —— 进行中发送以旧快照完成,不阻塞、不撕裂)。
#[derive(Default)]
pub struct OverlayHandle {
    inner: parking_lot::RwLock<Arc<OverlayMap>>,
}

impl OverlayHandle {
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前快照(Arc 克隆,O(1))。
    pub fn current(&self) -> Arc<OverlayMap> {
        self.inner.read().clone()
    }

    /// 整体替换快照(管理端写路径后调用)。
    pub fn replace(&self, map: OverlayMap) {
        *self.inner.write() = Arc::new(map);
    }
}

impl std::fmt::Debug for OverlayHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.inner.read().len();
        f.debug_struct("OverlayHandle").field("slots", &n).finish()
    }
}

/// 单字段编译(None = 该字段无覆盖,跳过)。
fn compile_into(
    kind: &str,
    src: Option<&str>,
    out: &mut Option<CompiledTemplate>,
) -> Result<(), String> {
    if let Some(src) = src {
        *out = Some(compile_field(kind, src)?);
    }
    Ok(())
}

/// 槽位行 → 覆盖快照(编译;任一字段失败 → 整槽跳过,记 error)。
fn build_overlay(rows: Vec<TemplateSlotRow>) -> HashMap<(CodePurpose, Locale), SlotOverride> {
    let mut slots = HashMap::new();
    for row in rows {
        let (Some(purpose), Some(locale)) =
            (parse_purpose(&row.purpose), parse_locale(&row.locale))
        else {
            tracing::error!(
                slot_id = row.id,
                purpose = %row.purpose,
                locale = %row.locale,
                "mail template slot has invalid purpose/locale; skipped"
            );
            continue;
        };
        let subject = row.subject.as_deref().filter(|s| !s.trim().is_empty());
        let html = row.html.as_deref().filter(|s| !s.trim().is_empty());
        let txt = row.txt.as_deref().filter(|s| !s.trim().is_empty());
        let mut slot = SlotOverride::default();
        let compiled = (|| -> Result<(), String> {
            compile_into("subject", subject, &mut slot.subject)?;
            compile_into("html", html, &mut slot.html)?;
            compile_into("txt", txt, &mut slot.txt)?;
            Ok(())
        })();
        match compiled {
            Ok(()) if !slot.is_empty() => {
                slots.insert((purpose, locale), slot);
            }
            Ok(()) => {}
            Err(e) => tracing::error!(
                slot_id = row.id,
                purpose = %row.purpose,
                locale = %row.locale,
                error = %e,
                "mail template slot failed to compile; slot skipped (built-in fallback)"
            ),
        }
    }
    slots
}

/// 从场景绑定装载(GRANITE_V1 D7):逐 purpose 解析 `mail_template_bindings`
/// —— 自定义集 → 装载该集槽位;内置主题 → 记录场景主题映射。编译失败槽位
/// fail-closed 跳过;未知主题/损坏行 fail-closed 跳过(回落 classic)。
async fn load_overlay(pool: &SqlitePool) -> Result<OverlayMap, sqlx::Error> {
    let bindings = list_bindings_raw(pool).await?;
    let mut slots: HashMap<(CodePurpose, Locale), SlotOverride> = HashMap::new();
    let mut themes: HashMap<CodePurpose, &'static str> = HashMap::new();
    for b in bindings {
        let Some(purpose) = parse_purpose(&b.purpose) else {
            tracing::error!(purpose = %b.purpose, "binding has invalid purpose; skipped");
            continue;
        };
        if let Some(theme) = b.builtin_theme.as_deref() {
            if !is_builtin_theme(theme) {
                tracing::error!(purpose = %b.purpose, theme, "binding theme unknown; skipped");
                continue;
            }
            // 'static 提升自 BUILTIN_THEMES 常量字符串
            let stat: &'static str = BUILTIN_THEMES
                .iter()
                .find(|t| **t == theme)
                .copied()
                .unwrap_or(DEFAULT_THEME);
            themes.insert(purpose, stat);
        } else if let Some(set_id) = b.set_id {
            // PALLADIUM_V1 D7(V73/F1,业主要求⑥「邮件域重做」的正确性内核):
            // 旧实现取该集**全部**槽位并 extend ⇒ 只绑定 `register` 的集同时覆写了
            // `password_reset` / `rebind_email`,而 `slots` 是 HashMap ⇒ 覆写胜者
            // 由迭代序决定(同一库两次装载可不同)。现按**本绑定自身的 purpose** 过滤。
            let rows = sqlx::query_as::<_, TemplateSlotRow>(
                "SELECT * FROM mail_templates WHERE set_id = ? AND purpose = ?",
            )
            .bind(set_id)
            .bind(&b.purpose)
            .fetch_all(pool)
            .await?;
            slots.extend(build_overlay(rows));
        }
    }
    Ok(OverlayMap {
        slots: Arc::new(slots),
        themes: Arc::new(themes),
    })
}

/// 装载生效集并整体替换句柄快照(启动 + 管理端每次写后调用)。
/// 返回生效槽位数;DB 错误原样上抛(调用方记日志、不影响主流程)。
pub async fn reload_overlay(
    pool: &SqlitePool,
    handle: &OverlayHandle,
) -> Result<usize, sqlx::Error> {
    let map = load_overlay(pool).await?;
    let n = map.len();
    handle.replace(map);
    Ok(n)
}

/// 装载**指定集合**的覆盖快照(管理端 preview/test 用;不要求绑定态)。
/// 装载语义与 [`load_overlay`] 同源(编译失败槽位 fail-closed 跳过);
/// 主题映射为空(base 布局回落 classic)。
pub async fn load_set_overlay(pool: &SqlitePool, set_id: i64) -> Result<OverlayMap, sqlx::Error> {
    let rows =
        sqlx::query_as::<_, TemplateSlotRow>("SELECT * FROM mail_templates WHERE set_id = ?")
            .bind(set_id)
            .fetch_all(pool)
            .await?;
    Ok(OverlayMap {
        slots: Arc::new(build_overlay(rows)),
        themes: Arc::new(HashMap::new()),
    })
}

// ─── 仓储:集合 ──────────────────────────────────────────────────────────────

/// 集合列表(名称序,R8)。
pub async fn list_sets(pool: &SqlitePool) -> Result<Vec<TemplateSetRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM mail_template_sets ORDER BY name COLLATE NOCASE, id")
        .fetch_all(pool)
        .await
}

pub async fn get_set(pool: &SqlitePool, id: i64) -> Result<Option<TemplateSetRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM mail_template_sets WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// 槽位数(已落行的 (purpose, locale) 对数)。
pub async fn slot_count(pool: &SqlitePool, set_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM mail_templates WHERE set_id = ?")
        .bind(set_id)
        .fetch_one(pool)
        .await
}

pub async fn create_set(
    pool: &SqlitePool,
    name: &str,
    description: &str,
    now: TimeStamp,
) -> Result<TemplateSetRow, sqlx::Error> {
    sqlx::query_as::<_, TemplateSetRow>(
        "INSERT INTO mail_template_sets (name, description, created_at, updated_at) \
         VALUES (?, ?, ?, ?) RETURNING *",
    )
    .bind(name)
    .bind(description)
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await
}

pub async fn update_set(
    pool: &SqlitePool,
    id: i64,
    name: &str,
    description: &str,
    now: TimeStamp,
) -> Result<Option<TemplateSetRow>, sqlx::Error> {
    sqlx::query_as::<_, TemplateSetRow>(
        "UPDATE mail_template_sets SET name = ?, description = ?, updated_at = ? \
         WHERE id = ? RETURNING *",
    )
    .bind(name)
    .bind(description)
    .bind(now)
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 删除集合(槽位随 FK CASCADE;绑定该集的场景绑定行随 CASCADE 消失,
/// 对应场景回落 classic,GRANITE_V1 D7);返回是否存在。
pub async fn delete_set(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM mail_template_sets WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

// ─── 场景绑定(GRANITE_V1 D7)────────────────────────────────────────────────

/// 场景绑定行(purpose 主键;target 二态 = set_id 或 builtin_theme 恰一非空)。
#[derive(Debug, Clone, FromRow)]
pub struct BindingRow {
    pub purpose: String,
    pub set_id: Option<i64>,
    pub builtin_theme: Option<String>,
}

/// 原始绑定读取(装载期与呈现层共用形态)。
async fn list_bindings_raw(pool: &SqlitePool) -> Result<Vec<BindingRow>, sqlx::Error> {
    // V73「快照确定性」:装载序必须确定 ⇒ `ORDER BY purpose`。
    // 旧形态无 ORDER BY,叠加上面的「跨场景串槽」缺陷时,同一库两次装载可以不同。
    sqlx::query_as(
        "SELECT purpose, set_id, builtin_theme FROM mail_template_bindings ORDER BY purpose",
    )
    .fetch_all(pool)
    .await
}

/// 绑定清单(附目标名:自定义集名 / 主题 id;管理端展示用)。
#[derive(Debug, Clone, serde::Serialize)]
pub struct BindingView {
    pub purpose: String,
    /// 'builtin' | 'set'
    pub kind: &'static str,
    pub theme: Option<String>,
    pub set_id: Option<i64>,
    pub set_name: Option<String>,
}

pub async fn list_bindings(pool: &SqlitePool) -> Result<Vec<BindingView>, sqlx::Error> {
    let rows = list_bindings_raw(pool).await?;
    let mut out = Vec::with_capacity(rows.len());
    for b in rows {
        let (kind, theme, set_id, set_name) = if let Some(t) = b.builtin_theme {
            ("builtin", Some(t), None, None)
        } else if let Some(id) = b.set_id {
            let name =
                sqlx::query_scalar::<_, String>("SELECT name FROM mail_template_sets WHERE id = ?")
                    .bind(id)
                    .fetch_optional(pool)
                    .await?
                    .unwrap_or_default();
            ("set", None, Some(id), Some(name))
        } else {
            // 损坏行(双空):不应出现(CHECK 兜底),呈现为回落态
            ("builtin", Some(DEFAULT_THEME.to_string()), None, None)
        };
        out.push(BindingView {
            purpose: b.purpose,
            kind,
            theme,
            set_id,
            set_name,
        });
    }
    Ok(out)
}

/// 集合被绑定的场景清单(管理端展示派生列;空 = 未绑定)。
pub async fn bound_purposes_for_set(
    pool: &SqlitePool,
    set_id: i64,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT purpose FROM mail_template_bindings WHERE set_id = ?")
        .bind(set_id)
        .fetch_all(pool)
        .await
}

/// 写入场景绑定(upsert;target 二态由呈现层校验后传入恰一非空)。
/// 返回 (purpose, 是否新建)。
pub async fn set_binding(
    pool: &SqlitePool,
    purpose: &str,
    set_id: Option<i64>,
    builtin_theme: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO mail_template_bindings (purpose, set_id, builtin_theme) \
         VALUES (?, ?, ?) \
         ON CONFLICT(purpose) DO UPDATE SET \
         set_id = excluded.set_id, builtin_theme = excluded.builtin_theme",
    )
    .bind(purpose)
    .bind(set_id)
    .bind(builtin_theme)
    .execute(pool)
    .await?;
    Ok(())
}

// ─── 仓储:槽位 ──────────────────────────────────────────────────────────────

pub async fn list_slots(
    pool: &SqlitePool,
    set_id: i64,
) -> Result<Vec<TemplateSlotRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM mail_templates WHERE set_id = ? \
         ORDER BY purpose COLLATE NOCASE, locale COLLATE NOCASE, id",
    )
    .bind(set_id)
    .fetch_all(pool)
    .await
}

/// 整槽 upsert(UNIQUE(set_id,purpose,locale) 冲突即覆盖);
/// subject/html/txt 传 None = 清除该字段(回落内置)。
/// 编译校验由呈现层在调用前完成([`validate_slot_sources`])。
#[allow(clippy::too_many_arguments)]
pub async fn upsert_slot(
    pool: &SqlitePool,
    set_id: i64,
    purpose: &str,
    locale: &str,
    subject: Option<&str>,
    html: Option<&str>,
    txt: Option<&str>,
) -> Result<TemplateSlotRow, sqlx::Error> {
    sqlx::query_as::<_, TemplateSlotRow>(
        "INSERT INTO mail_templates (set_id, purpose, locale, subject, html, txt) \
         VALUES (?, ?, ?, ?, ?, ?) \
         ON CONFLICT(set_id, purpose, locale) DO UPDATE SET \
         subject = excluded.subject, html = excluded.html, txt = excluded.txt \
         RETURNING *",
    )
    .bind(set_id)
    .bind(purpose)
    .bind(locale)
    .bind(subject)
    .bind(html)
    .bind(txt)
    .fetch_one(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::SqlitePool::connect(&format!(
            "sqlite://{}/test.db?mode=rwc",
            dir.path().display()
        ))
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS mail_template_sets (\
             id INTEGER PRIMARY KEY AUTOINCREMENT, \
             name TEXT NOT NULL UNIQUE COLLATE NOCASE, \
             description TEXT NOT NULL DEFAULT '', \
             created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS mail_template_bindings (\
             purpose TEXT PRIMARY KEY, \
             set_id INTEGER REFERENCES mail_template_sets(id) ON DELETE CASCADE, \
             builtin_theme TEXT)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS mail_templates (\
             id INTEGER PRIMARY KEY AUTOINCREMENT, \
             set_id INTEGER NOT NULL REFERENCES mail_template_sets(id) ON DELETE CASCADE, \
             purpose TEXT NOT NULL, locale TEXT NOT NULL, \
             subject TEXT, html TEXT, txt TEXT, \
             UNIQUE (set_id, purpose, locale))",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    #[tokio::test]
    async fn template_slot_upsert_and_unique_per_purpose_locale() {
        let (pool, _dir) = pool().await;
        let now = TimeStamp::now();
        let set = create_set(&pool, "品牌 A", "", now).await.unwrap();
        // upsert 同槽位两次 = 覆盖,不新增行
        let s1 = upsert_slot(
            &pool,
            set.id,
            "register",
            "zh",
            Some("【{{ brand }}】码"),
            None,
            None,
        )
        .await
        .unwrap();
        let s2 = upsert_slot(&pool, set.id, "register", "zh", Some("改"), None, None)
            .await
            .unwrap();
        assert_eq!(s1.id, s2.id);
        assert_eq!(slot_count(&pool, set.id).await.unwrap(), 1);
        // 同集合不同语种 = 新槽位
        upsert_slot(
            &pool,
            set.id,
            "register",
            "en",
            None,
            Some("<p>{{ code }}</p>"),
            None,
        )
        .await
        .unwrap();
        assert_eq!(slot_count(&pool, set.id).await.unwrap(), 2);
        // 集合删除 → 槽位 CASCADE
        delete_set(&pool, set.id).await.unwrap();
        assert_eq!(slot_count(&pool, set.id).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn mail_template_sets_list_name_order() {
        let (pool, _dir) = pool().await;
        let now = TimeStamp::now();
        create_set(&pool, "beta", "", now).await.unwrap();
        create_set(&pool, "Alpha", "", now).await.unwrap();
        create_set(&pool, "中文集", "", now).await.unwrap();
        let rows = list_sets(&pool).await.unwrap();
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        // R8:ALPHA 大小写不敏感名称序
        assert_eq!(names, vec!["Alpha", "beta", "中文集"]);
    }

    #[tokio::test]
    async fn set_binding_upsert_and_theme_resolution() {
        let (pool, _dir) = pool().await;
        let now = TimeStamp::now();
        let a = create_set(&pool, "a", "", now).await.unwrap();
        let b = create_set(&pool, "b", "", now).await.unwrap();
        // 绑定自定义集 → upsert 换绑
        set_binding(&pool, "register", Some(a.id), None)
            .await
            .unwrap();
        set_binding(&pool, "register", Some(b.id), None)
            .await
            .unwrap();
        // 绑定主题 → 覆盖 set 绑定(恰一非空)
        set_binding(&pool, "register", None, Some("bold"))
            .await
            .unwrap();
        let views = list_bindings(&pool).await.unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, "builtin");
        assert_eq!(views[0].theme.as_deref(), Some("bold"));
        // 集删除 → 级联消失(set 绑定场景)
        set_binding(&pool, "rebind_email", Some(b.id), None)
            .await
            .unwrap();
        delete_set(&pool, b.id).await.unwrap();
        let views = list_bindings(&pool).await.unwrap();
        assert_eq!(views.len(), 1, "set 绑定随集删除级联");
    }

    #[test]
    fn builtin_theme_ids_single_source() {
        assert!(is_builtin_theme("classic"));
        assert!(is_builtin_theme("minimal"));
        assert!(is_builtin_theme("bold"));
        assert!(!is_builtin_theme("neon"));
        assert_eq!(DEFAULT_THEME, "classic");
    }

    #[test]
    fn validate_slot_sources_rejects_bad_jinja_and_size() {
        // 合法模板通过
        assert!(validate_slot_sources(Some("ok {{ brand }}"), None, None).is_ok());
        assert!(validate_slot_sources(None, Some("<p>{{ code }}</p>"), None).is_ok());
        // 语法错误 → 定位字段
        let (kind, _) = validate_slot_sources(Some("{{ unclosed"), None, None).unwrap_err();
        assert_eq!(kind, "subject");
        // 尺寸上限
        let long = "x".repeat(LIMIT_SUBJECT_CHARS + 1);
        let (kind, _) = validate_slot_sources(Some(&long), None, None).unwrap_err();
        assert_eq!(kind, "subject");
        let big = "x".repeat(LIMIT_BODY_BYTES + 1);
        let (kind, _) = validate_slot_sources(None, Some(&big), None).unwrap_err();
        assert_eq!(kind, "html");
    }

    #[tokio::test]
    async fn overlay_load_merges_and_fail_closed() {
        let (pool, _dir) = pool().await;
        let now = TimeStamp::now();
        let set = create_set(&pool, "s", "", now).await.unwrap();
        set_binding(&pool, "register", Some(set.id), None)
            .await
            .unwrap();
        upsert_slot(
            &pool,
            set.id,
            "register",
            "zh",
            Some("【{{ brand }}】定制主题"),
            None,
            Some("验证码 {{ code }}"),
        )
        .await
        .unwrap();
        // 非法 jinja 槽位 → 整槽跳过
        upsert_slot(
            &pool,
            set.id,
            "password_reset",
            "zh",
            Some("{{ broken"),
            None,
            None,
        )
        .await
        .unwrap();
        let handle = OverlayHandle::new();
        let n = reload_overlay(&pool, &handle).await.unwrap();
        assert_eq!(n, 1, "非法槽位 fail-closed 跳过,仅合法槽位生效");
        let map = handle.current();
        let slot = map.get(CodePurpose::Register, Locale::Zh).unwrap();
        let ctx = minijinja::context! {
            code => "123456",
            ttl_minutes => "10",
            username_suffix => "",
            lang => "zh",
            brand => "Hermes Router",
        };
        assert_eq!(
            slot.render_subject(&ctx).unwrap().unwrap(),
            "【Hermes Router】定制主题"
        );
        assert_eq!(slot.render_txt(&ctx).unwrap().unwrap(), "验证码 123456");
        assert!(slot.render_html(&ctx).is_none());
        assert!(map.get(CodePurpose::PasswordReset, Locale::Zh).is_none());
    }

    /// PALLADIUM_V1 D7′(不变量 V73「覆盖只随绑定场景走」):自定义集里的
    /// **其它场景槽位不得外溢**。旧实现按集装载全部槽位再 `slots.extend` 进
    /// 全局表 ⇒ 「register 绑定到 A 集」会把 A 集里为 `password_reset` 写的槽位
    /// 一并装进生效快照,而该场景的绑定其实是内置主题:改一处素材会串到别的
    /// 场景,且多绑定时的胜出者取决于 binding 行序(不确定)。
    #[tokio::test]
    async fn overlay_slots_are_scoped_to_the_bound_purpose() {
        let (pool, _dir) = pool().await;
        let now = TimeStamp::now();
        // A 集:两个场景都写了**合法**槽位,但只绑 register
        let set_a = create_set(&pool, "a", "", now).await.unwrap();
        upsert_slot(
            &pool,
            set_a.id,
            "register",
            "zh",
            Some("【A-注册】"),
            None,
            Some("A 注册正文 {{ code }}"),
        )
        .await
        .unwrap();
        upsert_slot(
            &pool,
            set_a.id,
            "password_reset",
            "zh",
            Some("【A-重置】"),
            None,
            Some("A 重置正文 {{ code }}"),
        )
        .await
        .unwrap();
        set_binding(&pool, "register", Some(set_a.id), None)
            .await
            .unwrap();

        let handle = OverlayHandle::new();
        let n = reload_overlay(&pool, &handle).await.unwrap();
        assert_eq!(n, 1, "只绑一个场景时,该集其余场景的槽位不得进生效快照");
        let map = handle.current();
        let ctx = minijinja::context! {
            code => "654321",
            ttl_minutes => "10",
            username_suffix => "",
            lang => "zh",
            brand => "Hermes Router",
        };
        let reg = map
            .get(CodePurpose::Register, Locale::Zh)
            .expect("register 槽位应在快照内");
        assert_eq!(reg.render_subject(&ctx).unwrap().unwrap(), "【A-注册】");
        assert!(
            map.get(CodePurpose::PasswordReset, Locale::Zh).is_none(),
            "password_reset 未绑定到 A 集,却拿到了 A 集素材(跨场景串槽)"
        );

        // B 集:同场景另一枚槽位,绑定 password_reset → 两场景各归各,互不覆盖
        let set_b = create_set(&pool, "b", "", now).await.unwrap();
        upsert_slot(
            &pool,
            set_b.id,
            "password_reset",
            "zh",
            Some("【B-重置】"),
            None,
            Some("B 重置正文 {{ code }}"),
        )
        .await
        .unwrap();
        set_binding(&pool, "password_reset", Some(set_b.id), None)
            .await
            .unwrap();
        let n = reload_overlay(&pool, &handle).await.unwrap();
        assert_eq!(n, 2, "两场景各一枚槽位");
        let map = handle.current();
        assert_eq!(
            map.get(CodePurpose::Register, Locale::Zh)
                .unwrap()
                .render_subject(&ctx)
                .unwrap()
                .unwrap(),
            "【A-注册】",
            "register 必须仍取 A 集"
        );
        assert_eq!(
            map.get(CodePurpose::PasswordReset, Locale::Zh)
                .unwrap()
                .render_subject(&ctx)
                .unwrap()
                .unwrap(),
            "【B-重置】",
            "password_reset 必须取 B 集,而不是 A 集的同场景槽位"
        );
    }

    #[tokio::test]
    async fn overlay_theme_binding_resolves_per_purpose() {
        // GRANITE_V1 D7:主题绑定 → theme_for;无绑定的场景回落 classic
        let (pool, _dir) = pool().await;
        set_binding(&pool, "register", None, Some("minimal"))
            .await
            .unwrap();
        set_binding(&pool, "password_reset", None, Some("bold"))
            .await
            .unwrap();
        let handle = OverlayHandle::new();
        reload_overlay(&pool, &handle).await.unwrap();
        let map = handle.current();
        assert_eq!(map.theme_for(CodePurpose::Register), "minimal");
        assert_eq!(map.theme_for(CodePurpose::PasswordReset), "bold");
        assert_eq!(map.theme_for(CodePurpose::RebindEmail), "classic");
        assert!(map.is_empty(), "主题绑定不产生槽位覆盖");
    }

    #[test]
    fn html_auto_escape_escapes_variables_only() {
        let env = compile_field("html", "<p>{{ name }}</p>").unwrap();
        let ctx = minijinja::context! { name => "<b>x</b>" };
        // minijinja Html 转义 < > & / '
        assert_eq!(
            render_compiled(&env, &ctx).unwrap(),
            "<p>&lt;b&gt;x&lt;&#x2f;b&gt;</p>"
        );
        // txt 不转义
        let env = compile_field("txt", "{{ name }}").unwrap();
        assert_eq!(render_compiled(&env, &ctx).unwrap(), "<b>x</b>");
    }
}
