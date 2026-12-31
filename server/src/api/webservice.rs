//! Web 服务接口：`/api/webservice/*`，全部需要登录。
//!
//! 本模块只调用 `webservice` 模块的管理器方法，管理器内部可能写文件，因此统一放到 `spawn_blocking` 中执行。
//! 接口契约见 docs/webservice.md。

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK, require_login};
use crate::webservice::{AccessLog, RuleSpec, RuleView, WebServiceError, WebServiceManager};

/// 启用或停用规则的请求体。
#[derive(Debug, Deserialize)]
pub struct EnabledRequest {
    /// 目标状态：true 启用，false 停用。
    pub enabled: bool,
}

/// 调整规则顺序的请求体。
#[derive(Debug, Deserialize)]
pub struct OrderRequest {
    /// 新的规则 id 顺序，必须包含全部规则且各出现一次。
    pub ids: Vec<String>,
}

/// 规则列表响应。
#[derive(Debug, Serialize)]
pub struct ListResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全部规则，顺序与界面一致。
    pub list: Vec<RuleView>,
    /// 加载配置时发现的问题，为空表示正常。
    pub warnings: Vec<String>,
}

/// 单条规则响应。
#[derive(Debug, Serialize)]
pub struct RuleResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 规则视图。
    pub rule: RuleView,
}

/// 规则列表（无额外提示）响应，用于排序等操作。
#[derive(Debug, Serialize)]
pub struct RulesResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 重排后的规则列表。
    pub list: Vec<RuleView>,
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

/// `GET /api/webservice/rules`：规则列表，包含运行状态与统计。
pub async fn list_rules(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<ListResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let (list, warnings) = run_manager(&state, |manager| Ok((manager.list(), manager.warnings()))).await?;
    Ok(Json(ListResponse { ret: RET_OK, list, warnings }))
}

/// `POST /api/webservice/rules`：新增规则。
pub async fn create_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<RuleSpec>,
) -> Result<Json<RuleResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let rule = run_manager(&state, move |manager| manager.create(spec)).await?;
    Ok(Json(RuleResponse { ret: RET_OK, rule }))
}

/// `PUT /api/webservice/rules/order`：按给定顺序重排规则。
///
/// 注意路由注册时此固定路径必须先于 `/rules/{id}`，否则会被当作 id 处理。
pub async fn reorder_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<OrderRequest>,
) -> Result<Json<RulesResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, move |manager| manager.reorder(&body.ids)).await?;
    Ok(Json(RulesResponse { ret: RET_OK, list }))
}

/// `PUT /api/webservice/rules/{id}`：修改规则。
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

/// `DELETE /api/webservice/rules/{id}`：删除规则。
pub async fn delete_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    run_manager(&state, move |manager| manager.remove(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// `POST /api/webservice/rules/{id}/enabled`：启用或停用规则。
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

/// `GET /api/webservice/rules/{id}/logs`：规则的访问日志，最新的在前。
pub async fn rule_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<LogsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, move |manager| manager.logs(&id)).await?;
    Ok(Json(LogsResponse { ret: RET_OK, list }))
}

/// `GET /api/webservice/logs`：全部规则合并后的访问日志（“运行日志”），最新的在前。
pub async fn all_logs(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<LogsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, |manager| Ok(manager.all_logs())).await?;
    Ok(Json(LogsResponse { ret: RET_OK, list }))
}

/// 分组列表响应；增删改之后返回最新的完整列表，前端无需再单独请求。
#[derive(Debug, Serialize)]
pub struct GroupsResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全部分组名，顺序与添加顺序一致。
    pub list: Vec<String>,
}

/// 新增分组的请求体。
#[derive(Debug, Deserialize)]
pub struct GroupCreateRequest {
    /// 新分组名。
    pub name: String,
}

/// 重命名分组的请求体。
#[derive(Debug, Deserialize)]
pub struct GroupRenameRequest {
    /// 原分组名。
    pub old_name: String,
    /// 新分组名。
    pub name: String,
}

/// 删除分组的请求体。
#[derive(Debug, Deserialize)]
pub struct GroupRemoveRequest {
    /// 要删除的分组名；已关联该分组的规则会改为未分组。
    pub name: String,
}

/// `GET /api/webservice/groups`：分组列表。
pub async fn list_groups(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<GroupsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, |manager| Ok(manager.list_groups())).await?;
    Ok(Json(GroupsResponse { ret: RET_OK, list }))
}

/// `POST /api/webservice/groups`：新增分组。
pub async fn create_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GroupCreateRequest>,
) -> Result<Json<GroupsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, move |manager| manager.create_group(&body.name)).await?;
    Ok(Json(GroupsResponse { ret: RET_OK, list }))
}

/// `PUT /api/webservice/groups`：重命名分组，已关联的规则同步改名。
pub async fn rename_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GroupRenameRequest>,
) -> Result<Json<GroupsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, move |manager| manager.rename_group(&body.old_name, &body.name)).await?;
    Ok(Json(GroupsResponse { ret: RET_OK, list }))
}

/// `POST /api/webservice/groups/remove`：删除分组，已关联的规则取消关联（改为未分组）。
pub async fn remove_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GroupRemoveRequest>,
) -> Result<Json<GroupsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = run_manager(&state, move |manager| manager.remove_group(&body.name)).await?;
    Ok(Json(GroupsResponse { ret: RET_OK, list }))
}

/// 在阻塞线程中执行管理器的一个方法，并把错误转换为接口错误。
async fn run_manager<T, F>(state: &AppState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&WebServiceManager) -> Result<T, WebServiceError> + Send + 'static,
{
    let manager = state.webservice.clone();
    tokio::task::spawn_blocking(move || f(&manager))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "Web 服务任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}
