//! 鉴权域错误(PLATINUM_V1 D2 腿 b):关节产出**方言中立**的域错误 ——
//! [`AuthError`] 只携带 `status + kind + message + code`,零业务 wire 依赖
//! (旧 `shared::openai::ApiError` 依赖物理退役)。
//!
//! 呈现层映射:api 经 `From<ResolveError> for GatewayError` 映 OpenAI 官方
//! 信封(逐字节等价历史输出);iam 按 `kind` 重映射自有文案(HARMONY 分类
//! 不变)。`IntoResponse` 的缺省呈现 = 关节自有中立信封(axum `Rejection`
//! 约束所需的最小实现;形状与缺省 type 与历史一致,消费方不得依赖其作为
//! 契约 —— 契约在各呈现层的映射点)。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::core::AuthFailure;

/// 缺省错误 type(与官方 invalid_request_error 同值;仅缺省呈现使用)。
pub const DEFAULT_ERROR_TYPE: &str = "invalid_request_error";

/// 鉴权域错误(status + 语义 kind + 方言中立文案/稳定码)。
#[derive(Debug, Clone)]
pub struct AuthError {
    pub status: StatusCode,
    pub kind: AuthFailure,
    pub message: String,
    pub code: Option<String>,
}

impl AuthError {
    pub fn new(
        status: StatusCode,
        kind: AuthFailure,
        message: impl Into<String>,
        code: Option<String>,
    ) -> Self {
        Self {
            status,
            kind,
            message: message.into(),
            code,
        }
    }
}

/// 缺省呈现信封(关节自有,零外部 wire 类型;字段与 null 语义 = 官方
/// 四字段形状,保证历史 401/403 字节等价)。
#[derive(serde::Serialize)]
struct RejectionEnvelope {
    message: String,
    #[serde(rename = "type")]
    type_: &'static str,
    param: Option<String>,
    code: Option<String>,
}

#[derive(serde::Serialize)]
struct RejectionBody {
    error: RejectionEnvelope,
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let body = RejectionBody {
            error: RejectionEnvelope {
                message: self.message,
                type_: DEFAULT_ERROR_TYPE,
                param: None,
                code: self.code,
            },
        };
        (self.status, Json(body)).into_response()
    }
}

/// resolve 管线错误:鉴权拒绝 ∨ 数据库故障(db 故障由消费层转内部错误)。
#[derive(Debug)]
pub enum ResolveError {
    Auth(AuthError),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for ResolveError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

impl From<AuthError> for ResolveError {
    fn from(e: AuthError) -> Self {
        Self::Auth(e)
    }
}

impl IntoResponse for ResolveError {
    fn into_response(self) -> Response {
        match self {
            Self::Auth(e) => e.into_response(),
            Self::Db(e) => {
                tracing::error!(error = %e, "auth db error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({
                        "error": {
                            "message": "internal server error",
                            "type": "server_error",
                        }
                    })),
                )
                    .into_response()
            }
        }
    }
}
