//! IP 访问管理接口：`/api/ipaccess/*`（需要登录），以及对所有请求生效的访问控制中间件 [`access_guard`]。
//!
//! 请求与响应字段使用 snake_case；`client_ip` 为当前请求的来源 IP，供页面提示防止锁死。

use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK, parse_enum, require_login};
use crate::ipaccess::{AccessMode, ListKind, Rule};

/// 访问设置与两个名单的完整视图。
#[derive(Debug, Serialize)]
pub struct StateResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 访问模式：`off`、`whitelist`、`blacklist`。
    pub mode: String,
    /// 白名单。
    pub whitelist: Vec<Rule>,
    /// 黑名单。
    pub blacklist: Vec<Rule>,
    /// 当前请求的来源 IP。
    pub client_ip: String,
    /// 配置加载时的问题提示。
    pub warnings: Vec<String>,
}

/// 修改模式后的响应。
#[derive(Debug, Serialize)]
pub struct ModeResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 新的访问模式。
    pub mode: String,
}

/// 名单条目的响应。
#[derive(Debug, Serialize)]
pub struct RuleResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 条目。
    pub rule: Rule,
}

/// 仅返回成功状态的响应。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// 修改访问模式的请求体。
#[derive(Debug, Deserialize)]
pub struct ModeBody {
    /// 访问模式：`off`、`whitelist`、`blacklist`。
    pub mode: String,
}

/// 新增或修改名单条目的请求体。
#[derive(Debug, Deserialize)]
pub struct RuleBody {
    /// IP 或网段。
    #[serde(default)]
    pub ip: String,
    /// 备注，可留空。
    #[serde(default)]
    pub remark: String,
}

/// 访问模式对应的接口取值。
fn mode_text(mode: AccessMode) -> &'static str {
    match mode {
        AccessMode::Off => "off",
        AccessMode::Whitelist => "whitelist",
        AccessMode::Blacklist => "blacklist",
    }
}

/// `GET /api/ipaccess`：返回访问设置、两个名单与当前来源 IP。
pub async fn get_state(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Result<Json<StateResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let snapshot = state.ipaccess.snapshot();
    Ok(Json(StateResponse {
        ret: RET_OK,
        mode: mode_text(snapshot.mode).to_string(),
        whitelist: snapshot.whitelist,
        blacklist: snapshot.blacklist,
        client_ip: peer.ip().to_canonical().to_string(),
        warnings: state.ipaccess.warnings().to_vec(),
    }))
}

/// `PUT /api/ipaccess/mode`：修改访问模式。会拒绝把当前来源 IP 拒之门外的修改。
pub async fn put_mode(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<ModeBody>,
) -> Result<Json<ModeResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let mode: AccessMode = parse_enum(&body.mode, "访问模式")?;
    let manager = state.ipaccess.clone();
    let client = peer.ip();
    let saved = tokio::task::spawn_blocking(move || manager.set_mode(mode, client))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "IP 访问任务异常退出");
            ApiError::internal()
        })??;
    Ok(Json(ModeResponse {
        ret: RET_OK,
        mode: mode_text(saved).to_string(),
    }))
}

/// `POST /api/ipaccess/{kind}`：在白名单或黑名单中新增条目。
pub async fn create_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(kind): Path<String>,
    Json(body): Json<RuleBody>,
) -> Result<Json<RuleResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let kind = ListKind::parse(&kind)?;
    let manager = state.ipaccess.clone();
    let client = peer.ip();
    let rule = tokio::task::spawn_blocking(move || manager.add_rule(kind, &body.ip, &body.remark, client))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "IP 访问任务异常退出");
            ApiError::internal()
        })??;
    Ok(Json(RuleResponse { ret: RET_OK, rule }))
}

/// `PUT /api/ipaccess/{kind}/{id}`：修改名单条目。
pub async fn update_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path((kind, id)): Path<(String, String)>,
    Json(body): Json<RuleBody>,
) -> Result<Json<RuleResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let kind = ListKind::parse(&kind)?;
    let manager = state.ipaccess.clone();
    let client = peer.ip();
    let rule = tokio::task::spawn_blocking(move || manager.update_rule(kind, &id, &body.ip, &body.remark, client))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "IP 访问任务异常退出");
            ApiError::internal()
        })??;
    Ok(Json(RuleResponse { ret: RET_OK, rule }))
}

/// `DELETE /api/ipaccess/{kind}/{id}`：删除名单条目。
pub async fn delete_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path((kind, id)): Path<(String, String)>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let kind = ListKind::parse(&kind)?;
    let manager = state.ipaccess.clone();
    let client = peer.ip();
    tokio::task::spawn_blocking(move || manager.delete_rule(kind, &id, client))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "IP 访问任务异常退出");
            ApiError::internal()
        })??;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// 访问控制中间件：对所有请求（包括前端静态资源）检查来源 IP，不允许时返回 403。
///
/// 来源地址取自 TCP 连接的对端地址（`ConnectInfo`），不信任 `X-Forwarded-For` 等请求头，
/// 因此经过反向代理访问时，所有请求的来源都是代理地址。
pub async fn access_guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip().to_canonical());
    let policy = state.ipaccess.policy();
    let allowed = match peer {
        Some(ip) => policy.allows(ip),
        // 取不到来源地址时无法判断：只有在未启用任何限制时才放行。
        None => !policy.is_enabled(),
    };
    if allowed {
        return next.run(request).await;
    }
    tracing::warn!(peer = ?peer, "IP 访问管理拒绝了一个请求");
    ApiError::new(StatusCode::FORBIDDEN, "当前 IP 不允许访问本服务").into_response()
}
