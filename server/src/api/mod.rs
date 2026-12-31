//! `/api` 下的 JSON 接口。
//!
//! 约定与 web 前端的 `src/utils/request.ts` 保持一致：成功响应带 `ret: 0`，
//! 错误响应的 HTTP 状态码与 `ret` 相同，并带 `msg` 说明原因。

pub mod auth;
pub mod ddns;
pub mod fileservice;
pub mod ipaccess;
pub mod overview;
pub mod portforward;
pub mod ssl;
pub mod webservice;
pub mod webterminal;
pub mod wol;

use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;

use axum::http::HeaderMap;

use crate::auth::{AuthError, AuthService};
use crate::ddns::{DdnsError, DdnsManager};
use crate::fileservice::FileServiceManager;
use crate::ipaccess::{IpAccessError, IpAccessManager};
use crate::portforward::{PortForwardError, PortForwardManager};
use crate::ssl::{SslError, SslManager};
use crate::sysmon::SysMonitor;
use crate::webservice::{WebServiceError, WebServiceManager};
use crate::webterminal::{WebTerminalError, WebTerminalManager};
use crate::wol::{WolError, WolManager};

/// 成功时的业务返回码。
pub const RET_OK: i32 = 0;

/// 所有接口共享的应用状态。
#[derive(Clone)]
pub struct AppState {
    /// 授权服务，内部只持有配置存储路径，可以安全地在请求之间共享。
    pub auth: Arc<AuthService>,
    /// 端口转发管理器，内部通过互斥锁保护可变状态，可在请求之间共享。
    pub portforward: Arc<PortForwardManager>,
    /// 动态域名管理器，内部通过互斥锁保护可变状态，可在请求之间共享。
    pub ddns: Arc<DdnsManager>,
    /// 文件服务管理器（共享目录、用户、WebDAV），内部通过互斥锁保护可变状态。
    pub fileservice: Arc<FileServiceManager>,
    /// 系统监控采样器，总览页读取其历史与最新数据。
    pub sysmon: Arc<SysMonitor>,
    /// SSL 证书管理器，内部通过互斥锁保护证书列表，并在后台执行 ACME 申请。
    pub ssl: Arc<SslManager>,
    /// IP 访问管理器，内部通过互斥锁保护设置，请求处理时读取不可变的策略。
    pub ipaccess: Arc<IpAccessManager>,
    /// 网络唤醒管理器，内部通过互斥锁保护设备列表，发送唤醒包时不持有锁。
    pub wol: Arc<WolManager>,
    /// Web 服务（反向代理）管理器，内部通过互斥锁保护规则列表，监听与转发在各自任务中运行。
    pub webservice: Arc<WebServiceManager>,
    /// Web 终端管理器，内部通过互斥锁保护连接列表与会话登记，终端数据在各自的后台任务中传输。
    pub webterminal: Arc<WebTerminalManager>,
}

/// 接口统一的错误响应：HTTP 状态码加 JSON `{ret, msg}`。
#[derive(Debug)]
pub struct ApiError {
    /// HTTP 状态码，同时也作为响应里的 `ret`。
    status: StatusCode,
    /// 返回给前端的提示文案。
    msg: String,
}

impl ApiError {
    /// 构造一个错误响应。
    pub fn new(status: StatusCode, msg: impl Into<String>) -> Self {
        Self {
            status,
            msg: msg.into(),
        }
    }

    /// 未登录或登录已失效。
    pub fn unauthorized() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "未登录或登录已失效")
    }

    /// 服务内部错误。具体原因只记日志，不返回给前端。
    pub fn internal() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "服务内部错误")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = serde_json::json!({
            "ret": self.status.as_u16(),
            "msg": self.msg,
        });
        (self.status, Json(body)).into_response()
    }
}

impl From<AuthError> for ApiError {
    /// 把授权错误映射为 HTTP 状态码：凭证与会话问题为 401，
    /// 用户输入不合规（原密码错误、新密码不合规）为 400，其余为 500。
    fn from(err: AuthError) -> Self {
        match err {
            AuthError::InvalidCredentials => Self::new(StatusCode::UNAUTHORIZED, err.to_string()),
            AuthError::Unauthorized => Self::unauthorized(),
            AuthError::WrongOldPassword | AuthError::InvalidNewPassword(_) => {
                Self::new(StatusCode::BAD_REQUEST, err.to_string())
            }
            other => {
                tracing::error!(error = %other, "授权服务内部错误");
                Self::internal()
            }
        }
    }
}

impl From<PortForwardError> for ApiError {
    /// 把端口转发错误映射为 HTTP 状态码：参数不合法为 400，规则不存在为 404，其余为 500。
    fn from(err: PortForwardError) -> Self {
        match err {
            PortForwardError::Invalid(msg) => Self::new(StatusCode::BAD_REQUEST, msg),
            PortForwardError::NotFound(id) => Self::new(StatusCode::NOT_FOUND, format!("规则不存在: {id}")),
            other => {
                tracing::error!(error = %other, "端口转发内部错误");
                Self::internal()
            }
        }
    }
}

impl From<SslError> for ApiError {
    /// 把证书错误映射为 HTTP 状态码：参数不合法为 400，证书不存在为 404，其余为 500。
    fn from(err: SslError) -> Self {
        match err {
            SslError::Invalid(msg) | SslError::Acme(msg) => Self::new(StatusCode::BAD_REQUEST, msg),
            SslError::NotFound(id) => Self::new(StatusCode::NOT_FOUND, format!("证书不存在: {id}")),
            other => {
                tracing::error!(error = %other, "证书模块内部错误");
                Self::internal()
            }
        }
    }
}

impl From<IpAccessError> for ApiError {
    /// 把 IP 访问管理错误映射为 HTTP 状态码：参数不合法为 400，条目不存在为 404，其余为 500。
    fn from(err: IpAccessError) -> Self {
        match err {
            IpAccessError::Invalid(msg) => Self::new(StatusCode::BAD_REQUEST, msg),
            IpAccessError::NotFound(what) => Self::new(StatusCode::NOT_FOUND, format!("条目不存在: {what}")),
            other => {
                tracing::error!(error = %other, "IP 访问管理内部错误");
                Self::internal()
            }
        }
    }
}

impl From<WebServiceError> for ApiError {
    /// 把 Web 服务错误映射为 HTTP 状态码：参数不合法为 400，规则不存在为 404，开启时监听失败为 409，其余为 500。
    fn from(err: WebServiceError) -> Self {
        match err {
            WebServiceError::Invalid(msg) => Self::new(StatusCode::BAD_REQUEST, msg),
            WebServiceError::NotFound(id) => Self::new(StatusCode::NOT_FOUND, format!("规则不存在: {id}")),
            // 监听失败是当前状态与请求冲突（如端口被占用），消息面向用户，故返回 409 并保留说明。
            WebServiceError::StartFailed(reason) => {
                Self::new(StatusCode::CONFLICT, format!("启动失败：{reason}"))
            }
            other => {
                tracing::error!(error = %other, "Web 服务内部错误");
                Self::internal()
            }
        }
    }
}

impl From<WebTerminalError> for ApiError {
    /// 把 Web 终端错误映射为 HTTP 状态码：参数不合法为 400，连接或会话不存在为 404，其余为 500。
    fn from(err: WebTerminalError) -> Self {
        match err {
            WebTerminalError::Invalid(msg) => Self::new(StatusCode::BAD_REQUEST, msg),
            WebTerminalError::NotFound(id) => Self::new(StatusCode::NOT_FOUND, format!("连接不存在: {id}")),
            WebTerminalError::SessionNotFound(_) => Self::new(StatusCode::NOT_FOUND, "会话已结束或不存在"),
            other => {
                tracing::error!(error = %other, "Web 终端内部错误");
                Self::internal()
            }
        }
    }
}

impl From<WolError> for ApiError {
    /// 把网络唤醒错误映射为 HTTP 状态码：参数不合法为 400，设备不存在为 404，
    /// 发送失败为 500 且保留面向用户的说明，其余为 500 并只记日志。
    fn from(err: WolError) -> Self {
        match err {
            WolError::Invalid(msg) => Self::new(StatusCode::BAD_REQUEST, msg),
            WolError::NotFound(id) => Self::new(StatusCode::NOT_FOUND, format!("设备不存在: {id}")),
            WolError::Send(msg) => Self::new(StatusCode::INTERNAL_SERVER_ERROR, msg),
            other => {
                tracing::error!(error = %other, "网络唤醒内部错误");
                Self::internal()
            }
        }
    }
}

impl From<DdnsError> for ApiError {
    /// 把动态域名错误映射为 HTTP 状态码：参数不合法为 400，任务不存在为 404，其余为 500。
    fn from(err: DdnsError) -> Self {
        match err {
            DdnsError::Invalid(msg) => Self::new(StatusCode::BAD_REQUEST, msg),
            DdnsError::NotFound(id) => Self::new(StatusCode::NOT_FOUND, format!("任务不存在: {id}")),
            other => {
                tracing::error!(error = %other, "动态域名内部错误");
                Self::internal()
            }
        }
    }
}

/// 校验请求是否已登录，所有需要登录的接口共用。
///
/// 校验在阻塞线程中进行（token 校验会读取配置文件）。失败时返回 401。
pub(super) async fn require_login(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    let token = auth::bearer_token(headers)?;
    let auth = state.auth.clone();
    tokio::task::spawn_blocking(move || auth.verify_token(&token))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "登录校验任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)?;
    Ok(())
}

/// 把接口中的字符串枚举取值（如 `letsencrypt`、`RSA2048`）解析为类型。取值不合法时返回 400。
pub(super) fn parse_enum<T: DeserializeOwned>(text: &str, label: &str) -> Result<T, ApiError> {
    serde_json::from_value(serde_json::Value::String(text.trim().to_string()))
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("不支持的{label}: {text}")))
}

/// 健康检查响应。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct HealthResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 服务状态，固定为 `ok`。
    pub status: &'static str,
    /// 后端版本号，取自 Cargo.toml。
    pub version: &'static str,
}

/// `GET /api/health`：供进程管理与前端探活使用，无需登录。
pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        ret: RET_OK,
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// 未知的 `/api/*` 路径统一返回 JSON 404，避免被 SPA 回退成 index.html。
pub async fn not_found() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "ret": 404, "msg": "接口不存在" })),
    )
}
