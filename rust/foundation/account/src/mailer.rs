//! 发件端口(PORTAL_V3 D1/D3;RECTIFY_V3 D7 的继任形态)。
//!
//! 业务侧只见 [`Mailer`] trait(`send_code`);SMTP 传输由 `hermes-router-mailer`
//! 的通用发送池承担(多账号 round-robin + failover),本模块仅负责:
//! * 业务文案元数据(主题/标题/预览/页脚,按 purpose × locale);
//! * minijinja 模板渲染(编译期嵌入,`templates/mail/*`);
//! * [`PoolMailer`] 适配器(池 → trait 的桥)与 [`NoopMailer`]。
//!
//! 纪律:不把凭据/完整收件人列表写入日志(C-6 同源)。

use hermes_router_mailer::{OutgoingMail, SenderPool};

use crate::templates::SlotOverride;
use crate::verification::CodePurpose;
use crate::{AccountError, AccountResult};

/// 邮件语种(呈现层按 Accept-Language 归一;缺省英文见 [`Locale::resolve`];
/// ORBIT_V1:模板覆盖快照的键成分,需 Hash)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Locale {
    Zh,
    En,
}

impl Locale {
    /// Accept-Language 解析(RFC 9110 §12.5.4):取各家族 q 值最高者;
    /// q 值缺省 1.0。**CREST_V1 D6(业主要求⑥):内置邮件模板仅有 zh/en 两槽,
    /// ja/ko 等语种用户兜底英文而非中文**(原「缺省中文」让日韩用户收到读不懂的
    /// 邮件;英文为国际兜底,zh 家族仍命中中文;空头部/无匹配 → 英文)。
    pub fn from_accept_language(header: &str) -> Self {
        let mut best: Option<(Self, f32)> = None;
        for part in header.split(',') {
            let mut seg = part.split(';');
            let tag = seg.next().unwrap_or("").trim().to_ascii_lowercase();
            let mut q = 1.0f32;
            for param in seg {
                let param = param.trim();
                if let Some(v) = param.strip_prefix("q=") {
                    q = v.trim().parse().unwrap_or(1.0);
                }
            }
            let locale = if tag == "zh" || tag.starts_with("zh-") {
                Some(Locale::Zh)
            } else if tag.is_empty() || tag == "*" {
                None
            } else {
                // en/ja/ko 及其余语种统一落到英文槽
                Some(Locale::En)
            };
            if let Some(loc) = locale {
                let better = match best {
                    None => true,
                    Some((_, bq)) => q > bq,
                };
                if better {
                    best = Some((loc, q));
                }
            }
        }
        best.map(|(loc, _)| loc).unwrap_or(Locale::En)
    }

    pub fn as_code(&self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::En => "en",
        }
    }

    /// PALLADIUM_V1 D7(不变量 V77「语种缺省单源」):全系统**唯一**的缺省语种判定。
    /// 旧形态有两处缺值(iam `locale_of` 落 Zh、`from_accept_language` 落 En)
    /// ⇒ 同一请求的两条腿可以发出不同语种的邮件。空/无头一律英文(国际兜底)。
    pub fn resolve(header: Option<&str>) -> Self {
        header.map(Self::from_accept_language).unwrap_or(Locale::En)
    }

    /// 邮件正文有效期分钟数(V76:派生自 settings `verification_code_ttl_secs`,
    /// **不得**是常量 —— 旧实现 `ttl_minutes_label()` 返回 &'static str "10",
    /// 于是正文永远说「10 分钟有效」,而 TTL 早已可在管理台配 60..86400 秒)。
    fn ttl_minutes_label(self, ttl_secs: i64) -> String {
        ttl_secs.div_euclid(60).max(1).to_string()
    }
}

/// 缺省有效期(**只供单测固定语境**;生产路径无缺省臂 —— 见 [`compose_code_mail`]
/// 的 `ttl_secs` 形参:必须由呈现层自 settings `verification_code_ttl_secs` 读取后透传)。
pub const DEFAULT_CODE_TTL_SECS: i64 = 600;

/// 发件端口。实现方必须保证:不把凭据/完整收件人列表写入日志。
#[async_trait::async_trait]
pub trait Mailer: Send + Sync {
    /// 发送验证码邮件(`code` 为明文 6 位 OTP,由调用方签发并落哈希)。
    /// `brand`:展示层品牌名(CRAFT_V1 D11;空 = 空串渲染 + 告警,D12)。
    /// `ttl_secs`:验证码有效期秒数(V76,由呈现层自 settings 读取后透传 ——
    /// 邮件正文的「N 分钟内有效」必须等于实际生效的 TTL,不得由邮件层自带常量)。
    /// 成功返回**实际发件地址**(UNTRISEPTIUM_V1 令⑤:投递记录「发件地址」列
    /// 的事实源;空实现/测试件回传空串)。
    #[allow(clippy::too_many_arguments)]
    async fn send_code(
        &self,
        to: &str,
        code: &str,
        purpose: CodePurpose,
        locale: Locale,
        brand: &str,
        ttl_secs: i64,
        brand_color: &str,
    ) -> AccountResult<String>;
}

// ─── 文案元数据(purpose × locale 单一来源;CRAFT_V1 D11 品牌参数化)─────────

struct MailCopy {
    /// 主题模板:`{brand}` 占位符由 compose 期替换(品牌可配置,CRAFT_V1 D11)
    subject: &'static str,
    title: &'static str,
    preview: &'static str,
    footer: &'static str,
}

fn copy_for(purpose: CodePurpose, locale: Locale) -> MailCopy {
    match (purpose, locale) {
        (CodePurpose::Register, Locale::Zh) => MailCopy {
            subject: "【{brand}】邮箱验证码",
            title: "验证您的邮箱",
            preview: "您的邮箱验证码已发送",
            footer: "本邮件由系统自动发送,请勿回复。",
        },
        (CodePurpose::Register, Locale::En) => MailCopy {
            subject: "Your {brand} verification code",
            title: "Verify your email",
            preview: "Your verification code has been sent",
            footer: "This is an automated message; please do not reply.",
        },
        (CodePurpose::RebindEmail, Locale::Zh) => MailCopy {
            subject: "【{brand}】换绑邮箱验证码",
            title: "变更绑定邮箱",
            preview: "您的换绑邮箱验证码已发送",
            footer: "本邮件由系统自动发送,请勿回复。",
        },
        (CodePurpose::RebindEmail, Locale::En) => MailCopy {
            subject: "Your {brand} email change code",
            title: "Change your email address",
            preview: "Your email change code has been sent",
            footer: "This is an automated message; please do not reply.",
        },
        (CodePurpose::PasswordReset, Locale::Zh) => MailCopy {
            subject: "【{brand}】重置密码验证码",
            title: "重置登录密码",
            preview: "您的重置密码验证码已发送",
            footer: "本邮件由系统自动发送,请勿回复。",
        },
        (CodePurpose::PasswordReset, Locale::En) => MailCopy {
            subject: "Your {brand} password reset code",
            title: "Reset your password",
            preview: "Your password reset code has been sent",
            footer: "This is an automated message; please do not reply.",
        },
        // 业主令②:邮箱验证码登录。正文复用注册验证码模板(同为「验证码」语义),
        // 主题/标题按登录场景命名;默认停用由 `email_otp_login_enabled` 控制。
        (CodePurpose::Login, Locale::Zh) => MailCopy {
            subject: "【{brand}】登录验证码",
            title: "邮箱验证码登录",
            preview: "您的登录验证码已发送",
            footer: "本邮件由系统自动发送,请勿回复。",
        },
        (CodePurpose::Login, Locale::En) => MailCopy {
            subject: "Your {brand} sign-in code",
            title: "Sign in with your email",
            preview: "Your sign-in code has been sent",
            footer: "This is an automated message; please do not reply.",
        },
    }
}

// PLATINUM_V1 D12:品牌缺省单源 = settings `brand_name` 预置行(平台键,
// 迁移 1009 播种);本组件**不携带产品名知识** —— 渲染入参空/缺 = 空串渲染
// + 告警(旧行为回落产品名字面量已物理退役,PL-16)。

fn template_name(purpose: CodePurpose, locale: Locale, ext: &str) -> String {
    let stem = match purpose {
        CodePurpose::Register => "code_register",
        CodePurpose::RebindEmail => "code_rebind",
        CodePurpose::PasswordReset => "code_reset",
        // 登录码无独立内置模板:复用注册验证码正文(仅主题/标题按登录场景)。
        CodePurpose::Login => "code_register",
    };
    format!("{stem}.{}.{ext}.j2", locale.as_code())
}

// ─── 模板引擎(编译期嵌入;进程内单例)────────────────────────────────────────

static TEMPLATES: std::sync::OnceLock<minijinja::Environment<'static>> = std::sync::OnceLock::new();

fn templates() -> &'static minijinja::Environment<'static> {
    TEMPLATES.get_or_init(|| {
        let mut env = minijinja::Environment::new();
        // ORBIT_V1 修复:minijinja ≥2.x 默认按模板名扩展名启用自动转义
        // (剥掉 .j2 后 base「.html」命中 Html),导致 base 布局的
        // `{{ body_html }}` 把已渲染片段二次转义(正文呈转义源码)。
        // 内置模板为受信自有标记,显式全量关闭转义以恢复设计语义。
        env.set_auto_escape_callback(|_| minijinja::AutoEscape::None);
        macro_rules! add_theme {
            ($theme:literal; $($p:literal),* $(,)?) => {
                $(
                    env.add_template(
                        concat!($theme, "/", $p),
                        include_str!(concat!("../templates/mail/", $theme, "/", $p)),
                    )
                    .expect("embedded mail template must compile");
                )*
            };
        }
        add_theme!("classic";
            "base.html.j2",
            "code_register.zh.html.j2", "code_register.en.html.j2",
            "code_rebind.zh.html.j2", "code_rebind.en.html.j2",
            "code_reset.zh.html.j2", "code_reset.en.html.j2",
            "code_register.zh.txt.j2", "code_register.en.txt.j2",
            "code_rebind.zh.txt.j2", "code_rebind.en.txt.j2",
            "code_reset.zh.txt.j2", "code_reset.en.txt.j2");
        add_theme!("minimal";
            "base.html.j2",
            "code_register.zh.html.j2", "code_register.en.html.j2",
            "code_rebind.zh.html.j2", "code_rebind.en.html.j2",
            "code_reset.zh.html.j2", "code_reset.en.html.j2",
            "code_register.zh.txt.j2", "code_register.en.txt.j2",
            "code_rebind.zh.txt.j2", "code_rebind.en.txt.j2",
            "code_reset.zh.txt.j2", "code_reset.en.txt.j2");
        add_theme!("bold";
            "base.html.j2",
            "code_register.zh.html.j2", "code_register.en.html.j2",
            "code_rebind.zh.html.j2", "code_rebind.en.html.j2",
            "code_reset.zh.html.j2", "code_reset.en.html.j2",
            "code_register.zh.txt.j2", "code_register.en.txt.j2",
            "code_rebind.zh.txt.j2", "code_rebind.en.txt.j2",
            "code_reset.zh.txt.j2", "code_reset.en.txt.j2");
        env
    })
}

fn render(name: &str, ctx: &minijinja::Value) -> AccountResult<String> {
    templates()
        .get_template(name)
        .and_then(|t| t.render(ctx.clone()))
        .map_err(|e| AccountError::Mail(format!("render template {name}: {e}")))
}

// ─── RUTHENIUM_V1 D4/Q5(不变量 V90):邮件品牌色单点派生 ─────────────────────
// 「邮件素材的品牌色跟随系统设置」—— 惟一事实源 = `settings::KEY_BRAND_COLOR`
// (空串 = 未设置 = 出厂实测色);派生(淡支 / 反色文字)单点在本函数,
// 三主题强调位与自定义槽吃同一份上下文变量。**模板文件禁强调色 hex 字面量**
// (审计臂 RU-H8);classic/minimal 的中性灰阶是设计位,不入本派生。

/// 出厂品牌色(与 `hermes-web/src/assets/index.css` 的 `--brand` 出厂实测色同值;
/// 空设置即回落此值,与前端「恢复默认」同一终点)。
pub const MAIL_BRAND_COLOR_DEFAULT: &str = "#d34516";

/// 品牌色三支:主色 / 淡支(页底与描边,≈10% 色 + 90% 白)/ 反色文字
/// (主色面上的文字,按 WCAG 相对亮度取近黑或白)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrandPalette {
    pub color: String,
    pub soft: String,
    pub on: &'static str,
}

fn hex_channel(hex: &str, i: usize) -> Option<u8> {
    u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()
}

/// 派生单点(纯函数;非法/空输入 = 出厂色,零 panic)。
pub fn brand_palette(raw: &str) -> BrandPalette {
    let hex = raw.trim().trim_start_matches('#').to_lowercase();
    let (r, g, b) = match (
        hex_channel(&hex, 0),
        hex_channel(&hex, 2),
        hex_channel(&hex, 4),
    ) {
        (Some(r), Some(g), Some(b)) if hex.len() == 6 => (r, g, b),
        _ => {
            let d = MAIL_BRAND_COLOR_DEFAULT.trim_start_matches('#');
            (
                hex_channel(d, 0).unwrap_or(0),
                hex_channel(d, 2).unwrap_or(0),
                hex_channel(d, 4).unwrap_or(0),
            )
        }
    };
    // 淡支:向白混合 88%(对应旧 bold 主题的 indigo-50 级页底/描边观感)
    let tint = |c: u8| c as u16 + ((255 - c as u16) * 88) / 100;
    let soft = format!("#{:02x}{:02x}{:02x}", tint(r), tint(g), tint(b));
    // 反色文字:WCAG 相对亮度(线性化)0.4 为界 —— 亮主色配近黑,暗主色配白
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let l = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    let on = if l > 0.4 { "#1f2937" } else { "#ffffff" };
    BrandPalette {
        color: format!("#{r:02x}{g:02x}{b:02x}"),
        soft,
        on,
    }
}

/// 组装一封验证码邮件 —— 全系统**唯一**的组装入口。
///
/// 渲染顺序:内容片段(purpose × locale)→ 注入 base 布局(品牌头/页脚)。
/// * `brand`:展示层品牌名(CRAFT_V1 D11;空 = 空串渲染 + 告警,D12),同时用于
///   主题占位符替换与模板 brand 变量;
/// * `overlay`:ORBIT_V1 D2 逐字段合并 —— 覆盖字段用定制模板渲染,未覆盖/渲染
///   失败字段回落内置默认(subject 覆盖经 minijinja 渲染、html 覆盖为**完整文档**
///   不再注入 base 布局、txt 覆盖为完整文本正文);
/// * `theme`:GRANITE_V1 D6/D7 主题目录(回落链 = 覆盖 → 绑定主题 → classic →
///   纯文本兜底,发信永不断);
/// * `ttl_secs`:PALLADIUM_V1 D7(不变量 V76「TTL 不说谎」)**必填** —— 正文的
///   「N 分钟内有效」必须由呈现层从 settings 取值透传。旧形态此处有三枚自带
///   缺省有效期常量的包装壳,任何新调用点忘记换臂都会静默发出与库里实际过期
///   时刻不符的承诺文案;现在没有可误用的缺省臂。
#[allow(clippy::too_many_arguments)]
pub fn compose_code_mail(
    to: &str,
    code: &str,
    purpose: CodePurpose,
    locale: Locale,
    username: Option<&str>,
    brand: &str,
    overlay: Option<&SlotOverride>,
    theme: &str,
    ttl_secs: i64,
    brand_color: &str,
) -> OutgoingMail {
    // D4/V90:品牌色三支单点派生(空 = 出厂色),注入两枚 context(内置路径与
    // 自定义覆盖同吃,PALLADIUM D7′ 同一上下文契约)。
    let palette = brand_palette(brand_color);
    let copy = copy_for(purpose, locale);
    let brand = brand.trim();
    if brand.is_empty() {
        tracing::warn!("brand_name missing; rendering mail without brand");
    }
    let username_suffix = username
        .filter(|u| !u.is_empty())
        .map(|u| format!(" {u}"))
        .unwrap_or_default();
    // ZENITH_V1 D14:年份注入(UTC 年,页脚版权不再编译期硬编码;TG05/D1 走时间单源)
    let year = hermes_core_primitives::time::utc_year(hermes_core_primitives::time::now_epoch())
        .to_string();
    let ctx = minijinja::context! {
        code => code,
        ttl_minutes => locale.ttl_minutes_label(ttl_secs),
        username_suffix => username_suffix,
        lang => locale.as_code(),
        brand => brand,
        // PALLADIUM_V1 D7′:内置路径与自定义覆盖吃**同一份上下文**。自定义 html
        // 是完整文档(不经 base 注入),而「一键实例化」把 base + 片段**源文本**
        // 种入自定义集 ⇒ base 用到的 title/preview_text/footer_note/year 必须在
        // 覆盖渲染时同样可得,否则种出来的模板渲染出空标题与空页脚。
        title => copy.title,
        preview_text => copy.preview,
        footer_note => copy.footer,
        year => year,
        // D4/V90:品牌色三支(主色 / 淡支 / 主色面反色文字)
        brand_color => palette.color,
        brand_color_soft => palette.soft,
        brand_color_on => palette.on,
    };
    // 内置渲染按主题目录取模板(GRANITE_V1 D6;classic 为缺省回落)
    let builtin = |kind: &str| -> String {
        let mut name = template_name(purpose, locale, kind);
        if kind == "html" || kind == "txt" {
            name = format!("{theme}/{name}");
        }
        render(&name, &ctx).unwrap_or_else(|e| {
            tracing::error!(error = %e, theme, "themed builtin render failed; classic fallback");
            render(&template_name(purpose, locale, kind), &ctx).unwrap_or_default()
        })
    };
    let base_name = format!("{theme}/base.html.j2");
    // 主题:覆盖(渲染失败回落内置)→ 内置 {brand} 替换
    let subject = match overlay.map(|o| o.render_subject(&ctx)) {
        Some(Some(Ok(s))) => s,
        Some(Some(Err(e))) => {
            tracing::error!(error = %e, "custom mail subject render failed; built-in fallback");
            copy.subject.replace("{brand}", brand)
        }
        _ => copy.subject.replace("{brand}", brand),
    };
    // 文本正文:覆盖(渲染失败回落内置片段)→ 内置片段
    let text = match overlay.map(|o| o.render_txt(&ctx)) {
        Some(Some(Ok(t))) => t,
        Some(Some(Err(e))) => {
            tracing::error!(error = %e, "custom mail text render failed; built-in fallback");
            builtin("txt")
        }
        _ => builtin("txt"),
    };
    // HTML:覆盖完整文档(渲染失败纯文本兜底)→ 内置片段 + 主题 base 布局
    let html = match overlay.map(|o| o.render_html(&ctx)) {
        Some(Some(Ok(h))) => h,
        Some(Some(Err(e))) => {
            tracing::error!(error = %e, "custom mail html render failed; plain fallback");
            plain_fallback(&text)
        }
        _ => {
            let fragment = builtin("html");
            render(
                &base_name,
                &minijinja::context! {
                    title => copy.title,
                    preview_text => copy.preview,
                    footer_note => copy.footer,
                    lang => locale.as_code(),
                    body_html => fragment,
                    brand => brand,
                    year => year,
                    brand_color => palette.color,
                    brand_color_soft => palette.soft,
                    brand_color_on => palette.on,
                },
            )
            .unwrap_or_else(|e| {
                tracing::error!(error = %e, "mail base layout render failed; plain fallback");
                plain_fallback(&text)
            })
        }
    };
    OutgoingMail {
        to: to.to_string(),
        subject,
        html,
        text,
    }
}

/// 纯文本兜底(HTML 渲染失败时的最小可读形态)。
fn plain_fallback(text: &str) -> String {
    format!("<pre style=\"white-space:pre-wrap;\">{}</pre>", text)
}

// ─── 内置主题样例渲染(PRISM_V1 D7 治理面)───────────────────────────────────

/// 主题槽样例(查看/实例化端点的单一渲染源)。
#[derive(Debug, Clone)]
pub struct ThemeSlotSample {
    pub purpose: &'static str,
    pub locale: &'static str,
    /// 品牌替换后的主题行
    pub subject: String,
    /// 完整 HTML 文档(主题 base 布局 + 场景片段)
    pub html: String,
    /// 完整文本正文
    pub txt: String,
}

/// 以演示上下文渲染内置主题全部 6 槽(3 场景 × 双语):样例码/演示用户名/
/// 指定品牌(空 = 空串渲染,D12)/当前生效的验证码有效期。
/// 未知主题 → None(端点层 404 `theme_not_found`)。
///
/// 语义 = 主题的**真实产出形态**(用户在「查看」里所见即发送出的样子);
/// 实例化种入**不吃本函数** —— 见 [`theme_slot_sources`](PALLADIUM_V1 D7′:
/// 渲染结果里的 `{{ code }}` 已被换成演示码,种进去就是永久坏码)。
pub fn render_theme_slots(
    theme: &str,
    brand: &str,
    ttl_secs: i64,
    brand_color: &str,
) -> Option<Vec<ThemeSlotSample>> {
    if !crate::templates::BUILTIN_THEMES.contains(&theme) {
        return None;
    }
    const DEMO_CODE: &str = "123456";
    const DEMO_USER: &str = "demo";
    const DEMO_TO: &str = "demo@example.com";
    let brand = brand.trim();
    if brand.is_empty() {
        tracing::warn!("brand_name missing; rendering mail without brand");
    }
    let purposes = [
        CodePurpose::Register,
        CodePurpose::RebindEmail,
        CodePurpose::PasswordReset,
    ];
    let locales = [(Locale::Zh, "zh"), (Locale::En, "en")];
    let mut slots = Vec::with_capacity(purposes.len() * locales.len());
    for purpose in purposes {
        for (locale, locale_code) in locales {
            let mail = compose_code_mail(
                DEMO_TO,
                DEMO_CODE,
                purpose,
                locale,
                Some(DEMO_USER),
                brand,
                None,
                theme,
                ttl_secs,
                brand_color,
            );
            slots.push(ThemeSlotSample {
                purpose: purpose.as_str(),
                locale: locale_code,
                subject: mail.subject,
                html: mail.html,
                txt: mail.text,
            });
        }
    }
    Some(slots)
}

/// 主题槽**源文本**(「一键实例化」种入自定义集的唯一合法载体)。
///
/// PALLADIUM_V1 D7′ 的存在理由:旧实现把 [`render_theme_slots`] 的**渲染结果**
/// 当作源文本存进 `mail_templates` ⇒ 演示语境被永久烘焙进去 —— 验证码位变成
/// 字面量 `123456`(此后该集发出的邮件**永不含真实验证码**,用户永远无法通过
/// 验证),有效分钟数与品牌名 likewise 冻结。本函数导出的是编译期模板的原文,
/// 占位符存活,编辑者改的确实是模板本身。
///
/// 三字段形状 = 自定义集的契约:subject/txt 纯文本源,html 为**完整文档**源
/// (自定义 html 覆盖按设计绕过 base 布局,故此处把片段源文本机械替换进 base 源
/// 的 `{{ body_html }}` 位;`{{ code }}`/`{{ ttl_minutes }}`/`{{ brand }}`/
/// `{{ year }}` 等占位符全部保留,渲染上下文与内置路径同源 —— 见 compose 侧
/// V76/V77 注记)。主题的行内缩进与样式随片段一并保留。
pub fn theme_slot_sources(theme: &str) -> Option<Vec<ThemeSlotSource>> {
    if !crate::templates::BUILTIN_THEMES.contains(&theme) {
        return None;
    }
    let source_of = |name: &str| {
        templates()
            .get_template(name)
            .ok()
            .map(|t| t.source().to_string())
    };
    let purposes = [
        CodePurpose::Register,
        CodePurpose::RebindEmail,
        CodePurpose::PasswordReset,
    ];
    let locales = [(Locale::Zh, "zh"), (Locale::En, "en")];
    let base = source_of(&format!("{theme}/base.html.j2"))?;
    let mut slots = Vec::with_capacity(purposes.len() * locales.len());
    for purpose in purposes {
        for (locale, locale_code) in locales {
            let fragment = source_of(&format!(
                "{theme}/{}",
                template_name(purpose, locale, "html")
            ))?;
            let txt = source_of(&format!(
                "{theme}/{}",
                template_name(purpose, locale, "txt")
            ))?;
            slots.push(ThemeSlotSource {
                purpose: purpose.as_str(),
                locale: locale_code,
                // 内置主题行用 `{brand}`(Rust 侧替换),而覆盖主题行经 minijinja
                // 渲染 ⇒ 种入时必须换成 `{{ brand }}`,否则自定义集的主题行会字面
                // 打印 `{brand}`。
                subject: copy_for(purpose, locale)
                    .subject
                    .replace("{brand}", "{{ brand }}"),
                html: base.replace(BODY_HTML_MARK, &fragment),
                txt,
            });
        }
    }
    Some(slots)
}

/// base 布局里片段注入位的唯一标记(实例化拼文档与内置渲染共用同一约定)。
const BODY_HTML_MARK: &str = "{{ body_html }}";

/// 主题槽源文本(未渲染;占位符存活)。
#[derive(Debug, Clone)]
pub struct ThemeSlotSource {
    pub purpose: &'static str,
    pub locale: &'static str,
    pub subject: String,
    pub html: String,
    pub txt: String,
}

// ─── 实现方 ─────────────────────────────────────────────────────────────────

/// 通用发送池适配器:SMTP 传输全部由 `hermes-router-mailer::SenderPool` 承担
/// (多账号负载均衡 + failover);池空 → `AccountError::Mail("no mail sender configured")`,
/// 呈现层映射 503 `email_not_configured`。
///
/// ORBIT_V1 D2:可选模板覆盖快照(`templates::OverlayHandle`)——发送期取当前
/// 快照做逐字段合并;未装配句柄时与原行为完全一致(纯内置模板)。
pub struct PoolMailer {
    pool: std::sync::Arc<SenderPool>,
    overlay: Option<std::sync::Arc<crate::templates::OverlayHandle>>,
}

impl PoolMailer {
    pub fn new(pool: std::sync::Arc<SenderPool>) -> Self {
        Self {
            pool,
            overlay: None,
        }
    }

    /// 装配模板覆盖句柄(启动装载 + 管理端写后热重建由宿主驱动)。
    pub fn with_overlay(
        mut self,
        overlay: std::sync::Arc<crate::templates::OverlayHandle>,
    ) -> Self {
        self.overlay = Some(overlay);
        self
    }
}

#[async_trait::async_trait]
impl Mailer for PoolMailer {
    async fn send_code(
        &self,
        to: &str,
        code: &str,
        purpose: CodePurpose,
        locale: Locale,
        brand: &str,
        ttl_secs: i64,
        brand_color: &str,
    ) -> AccountResult<String> {
        // CRAFT_V1 D11:品牌名由呈现层从系统设置读取后透传(空回落缺省)
        // GRANITE_V1 D7:场景绑定解析 —— 覆盖槽位(自定义集)+ 绑定主题
        // 一次取自当前快照;回落链见 compose_code_mail。
        let map = self.overlay.as_ref().map(|h| h.current());
        let overlay = map.as_ref().and_then(|m| m.get(purpose, locale).cloned());
        let theme = map
            .as_ref()
            .map(|m| m.theme_for(purpose))
            .unwrap_or("classic");
        // D4/V90:品牌色由入队点冻结后透传(空 = 出厂色);派生单点见 brand_palette。
        let mail = compose_code_mail(
            to,
            code,
            purpose,
            locale,
            None,
            brand,
            overlay.as_ref(),
            theme,
            ttl_secs,
            brand_color,
        );
        let via = self
            .pool
            .send(mail)
            .await
            .map_err(|e| AccountError::Mail(e.to_string()))?;
        Ok(via.from_addr)
    }
}

/// 空实现(测试用;生产发送路径由呈现层 `email_enabled`/池空检查前置拦截)。
pub struct NoopMailer;

#[async_trait::async_trait]
impl Mailer for NoopMailer {
    async fn send_code(
        &self,
        _to: &str,
        _code: &str,
        _purpose: CodePurpose,
        _locale: Locale,
        _brand: &str,
        _ttl_secs: i64,
        _brand_color: &str,
    ) -> AccountResult<String> {
        tracing::info!(
            mail = "suppressed",
            "noop mailer; verification code not sent"
        );
        Ok(String::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 单测语境壳(仅本模块):把「无覆盖 / classic 主题 / 缺省有效期」三枚演示
    // 语境收在一处,让文案断言保持单行可读。生产侧**没有**这两枚壳 ——
    // `compose_code_mail` 的 overlay/theme/ttl_secs 必填(V76「TTL 不说谎」),
    // 因此任何新调用点都不可能静默带上一个与实际策略无关的有效期。
    fn compose_code_mail(
        to: &str,
        code: &str,
        purpose: CodePurpose,
        locale: Locale,
        username: Option<&str>,
        brand: &str,
    ) -> OutgoingMail {
        compose_code_mail_with(to, code, purpose, locale, username, brand, None)
    }

    fn compose_code_mail_with(
        to: &str,
        code: &str,
        purpose: CodePurpose,
        locale: Locale,
        username: Option<&str>,
        brand: &str,
        overlay: Option<&SlotOverride>,
    ) -> OutgoingMail {
        super::compose_code_mail(
            to,
            code,
            purpose,
            locale,
            username,
            brand,
            overlay,
            "classic",
            DEFAULT_CODE_TTL_SECS,
            "",
        )
    }

    /// V76「TTL 不说谎」:正文里的有效分钟数必须由传入的 `ttl_secs` 派生。
    /// 旧实现是 `&'static str` 常量 "10",管理台把 TTL 配成 60s/86400s 都不改文案。
    #[test]
    fn ttl_text_follows_the_passed_policy_not_a_constant() {
        let render = |secs: i64| {
            super::compose_code_mail(
                "a@x.com",
                "123456",
                CodePurpose::Register,
                Locale::En,
                None,
                "TestBrand",
                None,
                "classic",
                secs,
                "",
            )
            .text
        };
        assert!(
            render(1800).contains("30"),
            "30 分钟档未生效:\n{}",
            render(1800)
        );
        assert!(render(7200).contains("120"), "120 分钟档未生效");
        // 反向不变:60 秒以下不得印成「0 分钟」(谎报成已过期)
        assert!(render(30).contains("1"), "亚分钟 TTL 必须上取到 1 分钟");
    }

    /// V77「语种缺省单源」:无头/空头一律英文兜底(旧 iam 侧 `locale_of` 落 Zh,
    /// 与 `from_accept_language` 的 En 缺值构成两处缺值)。
    #[test]
    fn locale_default_is_single_valued() {
        assert_eq!(Locale::resolve(None), Locale::En);
        assert_eq!(Locale::resolve(Some("")), Locale::En);
        assert_eq!(Locale::resolve(Some("ja,ko;q=0.9")), Locale::En);
        assert_eq!(Locale::resolve(Some("zh-CN")), Locale::Zh);
    }

    /// RUTHENIUM_V1 D4(不变量 V90「邮件品牌色单点」):三支变量进渲染产物 ——
    /// 设置色直达强调位;空串 = 出厂色;非法输入派生出厂色(零 panic)。
    #[test]
    fn mail_brand_color_follows_settings() {
        let html_of = |color: &str| {
            super::compose_code_mail(
                "a@x.com",
                "123456",
                CodePurpose::Register,
                Locale::En,
                None,
                "TestBrand",
                None,
                "bold",
                DEFAULT_CODE_TTL_SECS,
                color,
            )
            .html
        };
        let custom = html_of("#0a7d34");
        assert!(custom.contains("#0a7d34"), "主色必须直达强调位:\n{custom}");
        assert!(!custom.contains("{{"), "渲染产物禁残留未求值变量: {custom}");
        // 出厂色:bold 旧靛蓝字面量必须被派生色取代(V90 反向不变)
        let factory = html_of("");
        assert!(factory.contains(super::MAIL_BRAND_COLOR_DEFAULT));
        assert!(
            !factory.contains("4f46e5"),
            "bold 主题禁残留旧硬编码强调色: {factory}"
        );
        // 派生表驱动:淡支 = 88% 向白混合;反色按线性亮度
        let p = super::brand_palette("#0a7d34");
        assert_eq!(p.color, "#0a7d34");
        assert_eq!(
            p.soft,
            format!(
                "#{:02x}{:02x}{:02x}",
                0x0a + (255 - 0x0a) * 88 / 100,
                0x7d + (255 - 0x7d) * 88 / 100,
                0x34 + (255 - 0x34) * 88 / 100
            )
        );
        assert_eq!(p.on, "#ffffff", "暗绿主色面上的文字必须取白");
        let light = super::brand_palette("#facc15");
        assert_eq!(light.on, "#1f2937", "亮黄主色面上的文字必须取近黑");
        let bad = super::brand_palette("not-a-color");
        assert_eq!(
            bad.color,
            super::MAIL_BRAND_COLOR_DEFAULT,
            "非法输入 = 出厂色"
        );
    }

    #[tokio::test]
    async fn noop_mailer_succeeds_without_side_effects() {
        let m = NoopMailer;
        let _ = m
            .send_code(
                "a@x.com",
                "123456",
                CodePurpose::Register,
                Locale::Zh,
                "TestBrand",
                DEFAULT_CODE_TTL_SECS,
                "",
            )
            .await
            .unwrap();
    }

    /// PALLADIUM_V1 D7′(不变量 V79「界面承诺必须真兑现」):**实例化种入的是
    /// 源文本,不是渲染结果**。旧实现把演示渲染产物当源存进自定义集 ⇒ 验证码位
    /// 变成字面量 `123456`、有效期与品牌冻结在种入那一刻;该集一旦生效,发出的
    /// 邮件永不含真实验证码。本用例同时验「渲染回真值」(占位符确实存活)。
    #[test]
    fn theme_slot_sources_are_live_templates_not_rendered_samples() {
        assert!(theme_slot_sources("no-such-theme").is_none());
        let slots = theme_slot_sources("classic").expect("classic 必有源文本");
        // 下限自证:3 场景 × 双语,少一枚即编辑面会缺槽
        assert_eq!(slots.len(), 6);
        let year =
            hermes_core_primitives::time::utc_year(hermes_core_primitives::time::now_epoch())
                .to_string();
        for s in &slots {
            // 源文本层:占位符在、演示语境不在
            assert!(s.txt.contains("{{ code }}"), "txt 丢了码位占位符:{}", s.txt);
            assert!(s.txt.contains("{{ ttl_minutes }}"), "txt 丢了有效期占位符");
            assert!(!s.txt.contains("123456"), "演示码被烘焙进源文本");
            assert!(!s.txt.contains("demo"), "演示用户名被烘焙进源文本");
            assert!(s.html.contains("<html"), "html 必须是完整文档源");
            assert!(!s.html.contains(BODY_HTML_MARK), "片段未被替换进 base 布局");
            assert!(s.html.contains("{{ code }}"), "html 丢了码位占位符");
            assert!(
                s.subject.contains("{{ brand }}"),
                "主题行品牌必须是 minijinja 变量:{}",
                s.subject
            );
            assert!(
                !s.subject.contains("{brand}"),
                "主题行残留 Rust 侧占位符,覆盖渲染会原样打印:{}",
                s.subject
            );
            // 渲染层:同一份上下文必须把真值灌回去(与内置路径同 ctx,见 compose)
            let slot = SlotOverride::from_sources(Some(&s.subject), Some(&s.html), Some(&s.txt));
            let ctx = minijinja::context! {
                code => "246813",
                ttl_minutes => "7",
                username_suffix => "",
                lang => s.locale,
                brand => "Acme",
                title => "T",
                preview_text => "P",
                footer_note => "F",
                year => year,
            };
            let html = slot.render_html(&ctx).unwrap().unwrap();
            assert!(html.contains("246813"), "渲染后码位未替换:\n{html}");
            assert!(html.contains("Acme"), "渲染后品牌未替换");
            assert!(html.contains(&year), "页脚年份变量未生效");
            assert!(!html.contains("123456"), "渲染结果混入演示码");
            assert_eq!(
                slot.render_subject(&ctx).unwrap().unwrap(),
                s.subject.replace("{{ brand }}", "Acme"),
                "主题行渲染只应替换品牌占位符"
            );
            assert!(
                slot.render_txt(&ctx).unwrap().unwrap().contains("246813"),
                "txt 渲染后码位未替换"
            );
        }
    }

    #[test]
    fn compose_zh_and_en_subjects_and_bodies() {
        for purpose in [
            CodePurpose::Register,
            CodePurpose::RebindEmail,
            CodePurpose::PasswordReset,
        ] {
            for locale in [Locale::Zh, Locale::En] {
                let mail = compose_code_mail(
                    "to@x.com",
                    "654321",
                    purpose,
                    locale,
                    Some("ada"),
                    "TestBrand",
                );
                assert!(!mail.subject.is_empty());
                assert!(mail.html.contains("654321"), "html must embed the code");
                assert!(mail.text.contains("654321"), "text must embed the code");
                // base 布局必须生效:品牌头 + 页脚 + 600px 表格
                assert!(mail.html.contains("TestBrand"));
                assert!(mail.html.contains("2026 TestBrand"));
                assert!(mail.html.contains("width:600px") || mail.html.contains("max-width:600px"));
                assert!(mail.html.contains("ada"), "username should appear in body");
                assert_eq!(mail.to, "to@x.com");
            }
        }
        // 主题区分场景
        let zh_reg = compose_code_mail(
            "t@x.com",
            "111111",
            CodePurpose::Register,
            Locale::Zh,
            None,
            "TestBrand",
        );
        let zh_reset = compose_code_mail(
            "t@x.com",
            "111111",
            CodePurpose::PasswordReset,
            Locale::Zh,
            None,
            "TestBrand",
        );
        assert_ne!(zh_reg.subject, zh_reset.subject);
        assert!(zh_reg.html.contains("10"));
    }

    #[test]
    fn compose_respects_custom_brand() {
        // CRAFT_V1 D11:自定义品牌贯通主题 + 模板头/页脚;空串回落缺省
        let mail = compose_code_mail(
            "t@x.com",
            "111111",
            CodePurpose::Register,
            Locale::Zh,
            None,
            "Acme Mail",
        );
        assert!(mail.subject.contains("【Acme Mail】"), "{}", mail.subject);
        assert!(mail.html.contains("Acme Mail"));
        assert!(mail.text.contains("Acme Mail"));
        // PINNACLE_V1 D1(P1 拍板)原断言 = 页脚恒写缺省品牌字面量;
        // OBSIDIAN_V2 D4(要求⑥)后令:展示层名称零硬编码、一律取内置数据 ⇒
        // 页脚署名改用 brand 变量,豁免面消失。恒定判据随之下移为
        // 「署名在位 ∧ 自定义品牌时零缺省字面量」(主题面断言不变)。
        assert!(
            !mail.subject.contains("TestBrand"),
            "自定义品牌主题不得残留缺省品牌"
        );
        assert!(
            mail.html.contains("&copy;") && !mail.html.contains("TestBrand"),
            "要求⑥:页脚版权署名在位且随品牌,零缺省字面量残留"
        );
        // PLATINUM_V1 D12:空 brand = 空串渲染 + 告警(不再回落产品名字面量)
        let fallback = compose_code_mail(
            "t@x.com",
            "111111",
            CodePurpose::Register,
            Locale::Zh,
            None,
            "  ",
        );
        assert!(fallback.subject.contains("【】"), "{}", fallback.subject);
        assert!(
            !fallback.subject.contains(concat!("Token", "Rust"))
                && !fallback.html.contains(concat!("Token", "Rust")),
            "组件不得携带产品名知识(D12/PL-16)"
        );
    }

    /// ORBIT_V1 D2:覆盖槽位逐字段合并 —— 覆盖字段用定制内容,
    /// 未覆盖字段回落内置默认。
    #[test]
    fn overlay_merges_builtin_fallback() {
        use crate::templates::SlotOverride;
        let slot = SlotOverride::from_sources(
            Some("【{{ brand }}】定制主题"),
            None,
            Some("验证码 {{ code }}(10 分钟有效)"),
        );
        let mail = compose_code_mail_with(
            "t@x.com",
            "123456",
            CodePurpose::Register,
            Locale::Zh,
            None,
            "Acme",
            Some(&slot),
        );
        // 覆盖字段生效
        assert_eq!(mail.subject, "【Acme】定制主题");
        assert!(mail.text.contains("验证码 123456"), "{}", mail.text);
        // 未覆盖 html → 回落内置(base 布局 + 品牌 + 验证码)
        assert!(mail.html.contains("123456"));
        assert!(mail.html.contains("width:600px") || mail.html.contains("max-width:600px"));
        // 覆盖 html 为完整文档 → 绕过 base 布局
        let slot2 = SlotOverride::from_sources(
            None,
            Some("<html><body><b>{{ code }}</b></body></html>"),
            None,
        );
        let mail2 = compose_code_mail_with(
            "t@x.com",
            "654321",
            CodePurpose::Register,
            Locale::Zh,
            None,
            "Acme",
            Some(&slot2),
        );
        assert!(mail2.html.starts_with("<html>"), "{}", mail2.html);
        assert!(
            !mail2.html.contains("width:600px"),
            "完整文档不走 base 布局"
        );
        assert!(mail2.html.contains("<b>654321</b>"));
        // None overlay = 纯内置(既有单测等价)
        let plain = compose_code_mail_with(
            "t@x.com",
            "111111",
            CodePurpose::Register,
            Locale::Zh,
            None,
            "TestBrand",
            None,
        );
        assert_eq!(
            plain.subject,
            compose_code_mail(
                "t@x.com",
                "111111",
                CodePurpose::Register,
                Locale::Zh,
                None,
                "TestBrand"
            )
            .subject
        );
    }

    /// ORBIT_V1 D2:覆盖模板渲染失败 → 逐字段回落内置(发信永不断)。
    #[test]
    fn compose_falls_back_builtin_on_render_failure() {
        use crate::templates::SlotOverride;
        // 运行期渲染失败:模板合法但求值报错(除零)——验证逐字段回落
        let bad = "{{ 1 // 0 }}";
        let slot = SlotOverride::from_sources(Some(bad), Some(bad), Some(bad));
        let builtin = compose_code_mail(
            "t@x.com",
            "222222",
            CodePurpose::PasswordReset,
            Locale::En,
            None,
            "Acme",
        );
        let mail = compose_code_mail_with(
            "t@x.com",
            "222222",
            CodePurpose::PasswordReset,
            Locale::En,
            None,
            "Acme",
            Some(&slot),
        );
        // 主题/文本:逐字段回落内置
        assert_eq!(mail.subject, builtin.subject, "主题回落内置");
        assert_eq!(mail.text, builtin.text, "文本回落内置");
        // HTML:覆盖渲染失败 → 纯文本兜底(ORBIT_V1 D2 语义;含验证码可读)
        assert!(mail.html.starts_with("<pre"), "{}", mail.html);
        assert!(mail.html.contains("222222"));
        assert_eq!(mail.text, builtin.text);
    }

    /// ORBIT_V1 修复回归:minijinja ≥2.x 按扩展名默认转义曾把内置片段在
    /// base 布局内二次转义 —— 内置环境必须显式关闭转义(正文为原生标记)。
    #[test]
    fn builtin_fragment_not_double_escaped_in_base_layout() {
        let mail = compose_code_mail(
            "t@x.com",
            "333333",
            CodePurpose::Register,
            Locale::En,
            Some("ada"),
            "Acme",
        );
        assert!(
            mail.html.contains("<span style=\"display:inline-block"),
            "内置片段须以原生标记注入 base 布局: {}",
            &mail.html[..mail.html.len().min(400)]
        );
        assert!(!mail.html.contains("&lt;p"), "不得出现转义后的标记");
    }

    #[test]
    fn locale_from_accept_language() {
        assert_eq!(Locale::from_accept_language("zh-CN,zh;q=0.9"), Locale::Zh);
        assert_eq!(Locale::from_accept_language("en-US,en;q=0.9"), Locale::En);
        assert_eq!(
            Locale::from_accept_language("en;q=0.8,zh-CN;q=0.9"),
            Locale::Zh
        );
        // CREST_V1 D6:非 zh 家族(ja/ko/fr 等)与空头部统一兜底英文槽
        assert_eq!(Locale::from_accept_language("ja"), Locale::En);
        assert_eq!(Locale::from_accept_language("ko-KR,ko;q=0.9"), Locale::En);
        assert_eq!(Locale::from_accept_language("fr-FR"), Locale::En);
        assert_eq!(Locale::from_accept_language(""), Locale::En);
        // zh 与英文混排且 q 更高时仍取中文
        assert_eq!(
            Locale::from_accept_language("ja;q=0.7,zh;q=0.8"),
            Locale::Zh
        );
    }

    #[test]
    fn pool_mailer_empty_pool_maps_to_mail_error() {
        // 池空 → send_code 返回 Mail 错误(呈现层映射 email_not_configured)
        let pool = std::sync::Arc::new(SenderPool::empty());
        let mailer = PoolMailer::new(pool);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(mailer.send_code(
                "a@x.com",
                "123456",
                CodePurpose::Register,
                Locale::Zh,
                "TestBrand",
                DEFAULT_CODE_TTL_SECS,
                "",
            ))
            .unwrap_err();
        assert!(matches!(err, AccountError::Mail(m) if m.contains("no mail sender")));
    }
}
