//! 端口转发接口：`/api/portforward/*`，全部需要登录。
//!
//! 本模块只依赖 `portforward` 模块的公开类型与管理器方法，以及授权模块中用于解析 token 的函数。
//! 管理器方法内部可能有文件写入，因此统一放到 `spawn_blocking` 中执行。

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use super::auth::bearer_token;
use super::{ApiError, AppState, RET_OK};
use crate::auth::AuthError;
use crate::portforward::{AccessLog, PortForwardError, PortForwardManager, RuleSpec, RuleView, Settings};

/// 启用或停用规则的请求体。
#[derive(Debug, Deserialize)]
pub struct EnabledRequest {
    /// 目标状态：true 启用，false 停用。
    pub enabled: bool,
}

/// 规则列表响应。
#[derive(Debug, Serialize)]
pub struct ListResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全部规则，顺序与创建顺序一致。
    pub list: Vec<RuleView>,
}

/// 单条规则响应。
#[derive(Debug, Serialize)]
pub struct RuleResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 规则视图。
    pub rule: RuleView,
}

/// 全局设置响应。
#[derive(Debug, Serialize)]
pub struct SettingsResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全局设置。
    pub settings: Settings,
}

/// 访问日志响应。
#[derive(Debug, Serialize)]
pub struct LogsResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 访问日志，最新的在前。
    pub list: Vec<AccessLog>,
}

/// 无数据的成功响应（如删除）。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// `GET /api/portforward/settings`：读取全局设置。
pub async fn get_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<SettingsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let settings = run_manager(&state, |manager| Ok(manager.settings())).await?;
    Ok(Json(SettingsResponse { ret: RET_OK, settings }))
}

/// `PUT /api/portforward/settings`：保存全局设置。
pub async fn put_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(settings): Json<Settings>,
) -> Result<Json<SettingsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let saved = run_manager(&state, move |manager| manager.update_settings(settings)).await?;
    Ok(Json(SettingsResponse {
        ret: RET_OK,
        settings: saved,
    }))
}

/// `GET /api/portforward/rules`：规则列表，包含运行状态与流量统计。
pub async fn list_rules(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<ListResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, |manager| Ok(manager.list())).await?;
    Ok(Json(ListResponse { ret: RET_OK, list }))
}

/// `POST /api/portforward/rules`：新增规则。
pub async fn create_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<RuleSpec>,
) -> Result<Json<RuleResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let rule = run_manager(&state, move |manager| manager.create(spec)).await?;
    Ok(Json(RuleResponse { ret: RET_OK, rule }))
}

/// `PUT /api/portforward/rules/{id}`：修改规则。
pub async fn update_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(spec): Json<RuleSpec>,
) -> Result<Json<RuleResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let rule = run_manager(&state, move |manager| manager.update(&id, spec)).await?;
    Ok(Json(RuleResponse { ret: RET_OK, rule }))
}

/// `DELETE /api/portforward/rules/{id}`：删除规则。
pub async fn delete_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    run_manager(&state, move |manager| manager.remove(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// `POST /api/portforward/rules/{id}/enabled`：启用或停用规则。
pub async fn set_rule_enabled(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<EnabledRequest>,
) -> Result<Json<RuleResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let rule = run_manager(&state, move |manager| manager.set_enabled(&id, body.enabled)).await?;
    Ok(Json(RuleResponse { ret: RET_OK, rule }))
}

/// `GET /api/portforward/rules/{id}/logs`：规则的访问日志，最新的在前。
pub async fn rule_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<LogsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, move |manager| manager.logs(&id)).await?;
    Ok(Json(LogsResponse { ret: RET_OK, list }))
}

/// 校验请求是否携带有效登录态。缺失 token 或 token 失效均返回 401。
///
/// 校验本身是阻塞的文件读取，放到 `spawn_blocking` 中执行。
async fn require_login(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    let token = bearer_token(headers)?;
    let auth = state.auth.clone();
    tokio::task::spawn_blocking(move || auth.verify_token(&token))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "登录校验任务异常退出");
            ApiError::internal()
        })?
        .map_err(|err: AuthError| ApiError::from(err))?;
    Ok(())
}

/// 在阻塞线程中执行管理器的一个方法，并把错误转换为接口错误。
async fn run_manager<T, F>(state: &AppState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&PortForwardManager) -> Result<T, PortForwardError> + Send + 'static,
{
    let manager = state.portforward.clone();
    tokio::task::spawn_blocking(move || f(&manager))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "端口转发任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}
