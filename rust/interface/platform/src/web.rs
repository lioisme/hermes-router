// 静态资源托管(BP 10.3):优先使用 rust-embed 内嵌的前端构建产物,
// 支持 STATIC_DIR 环境变量覆盖(开发模式);SPA history fallback;
// API 前缀绝不回退到 index.html。

use axum::extract::{Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_LANGUAGE, CONTENT_TYPE, VARY};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rand::RngCore;
use rust_embed::RustEmbed;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;
use tower_http::services::{ServeDir, ServeFile};

use crate::state::PlatformState;

// --- Embedded frontend assets (compile-time) ---

#[derive(RustEmbed)]
#[folder = "../../../webui/dist"]
struct EmbeddedAssets;

// --- SEO manifest (build-time, see hermes-web/vite.config.ts::seoManifest) ---

/// 构建期 `dist/seo-manifest.json` 的一条路由(路径 + 五语文案 + 收录闸)。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeoRoute {
    path: String,
    #[serde(default)]
    indexable: bool,
    #[serde(default)]
    public_when: Option<String>,
    #[serde(default)]
    title: HashMap<String, String>,
    #[serde(default)]
    description: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeoManifest {
    #[serde(default)]
    routes: Vec<SeoRoute>,
    #[serde(default)]
    private_prefixes: Vec<String>,
    #[serde(default)]
    known_redirects: Vec<String>,
    #[serde(default)]
    site_description: HashMap<String, String>,
}

static SEO_MANIFEST: OnceLock<Option<SeoManifest>> = OnceLock::new();

/// 内嵌清单缺失/损坏 = `None`(老构建仍可服务,只是退回通用文档头与兜底私有集合)。
fn seo_manifest() -> Option<&'static SeoManifest> {
    SEO_MANIFEST
        .get_or_init(|| {
            let asset = EmbeddedAssets::get("seo-manifest.json")?;
            serde_json::from_slice(asset.data.as_ref()).ok()
        })
        .as_ref()
}

/// 路径段通配(`:param` 吃任意非空段;`*` 吃余下全部)。
fn path_matches(pattern: &str, path: &str) -> bool {
    let a: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let b: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for (i, seg) in a.iter().enumerate() {
        if *seg == "*" {
            return true;
        }
        let Some(cur) = b.get(i) else { return false };
        if seg.starts_with(':') || seg == cur {
            continue;
        }
        return false;
    }
    a.len() == b.len()
}

fn seo_route(path: &str) -> Option<&'static SeoRoute> {
    seo_manifest()?
        .routes
        .iter()
        .find(|r| path_matches(&r.path, path))
}

/// 服务端放行判据的兜底集(dist 未含清单时仍不把真实页面判 404)。
const FALLBACK_PRIVATE_PREFIXES: [&str; 15] = [
    "/console",
    "/admin",
    "/user",
    "/keys",
    "/settings",
    "/wallet",
    "/playground",
    "/usage",
    "/billing",
    "/payments",
    "/checkout",
    "/credentials",
    "/invites",
    "/id",
    "/auth",
];

fn is_private_document_path(path: &str) -> bool {
    let matches = |p: &str| path == p || path.starts_with(&format!("{p}/"));
    match seo_manifest() {
        Some(m) => m.private_prefixes.iter().any(|p| matches(p)),
        None => FALLBACK_PRIVATE_PREFIXES.iter().any(|p| matches(p)),
    }
}

/// 文档路径是否真实存在(公开路由 ∪ 私有前缀 ∪ 书签跳转)。未知路径 = 真 404。
fn is_known_document_path(path: &str) -> bool {
    const FALLBACK_REDIRECTS: [&str; 8] = [
        "/connections",
        "/dashboard",
        "/model-vendors",
        "/logs",
        "/provider-instances",
        "/producer",
        "/upstream",
        "/platform",
    ];
    let redirect = match seo_manifest() {
        Some(m) => m.known_redirects.iter().any(|p| path_matches(p, path)),
        None => FALLBACK_REDIRECTS.iter().any(|p| path_matches(p, path)),
    };
    seo_route(path).is_some() || is_private_document_path(path) || redirect
}

fn localized<'a>(map: &'a HashMap<String, String>, lang: &str) -> Option<&'a str> {
    map.get(lang)
        .or_else(|| map.get("zh"))
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
}

/// 规范化文档路径(只由 URL path 派生;去尾斜杠,根路径保留 `/`)。
fn canonical_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 请求来源(反代头优先;host 字符收窄防属性注入)。仅用于 canonical/OG/站点地图。
fn request_origin(headers: &HeaderMap) -> String {
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim)
        .filter(|s| *s == "http" || *s == "https")
        .unwrap_or("http");
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost");
    let host: String = host
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '[' | ']'))
        .collect();
    if host.is_empty() {
        format!("{proto}://localhost")
    } else {
        format!("{proto}://{host}")
    }
}

/// Accept-Language → 五语之一(缺省 zh;不支持的语言忽略)。
fn preferred_lang(headers: &HeaderMap) -> &'static str {
    let raw = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    for part in raw.split(',') {
        let tag = part
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        match tag.split('-').next().unwrap_or("") {
            "zh" => return "zh",
            "en" => return "en",
            "ja" => return "ja",
            "ko" => return "ko",
            "pt" => return "pt",
            _ => {}
        }
    }
    "zh"
}

/// 页面标题 = `页面名 · 品牌`(未知路由/私有面 = 品牌)。
fn page_title(route: Option<&SeoRoute>, lang: &str, brand: &str) -> String {
    match route.and_then(|r| localized(&r.title, lang)) {
        Some(t) => format!("{t} · {brand}"),
        None => brand.to_string(),
    }
}

/// 文档头注入块(VANADIUM_V1 D2 / UNQUADUNIUM_V1 令①)。纯函数,测试可直接喂路由。
fn render_head(
    route: Option<&SeoRoute>,
    site_description: Option<&str>,
    path: &str,
    origin: &str,
    lang: &str,
    brand: &str,
    theme_color: &str,
) -> String {
    let brand_esc = html_escape(brand);
    let color = html_escape(theme_color);
    let title = page_title(route, lang, brand);
    let description = route
        .and_then(|r| localized(&r.description, lang))
        .or(site_description)
        .unwrap_or("self-hosted AI gateway")
        .to_string();
    let canonical = format!("{origin}{}", canonical_path(path));
    let ld = serde_json::json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebSite",
                "name": brand,
                "url": origin,
                "description": description,
            },
            {
                "@type": "Organization",
                "name": brand,
                "url": origin,
                "logo": format!("{origin}/icon-512.png"),
            },
        ],
    })
    .to_string()
    // 品牌/摘要是管理员可写文本 ⇒ JSON 内 `<` 必须转义,防 `</script>` 破块
    .replace('<', "\\u003c");
    format!(
        concat!(
            "<meta name=\"description\" content=\"{desc}\">\n",
            "    <meta name=\"theme-color\" content=\"{color}\">\n",
            "    <link rel=\"canonical\" href=\"{canonical}\">\n",
            "    <meta property=\"og:type\" content=\"website\">\n",
            "    <meta property=\"og:site_name\" content=\"{brand}\">\n",
            "    <meta property=\"og:title\" content=\"{title}\">\n",
            "    <meta property=\"og:description\" content=\"{desc}\">\n",
            "    <meta property=\"og:url\" content=\"{canonical}\">\n",
            "    <meta property=\"og:image\" content=\"{origin}/icon-512.png\">\n",
            "    <meta property=\"og:image:width\" content=\"512\">\n",
            "    <meta property=\"og:image:height\" content=\"512\">\n",
            "    <meta property=\"og:image:alt\" content=\"{brand}\">\n",
            "    <meta property=\"og:locale\" content=\"{og_locale}\">\n",
            "    <meta name=\"twitter:card\" content=\"summary\">\n",
            "    <meta name=\"twitter:title\" content=\"{title}\">\n",
            "    <meta name=\"twitter:description\" content=\"{desc}\">\n",
            "    <meta name=\"twitter:image\" content=\"{origin}/icon-512.png\">\n",
            "    <script type=\"application/ld+json\">{ld}</script>\n",
            "    <link rel=\"manifest\" href=\"/manifest.webmanifest\">\n    ",
        ),
        brand = brand_esc,
        color = color,
        title = html_escape(&title),
        desc = html_escape(&description),
        canonical = html_escape(&canonical),
        origin = html_escape(origin),
        og_locale = og_locale(lang),
        ld = ld,
    )
}

fn document_head(path: &str, origin: &str, lang: &str, brand: &str, theme_color: &str) -> String {
    let site = seo_manifest().and_then(|m| localized(&m.site_description, lang));
    render_head(
        seo_route(path),
        site,
        path,
        origin,
        lang,
        brand,
        theme_color,
    )
}

/// 五语 → Open Graph locale(下划线形态;与 `document_lang` 同源)。
fn og_locale(lang: &str) -> &'static str {
    match lang {
        "zh" => "zh_CN",
        "ja" => "ja_JP",
        "ko" => "ko_KR",
        "pt" => "pt_PT",
        _ => "en_US",
    }
}

/// 五语 → BCP-47 文档语言(与 `hermes-web/src/locales/langs.ts::DOCUMENT_LANGS` 同值)。
fn document_lang(lang: &str) -> &'static str {
    match lang {
        "en" => "en",
        "ja" => "ja",
        "ko" => "ko",
        "pt" => "pt-PT",
        _ => "zh-CN",
    }
}

/// 把 `<html lang>` 换成协商语言(爬虫不执行首帧脚本,服务端必须给对)。
fn inject_html_lang(text: &str, lang: &str) -> String {
    let Some(start) = text.find("<html") else {
        return text.to_string();
    };
    let Some(rel_end) = text[start..].find('>') else {
        return text.to_string();
    };
    let end = start + rel_end + 1;
    let tag = &text[start..end];
    let new_tag = if let Some(lpos) = tag.find("lang=\"") {
        let value_start = lpos + "lang=\"".len();
        match tag[value_start..].find('"') {
            Some(vrel) => {
                let value_end = value_start + vrel;
                format!(
                    "{}lang=\"{}\"{}",
                    &tag[..lpos],
                    document_lang(lang),
                    &tag[value_end + 1..]
                )
            }
            None => tag.to_string(),
        }
    } else {
        format!(
            "<html lang=\"{}\"{}",
            document_lang(lang),
            &tag["<html".len()..]
        )
    };
    format!("{}{}{}", &text[..start], new_tag, &text[end..])
}

/// 把静态 `<title>` 换成页面真名 + 品牌,并在首帧锚点前插入文档头。纯函数便于单测。
fn inject_document_head(
    html: &[u8],
    path: &str,
    origin: &str,
    lang: &str,
    brand: &str,
    theme_color: &str,
) -> String {
    let text = String::from_utf8_lossy(html).into_owned();
    let head = document_head(path, origin, lang, brand, theme_color);
    let route_title = page_title(seo_route(path), lang, brand);
    // ① 标题:构建期是 `Loading…`(V22 零字面量),运行期由服务端补真名
    let text = match (text.find("<title>"), text.find("</title>")) {
        (Some(a), Some(b)) if b > a => {
            format!(
                "{}<title>{}</title>{}",
                &text[..a],
                html_escape(&route_title),
                // 切片长度必须 == "</title>".len():少切一字节会把 `>` 落成正文里的
                // 游离文本节点 ⇒ 它撑出一个行盒,整页下移 24px(v01 视觉基线照出)
                &text[b + "</title>".len()..]
            )
        }
        _ => text,
    };
    // ② meta 块:插在首帧腿之前(锚点缺失时退回 `</head>` 前,绝不静默丢块)
    let anchor = "<!--first-frame-->";
    let text = match text.find(anchor) {
        Some(i) => format!("{}{}{}", &text[..i], head, &text[i..]),
        None => match text.find("</head>") {
            Some(i) => format!("{}{}{}", &text[..i], head, &text[i..]),
            None => text,
        },
    };
    inject_html_lang(&text, lang)
}

fn embedded_content_type(path: &str) -> String {
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string()
}

/// 从内嵌资源提供文件。
///
/// STACK_V1 AU-01:`index.html` **不**在此列 —— 它是文档,必须经 `spa_document`
/// 走「script nonce + CSP」那条腿;否则直连 `/index.html` 会得到一份无 CSP 的副本
/// (同源两份真相 = 门禁看不见的那一类)。
fn serve_embedded(path: &str) -> Option<Response> {
    if path == "index.html" {
        return None;
    }
    let asset = EmbeddedAssets::get(path)?;
    let mime = embedded_content_type(path);
    Some(([(header::CONTENT_TYPE, mime.as_str())], asset.data.to_vec()).into_response())
}

/// 每请求新生的一次性 script nonce(OsRng 128-bit,base64url 无填充)。
fn document_nonce() -> String {
    use base64::Engine as _;
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// 文档 CSP(STACK_V1 AU-01)。逐directive理由:
/// - `script-src 'self' 'nonce-…'`:`index.html` 的内联首帧腿(主题/品牌零闪烁双闸,
///   历次业主硬门)在 CSP 下**必须**带 nonce,否则首帧脚本被拦 = 闪白/闪厂牌名回归;
///   nonce 每请求新生 ⇒ 注入型脚本无法执行(本站主防线)。
///   ⚠ `'self'` 一支不可省:Vite 路由懒载经 `import()` 注入的 chunk **不继承文档
///   nonce**(CSP 只对静态声明的 element 应用 nonce),实测只写 nonce 时
///   `/assets/charts-*.js` 被拦 ⇒ `#app` 恒空 = 全站白屏(e2e 184 例同因红)。
///   内联防护不因此变弱:CSP3 下源列含 nonce/hash 时 `'self'` 永不放行内联脚本。
/// - `connect-src` 放开 http/https 是**刻意**取舍:`/keys` 的线路测速按 V59/RHODIUM D7
///   就是跨源打登记线路的 `/health`,收到 `'self'` 会把已交付功能打断。
/// - `object-src 'none'` / `base-uri 'self'` / `form-action 'self'` /
///   `frame-ancestors 'none'`:点击劫持、`<base>` 劫持、表单劫持四钉;
///   `frame-ancestors` 在 `<meta>` 里会被忽略 ⇒ 必须走响应头。
/// - `style-src 'unsafe-inline'`:reka/unovis/活跃度网格按官方形态写元素内联样式,
///   收紧即打断(实测形态,不是偏好)。
fn csp_document(nonce: &str) -> String {
    // UNTRISEPTIUM_V1 令⑫曾为 shields.io 徽标放行 img-src;UNPENTENNIUM D2(令②)
    // 徽标本地化后收口。UNHEXTRIUM_V1 W1(令①)按最新令回归标准 shields 静态徽标
    // ⇒ 重新放行 img.shields.io(不依赖 GitHub API 与脚本,仅图片)。
    // UNQUADNILIUM_V1 令④追补:领取额度的人机验证窗口要加载**阿里云官方滑块
    // SDK**(o.alicdn.com,SDK 自身还会再拉 *.alicdn.com 资源)⇒ script-src/img-src
    // 放行该域族(connect-src 已有 https: 覆盖其上报)。上游实测:CSP 不放行时
    // 验证码静默加载失败。
    // UNPENTENNIUM D1(令①):Telegram Login Widget(官方脚本 telegram.org +
    // 授权 iframe oauth.telegram.org)⇒ script-src 放行脚本域、frame-src 放行
    // 授权窗域(CSP 不放行时 widget 静默不渲染,与滑块 SDK 同律)。
    format!(
        "default-src 'self'; script-src 'self' 'nonce-{nonce}' https://o.alicdn.com https://*.alicdn.com https://telegram.org; \
         style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob: https://*.alicdn.com https://img.shields.io; font-src 'self'; \
         connect-src 'self' https: http:; \
         frame-src https://oauth.telegram.org; \
         object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
    )
}

/// 给文档里每一枚 `<script>` 挂上一次性 nonce(纯函数,便于单测)。
fn inject_nonce(html: &[u8], nonce: &str) -> String {
    String::from_utf8_lossy(html)
        .replace("<script ", &format!("<script nonce=\"{nonce}\" "))
        .replace("<script>", &format!("<script nonce=\"{nonce}\">"))
}

/// HTML 文本转义(属性与文本节点通用)。
///
/// 品牌名是**管理员可写**的字符串(`PUT /admin/settings`),它会进 `<title>` 与
/// `content` 属性 ⇒ 文档腿是信任边界,不转义 = 存储型 XSS 的直道。
fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Web App Manifest(VANADIUM_V1 D2):**运行期端点**,零 dist 静态文件。
///
/// 静态清单必须硬编码 `name`(IRIDIUM D12 据此否做过它)⇒ 改由本函数按
/// `settings.brand_name/brand_color` 现场产出:PWA 安装面板、安卓收藏、
/// 爬虫读图标三条腿都拿到**当前品牌**,而构建产物仍零厂牌名。
pub fn manifest_json(brand: &str, theme_color: &str, site_icon_url: &str) -> String {
    let icon = |src: &str, size: &str, purpose: &str| serde_json::json!({ "src": format!("/{src}"), "sizes": size, "type": "image/png", "purpose": purpose });
    // PROTACTINIUM_V1 D9(令⑩):站点图标(`site_avatar_url`,管理员可配)在位 ⇒
    // PWA 图标**随动**(首枚;尺寸声明 "any" —— 服务端不猜位图尺寸;格式按扩展名
    // 推导)。出厂 PNG 阵列保留其后(安装面兜底);未设置 = 纯出厂(与 favicon
    // 运行时覆写同律:site_avatar_url 只换「站点图标」,项目图标/icon-*.png
    // 资产本体零动 —— 名称已分治,图标自此分治)。
    let raw = site_icon_url.trim();
    let site_icon = if raw.is_empty() {
        None
    } else {
        let lower = raw.to_ascii_lowercase();
        let mime = if lower.ends_with(".svg") {
            "image/svg+xml"
        } else if lower.ends_with(".png") {
            "image/png"
        } else {
            "image/x-icon"
        };
        Some(serde_json::json!({
            "src": raw,
            "sizes": "any",
            "type": mime,
            "purpose": "any",
        }))
    };
    let mut icons = Vec::new();
    if let Some(i) = site_icon {
        icons.push(i);
    }
    icons.extend([
        icon("icon-192.png", "192x192", "any"),
        icon("icon-192.png", "192x192", "maskable"),
        icon("icon-512.png", "512x512", "any"),
        icon("icon-512-maskable.png", "512x512", "maskable"),
        icon("icon-touch.png", "180x180", "any"),
        icon("icon-32.png", "32x32", "any"),
    ]);
    // serde_json 产出 ⇒ 品牌名里的引号/反斜杠由序列化器负责,文档腿零手搓转义
    serde_json::json!({
        "name": brand,
        "short_name": brand.chars().take(12).collect::<String>(),
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "background_color": theme_color,
        "theme_color": theme_color,
        "icons": icons,
    })
    .to_string()
}

/// robots.txt(UNQUADUNIUM_V1 令①):私有面与站点地图**同源**于构建期路由清单。
/// 私有路径同时经 `X-Robots-Tag` 响应头兜底(SPA 客户端路由看不到静态规则)。
pub fn robots_txt(origin: &str) -> String {
    let mut out = String::from("User-agent: *\n");
    match seo_manifest() {
        Some(m) => {
            for p in &m.private_prefixes {
                out.push_str(&format!("Disallow: {p}\n"));
            }
        }
        None => {
            for p in FALLBACK_PRIVATE_PREFIXES {
                out.push_str(&format!("Disallow: {p}\n"));
            }
        }
    }
    out.push_str("Allow: /\n");
    out.push_str(&format!("Sitemap: {origin}/sitemap.xml\n"));
    out
}

/// 文档响应:注入 nonce + CSP 头。dev 模式(`STATIC_DIR` 覆盖)走 ServeDir,不加 CSP
/// —— 那是本地热更新通道,产物与内嵌件不同形,由 `npm run dev` 自管。
/// 文档响应:注入 nonce + CSP + 按路径文档头。dev 模式(`STATIC_DIR` 覆盖)也走
/// 本函数(文档腿两形同源;资产仍由 ServeDir 直出)。
fn spa_document(
    html: &[u8],
    path: &str,
    origin: &str,
    lang: &str,
    brand: &str,
    theme_color: &str,
) -> Response {
    let nonce = document_nonce();
    let body = inject_document_head(
        inject_nonce(html, &nonce).as_bytes(),
        path,
        origin,
        lang,
        brand,
        theme_color,
    );
    let len = body.len();
    let csp = csp_document(&nonce);
    let mut res = (
        [
            (CONTENT_TYPE, "text/html; charset=utf-8"),
            (
                HeaderName::from_static("content-security-policy"),
                csp.as_str(),
            ),
        ],
        body,
    )
        .into_response();
    // 长度随注入而变(nonce 属性每枚 30 字节)⇒ 必须重算,否则 504/截断
    res.headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    res
}

/// 资产路径(缺失时必须是真 404,不得回落 HTML —— 否则爬虫把 JS/CSS 404 当页面)。
fn is_asset_path(path: &str) -> bool {
    path.starts_with("/assets/")
        || path
            .rsplit('/')
            .next()
            .map(|last| last.contains('.'))
            .unwrap_or(false)
}

fn plain_not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(CONTENT_TYPE, "text/plain; charset=utf-8")],
        "not found",
    )
        .into_response()
}

/// 文档壳响应(内嵌与 dev 文件系统两腿共用):已知路径 200、未知路径 404、私有面 noindex。
fn document_from_bytes(
    html: &[u8],
    path: &str,
    origin: &str,
    lang: &str,
    brand: &str,
    theme_color: &str,
) -> Response {
    let canonical = canonical_path(path);
    let known = is_known_document_path(&canonical);
    let indexable = seo_route(&canonical).is_some_and(|r| r.indexable);
    let mut resp = spa_document(html, &canonical, origin, lang, brand, theme_color);
    // 文档内容按 Accept-Language 协商 ⇒ 缓存必须按该请求头分流,并声明实际语言。
    resp.headers_mut()
        .insert(VARY, HeaderValue::from_static("Accept-Language"));
    if let Ok(v) = HeaderValue::from_str(document_lang(lang)) {
        resp.headers_mut().insert(CONTENT_LANGUAGE, v);
    }
    if !known || !indexable || is_private_document_path(&canonical) {
        // 治理面 / 登录注册族 / 未知路径不进索引(响应头形态对 SPA 客户端路由也成立)
        resp.headers_mut().insert(
            HeaderName::from_static("x-robots-tag"),
            HeaderValue::from_static("noindex, nofollow"),
        );
    }
    if !known {
        *resp.status_mut() = StatusCode::NOT_FOUND;
    }
    resp
}

/// SPA fallback:内嵌资源 → 已知文档路径(200 壳 + 按路径头) → 未知路径(404 壳)。
fn embedded_spa_fallback(
    path: &str,
    brand: &str,
    theme_color: &str,
    origin: &str,
    lang: &str,
) -> Response {
    // `path` 带前导 `/`(私有路径判定按它);内嵌资产键不带(查表按它)。
    if let Some(resp) = serve_embedded(path.trim_start_matches('/')) {
        return resp;
    }
    if is_asset_path(path) {
        return plain_not_found();
    }
    // 构建期预渲染快照(`dist/home.snapshot.html` / `dist/<route>.snapshot.html`)
    // ⇒ 仍走文档腿(非 raw 静态件):爬虫拿到正文,运行时仍由 Vue 挂载接管。
    // 快照**不覆盖 index.html**(静态壳零品牌字面量,OV2-06b)。
    let key = path.trim_start_matches('/');
    let snapshot = if key.is_empty() {
        "home.snapshot.html".to_string()
    } else {
        format!("{}.snapshot.html", key.replace('/', "-"))
    };
    if let Some(doc) = EmbeddedAssets::get(&snapshot) {
        return document_from_bytes(&doc.data, path, origin, lang, brand, theme_color);
    }
    // 未预渲染路由一律用干净壳(防数据页/登录页拿到门户正文 = 软重复内容)。
    if let Some(doc) = EmbeddedAssets::get("index.html") {
        return document_from_bytes(&doc.data, path, origin, lang, brand, theme_color);
    }
    not_found_json()
}

/// 品牌与主题色读口(与 `/public/config` 同一单源;DB 故障 fail-open 到出厂值,
/// 文档腿不得因为读设置失败而 500 —— 首屏比品牌更重要)。
async fn document_brand_context(app: &PlatformState) -> (String, String) {
    let brand = crate::db::settings::brand_name(&app.pool)
        .await
        .unwrap_or_else(|_| hermes_router_account::settings::BRAND_NAME_SEED.to_string());
    let color = crate::db::settings::brand_color(&app.pool)
        .await
        .unwrap_or_default();
    let palette = hermes_router_account::mailer::brand_palette(&color);
    (brand, palette.color)
}

/// GET /manifest.webmanifest(匿名;运行期生成,见 [`manifest_json`])。
pub async fn manifest_endpoint(State(app): State<PlatformState>) -> Response {
    let (brand, color) = document_brand_context(&app).await;
    // PROTACTINIUM_V1 D9(令⑩):站点图标随动(读失败 = 出厂;文档腿 fail-open 同律)
    let site_icon = crate::db::settings::site_avatar_url(&app.pool)
        .await
        .unwrap_or_default();
    (
        [(CONTENT_TYPE, "application/manifest+json; charset=utf-8")],
        manifest_json(&brand, &color, &site_icon),
    )
        .into_response()
}

/// GET /robots.txt(匿名;UNQUADUNIUM_V1 令①:私有面与 Sitemap 均运行期派生)。
pub async fn robots_endpoint(headers: HeaderMap) -> Response {
    let origin = request_origin(&headers);
    (
        [(CONTENT_TYPE, "text/plain; charset=utf-8")],
        robots_txt(&origin),
    )
        .into_response()
}

/// GET /sitemap.xml(匿名):仅列可索引且当前开放的公开面。
pub async fn sitemap_endpoint(State(app): State<PlatformState>, headers: HeaderMap) -> Response {
    let origin = request_origin(&headers);
    let models = crate::db::settings::models_public(&app.pool)
        .await
        .unwrap_or(true);
    let ecosystem = crate::db::settings::ecosystem_public(&app.pool)
        .await
        .unwrap_or(true);
    let rankings = crate::db::settings::rankings_public(&app.pool)
        .await
        .unwrap_or(true);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    if let Some(m) = seo_manifest() {
        for r in &m.routes {
            if !r.indexable {
                continue;
            }
            let open = match r.public_when.as_deref() {
                Some("models_public") => models,
                Some("ecosystem_public") => ecosystem,
                Some("rankings_public") => rankings,
                _ => true,
            };
            if open {
                xml.push_str(&format!(
                    "  <url><loc>{}</loc></url>\n",
                    html_escape(&format!("{origin}{}", canonical_path(&r.path)))
                ));
            }
        }
    }
    xml.push_str("</urlset>\n");
    ([(CONTENT_TYPE, "application/xml; charset=utf-8")], xml).into_response()
}

// --- Filesystem SPA (STATIC_DIR override for development) ---

pub type SpaService = ServeDir<ServeFile>;

/// 构建静态服务(带 index.html SPA fallback)。
pub fn spa_service(static_dir: &str) -> SpaService {
    let index = std::path::Path::new(static_dir).join("index.html");
    ServeDir::new(static_dir).fallback(ServeFile::new(index))
}

/// 兜底 handler:API 前缀返回契约 JSON 404,其余交给静态服务/SPA fallback。
pub async fn serve_or_spa(State(app): State<PlatformState>, req: Request) -> Response {
    use tower::ServiceExt;
    let path = req.uri().path().to_string();
    if is_api_path(&path) {
        return not_found_json();
    }
    // OGANESSON_V1 T2.4:内嵌前端停用 ⇒ 文档腿统一 JSON 404(不暴露 SPA)。
    if !app.config.webui_enabled {
        return not_found_json();
    }
    // UNQUADUNIUM_V1 令①:canonical/OG/语言协商要读请求头(消费前取出,dev 腿仍可 oneshot)
    let origin = request_origin(req.headers());
    let lang = preferred_lang(req.headers());
    // 1) 开发模式:STATIC_DIR 文件系统覆盖 —— 文档腿同样注入(资产仍走 ServeDir)
    if let Some(spa) = &app.spa {
        if !is_asset_path(&path) {
            let index = std::path::Path::new(&app.config.static_dir).join("index.html");
            if let Ok(bytes) = std::fs::read(&index) {
                let (brand, color) = document_brand_context(&app).await;
                return document_from_bytes(&bytes, &path, &origin, lang, &brand, &color);
            }
        }
        return spa
            .clone()
            .oneshot(req)
            .await
            .unwrap()
            .map(axum::body::Body::new);
    }
    // 2) 生产模式:内嵌资源
    let (brand, color) = document_brand_context(&app).await;
    embedded_spa_fallback(&path, &brand, &color, &origin, lang)
}

/// API 域永不回退到 SPA。
/// AURORA_V1 例外:精确 `/auth` 是前端 OAuth 回调页(SPA 路由),GitHub 免配置
/// `redirect_uri` 时把浏览器原样带回登记的回调 `{origin}/auth?code=..&state=..`;
/// 仅 `/auth/` 子路径仍属身份 API 域。
pub(crate) fn is_api_path(path: &str) -> bool {
    // BISMUTH_V1:`/payments/notify` 入表 = 回调族未知子路径回 JSON 404 而非
    // SPA HTML 200(PSP 会把 HTML 200 当未确认 ⇒ 重试风暴,任务书 V-004);
    // `/payments/{no}` 结果页属文档腿,精确路由注册不受本前缀影响
    let prefixes = [
        "/api",
        "/v1",
        "/auth",
        "/admin",
        "/health",
        "/metrics",
        "/payments/notify",
    ];
    prefixes.iter().any(|p| {
        if *p == "/auth" {
            path.starts_with("/auth/")
        } else {
            path == *p || path.starts_with(&format!("{p}/"))
        }
    })
}

pub(crate) fn not_found_json() -> Response {
    (
        StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({
            "error": {
                "message": "endpoint not found",
                "type": "invalid_request_error",
                "param": null,
                "code": null,
            }
        })),
    )
        .into_response()
}

/// 内嵌前端是否就绪(供 /health 检查)。
pub fn embedded_index_exists() -> bool {
    EmbeddedAssets::get("index.html").is_some()
}

/// 安全响应头 + 静态资源缓存策略中间件(BP §11)。
/// 内容哈希资源(/assets/*)长缓存;HTML 等不缓存;全局 nosniff/DENY。
pub async fn security_headers(request: Request, next: Next) -> Response {
    let is_asset = request.uri().path().starts_with("/assets/");
    let mut res = next.run(request).await;
    let has_content_type = res.headers().contains_key(CONTENT_TYPE);
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if is_asset && has_content_type {
        headers.insert(
            CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    } else if !is_asset {
        headers.insert(
            CACHE_CONTROL,
            HeaderValue::from_static("no-store, must-revalidate"),
        );
        // INDIUM_V1 D5(不变量 V214,R3):向任何 nginx/openresty 系反代声明
        // 「本响应不得被代理缓冲」——nginx/openresty 公开文档机制,应用自宣,
        // 部署侧不改配置即生效。现网实测边缘未关 `proxy_buffering`(SSE 被按
        // 缓冲块憋住)且默认 `proxy_read_timeout=60s` 把零字节流切成
        // 「client_disconnected」(取证 §2.4 R-3)。响应头在此**唯一**声明,
        // 腿侧不得重复(V214)。
        headers.insert(
            header::HeaderName::from_static("x-accel-buffering"),
            HeaderValue::from_static("no"),
        );
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VANADIUM_V1 D2(V112):文档头注入 = 标题真名 + meta 块,且**零厂牌名字面量**在产物里。
    #[test]
    fn document_head_replaces_title_and_inserts_meta() {
        let html =
            "<html><head><title>Loading…</title><!--first-frame--></head><body></body></html>";
        // 非清单路径 ⇒ 标题回落品牌(测试不依赖 dist 里是否含 seo-manifest.json)
        let out = inject_document_head(
            html.as_bytes(),
            "/__seo_unknown__",
            "https://gw.test",
            "zh",
            "Acme Gateway",
            "#d34516",
        );
        assert!(out.contains("<title>Acme Gateway</title>"), "{out}");
        assert!(!out.contains("Loading"), "静态缺省标题必须被替换: {out}");
        assert!(
            out.contains("name=\"theme-color\" content=\"#d34516\""),
            "{out}"
        );
        assert!(
            out.contains("rel=\"manifest\" href=\"/manifest.webmanifest\""),
            "{out}"
        );
        assert!(out.contains("name=\"description\""), "{out}");
        assert!(
            out.contains("rel=\"canonical\" href=\"https://gw.test/__seo_unknown__\""),
            "{out}"
        );
        // meta 块落在首帧腿之前(顺序即语义:脚本要能读到已就位的标题)
        assert!(out.find("theme-color").unwrap() < out.find("<!--first-frame-->").unwrap());
    }

    /// 品牌名是管理员可写串 ⇒ 文档腿必须转义(信任边界,非风格)。
    #[test]
    fn document_head_escapes_brand() {
        let out = inject_document_head(
            b"<head><title>t</title></head>",
            "/__seo_unknown__",
            "https://gw.test",
            "zh",
            "<script>alert(1)</script>\"x",
            "#fff",
        );
        assert!(!out.contains("<script>alert"), "{out}");
        assert!(out.contains("&lt;script&gt;"), "{out}");
        assert!(out.contains("&quot;x"), "{out}");
    }

    fn fixture_route() -> SeoRoute {
        SeoRoute {
            path: "/models".into(),
            indexable: true,
            public_when: Some("models_public".into()),
            title: HashMap::from([
                ("zh".to_string(), "模型目录".to_string()),
                ("en".to_string(), "Models".to_string()),
            ]),
            description: HashMap::from([("zh".to_string(), "浏览可用模型".to_string())]),
        }
    }

    /// 令①:标题/摘要/canonical/OG 按路径与语言取值(OG 用标准 property=)。
    #[test]
    fn document_head_is_route_and_language_aware() {
        let out = render_head(
            Some(&fixture_route()),
            Some("站点摘要"),
            "/models",
            "https://gw.test",
            "en",
            "Acme",
            "#000",
        );
        assert_eq!(
            page_title(Some(&fixture_route()), "en", "Acme"),
            "Models · Acme"
        );
        assert_eq!(page_title(None, "en", "Acme"), "Acme");
        assert!(
            out.contains("property=\"og:title\" content=\"Models · Acme\""),
            "{out}"
        );
        assert!(
            out.contains("name=\"description\" content=\"浏览可用模型\""),
            "缺 en 摘要 ⇒ 回落 zh 摘要(禁空描述): {out}"
        );
        assert!(
            out.contains("property=\"og:url\" content=\"https://gw.test/models\""),
            "{out}"
        );
        assert!(out.contains("application/ld+json"), "{out}");
        assert!(out.contains("\"@type\":\"WebSite\""), "{out}");
    }

    /// JSON-LD 是 `<script>` 数据块 ⇒ 管理员写 `</script>` 不得破块。
    #[test]
    fn document_head_escapes_json_ld_breakout() {
        let out = render_head(
            None,
            None,
            "/",
            "https://gw.test",
            "zh",
            "Acme</script><script>alert(1)</script>",
            "#000",
        );
        assert!(!out.contains("</script><script>alert"), "{out}");
        assert!(out.contains("\\u003c/script"), "{out}");
    }

    #[test]
    fn path_patterns_match_params_and_wildcards() {
        assert!(path_matches("/id/:username", "/id/alice"));
        assert!(path_matches("/invite/:invite", "/invite/ABC"));
        assert!(!path_matches("/id/:username", "/id"));
        assert!(!path_matches("/id/:username", "/id/alice/extra"));
        assert!(path_matches("/console/*", "/console/users/1"));
        assert!(path_matches("/", "/"));
    }

    #[test]
    fn html_lang_follows_negotiated_language() {
        let out = inject_html_lang("<html lang=\"zh-CN\"><head></head></html>", "ja");
        assert!(out.contains("<html lang=\"ja\">"), "{out}");
        let out = inject_html_lang("<html><head></head></html>", "pt");
        assert!(out.contains("<html lang=\"pt-PT\">"), "{out}");
        let out = inject_html_lang("<html lang=\"en\"><head></head></html>", "zh");
        assert!(out.contains("<html lang=\"zh-CN\">"), "{out}");
    }

    #[test]
    fn canonical_path_drops_trailing_slash_only() {
        assert_eq!(canonical_path("/models/"), "/models");
        assert_eq!(canonical_path("/"), "/");
        assert_eq!(canonical_path("///"), "/");
    }

    #[test]
    fn origin_and_language_come_from_headers() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("gw.test:8443"));
        h.insert(
            HeaderName::from_static("x-forwarded-proto"),
            HeaderValue::from_static("https"),
        );
        assert_eq!(request_origin(&h), "https://gw.test:8443");

        let mut h = HeaderMap::new();
        h.insert(
            header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("ja-JP,ja;q=0.9,en;q=0.5"),
        );
        assert_eq!(preferred_lang(&h), "ja");
        assert_eq!(preferred_lang(&HeaderMap::new()), "zh");
    }

    #[test]
    fn manifest_is_valid_json_with_both_icon_purposes() {
        let raw = manifest_json("Acme \"Q\" Gateway", "#ef6c33", "");
        let v: serde_json::Value =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{raw}: {e}"));
        assert_eq!(v["name"], "Acme \"Q\" Gateway", "序列化器负责转义");
        assert_eq!(v["start_url"], "/");
        let icons = v["icons"].as_array().unwrap();
        assert_eq!(icons.len(), 6);
        let purposes: Vec<&str> = icons
            .iter()
            .map(|i| i["purpose"].as_str().unwrap())
            .collect();
        assert!(
            purposes.contains(&"any") && purposes.contains(&"maskable"),
            "{purposes:?}"
        );
        // 512 与 192 双档必在册(爬虫与安装面板的最低要求)
        let sizes: Vec<&str> = icons.iter().map(|i| i["sizes"].as_str().unwrap()).collect();
        for want in ["192x192", "512x512", "32x32", "180x180"] {
            assert!(sizes.contains(&want), "{sizes:?} 缺 {want}");
        }
    }

    /// PROTACTINIUM_V1 D9(令⑩):站点图标在位 ⇒ PWA 图标首枚随动;未设置 = 纯出厂。
    #[test]
    fn manifest_icons_follow_site_icon_when_set() {
        let with = manifest_json("Acme", "#ef6c33", "/site-icon.svg");
        let v: serde_json::Value = serde_json::from_str(&with).unwrap();
        let icons = v["icons"].as_array().unwrap();
        assert_eq!(icons.len(), 7);
        assert_eq!(icons[0]["src"], "/site-icon.svg");
        assert_eq!(icons[0]["type"], "image/svg+xml");
        assert_eq!(icons[0]["sizes"], "any");

        let without = manifest_json("Acme", "#ef6c33", "   ");
        let v2: serde_json::Value = serde_json::from_str(&without).unwrap();
        let icons2 = v2["icons"].as_array().unwrap();
        assert_eq!(icons2.len(), 6);
        assert_eq!(icons2[0]["src"], "/icon-192.png");
    }

    /// 治理面不得进索引:路径判定 + robots 规则文本双向对账。
    #[test]
    fn private_paths_are_disallowed_in_robots_and_flagged() {
        for p in [
            "/console/users",
            "/admin/x",
            "/user/7",
            "/keys",
            "/settings",
            "/wallet",
            "/playground",
            "/billing",
            "/credentials/3",
            "/id/alice",
            "/payments/topup-1",
        ] {
            assert!(is_private_document_path(p), "{p} 必须判私有");
        }
        for p in ["/", "/login", "/register", "/plans", "/invite/ABCDE"] {
            assert!(!is_private_document_path(p), "{p} 属公开面");
        }
        let robots = robots_txt("https://gw.test");
        for p in [
            "/console",
            "/admin",
            "/keys",
            "/settings",
            "/wallet",
            "/playground",
            "/billing",
            "/credentials",
            "/id",
            "/user",
        ] {
            assert!(
                robots.contains(&format!("Disallow: {p}\n")),
                "robots 缺 {p}: {robots}"
            );
        }
        assert!(
            robots.contains("Sitemap: https://gw.test/sitemap.xml"),
            "{robots}"
        );
    }

    #[test]
    fn api_paths_never_fall_back_to_spa() {
        assert!(is_api_path("/api/x"));
        assert!(is_api_path("/v1/chat/completions"));
        assert!(is_api_path("/auth/login"));
        // N5 呈现层具名禁令:路径用中性提供方 ID 断言,不写具体厂商名。
        assert!(is_api_path("/auth/oauth/example/callback"));
        assert!(is_api_path("/admin/plans"));
        assert!(is_api_path("/health"));
        assert!(!is_api_path("/dashboard"));
        assert!(!is_api_path("/assets/index.js"));
    }

    #[test]
    fn exact_auth_serves_spa() {
        // AURORA_V1:OAuth 回调页(GitHub 免配置 redirect_uri 兜底回调)。
        assert!(!is_api_path("/auth"));
    }

    #[test]
    fn embedded_index_available() {
        assert!(embedded_index_exists());
    }

    // ---- STACK_V1 AU-01:文档 CSP + 每请求 script nonce ----

    #[test]
    fn nonce_lands_on_every_script_tag() {
        let html =
            b"<script>var a=1</script><script type=\"module\" src=\"/assets/x.js\"></script>";
        let out = inject_nonce(html, "NONCE");
        assert_eq!(out.matches("nonce=\"NONCE\"").count(), 2);
        assert!(!out.contains("<script>"), "裸内联腿必须被挂上 nonce");
        assert!(
            !out.contains("<script type=\"module\" src")
                || out.contains("<script nonce=\"NONCE\" type=\"module\" src")
        );
    }

    #[test]
    fn csp_pins_the_document_directives() {
        let csp = csp_document("N1");
        for needle in [
            "default-src 'self'",
            // `'self'` 与 nonce **同时**在位:少前者 = Vite 懒载 chunk 被拦(全站白屏,
            // e2e 184 例实证);少后者 = index.html 内联首帧腿被拦(闪白/闪厂牌名)。
            "script-src 'self' 'nonce-N1'",
            // UNQUADNILIUM 令④:领取人机验证窗口加载阿里云官方滑块 SDK(不放行 =
            // 验证码静默加载失败,领取永远 3007)
            "https://o.alicdn.com",
            "https://*.alicdn.com",
            "object-src 'none'",
            "base-uri 'self'",
            "form-action 'self'",
            "frame-ancestors 'none'",
        ] {
            assert!(csp.contains(needle), "CSP 缺钉: {needle}");
        }
        // 线路测速按 V59 是跨源 GET ⇒ connect 面刻意放开(注释已记理由,此处钉住不回潮)
        assert!(csp.contains("connect-src 'self' https: http:"));
        // 禁 eval:懒载 chunk 走 `'self'` 已足,`'unsafe-eval'` 一旦出现即回归
        assert!(!csp.contains("unsafe-eval"), "script 面不得含 unsafe-eval");
    }

    #[test]
    fn nonce_is_fresh_per_request() {
        assert_ne!(document_nonce(), document_nonce());
        assert!(!document_nonce().contains('='), "base64url 无填充");
    }

    #[test]
    fn index_html_never_served_without_csp() {
        // 直连 /index.html 也必须走文档腿 ⇒ serve_embedded 对它返回 None。
        assert!(serve_embedded("index.html").is_none());
        // 正控(缺一不可):同一函数对**其它**内嵌资产必须返回 Some,
        // 否则上面的 `is_none()` 只是「恒返回 None」的假象。
        // (本行前一形态写作 `… .is_none() || true` ⇒ 恒真判据,被 clippy
        //  `overly_complex_bool_expr` 当场判红 —— 门禁自身空转的现行样本。)
        let other = EmbeddedAssets::iter()
            .find(|p| p.as_ref() != "index.html")
            .expect("内嵌资产应有 index.html 之外的一枚");
        assert!(
            serve_embedded(other.as_ref()).is_some(),
            "非入口资产被误挡: {other}"
        );
    }
}
