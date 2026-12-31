//! 动态域名接口：`/api/ddns/*`，全部需要登录。
//!
//! 本模块只依赖 `ddns` 模块的公开类型与管理器方法，以及 `netutil` 的 IP 探测函数。
//! 管理器的方法可能写文件，统一放到 `spawn_blocking` 中执行。

use std::net::IpAddr;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK, require_login};
use crate::ddns::model::{DomainTarget, IpSetting, TaskSpec};
use crate::ddns::runner::probe_ip;
use crate::ddns::{DdnsError, DdnsManager, DdnsSettings, SyncLog, TaskView};
use crate::netutil::IpFamily;
use crate::netutil::ip::{nic_candidates, nic_names, prefix_patterns};

/// 任务开关请求体。
#[derive(Debug, Deserialize)]
pub struct EnabledRequest {
    /// 目标状态：true 启用，false 停用。
    pub enabled: bool,
}

/// 域名定位请求体：记录下标与域名文本，见 [`DomainTarget`]。
#[derive(Debug, Clone, Deserialize)]
pub struct DomainRequest {
    /// 记录下标，对应任务的 `records` 数组。
    pub record: usize,
    /// 域名文本，与配置中的域名完全一致。
    pub name: String,
}

impl From<DomainRequest> for DomainTarget {
    /// 转换为模块内部的定位类型。
    fn from(request: DomainRequest) -> Self {
        Self {
            record: request.record,
            name: request.name,
        }
    }
}

/// 域名开关请求体。
#[derive(Debug, Deserialize)]
pub struct DomainEnabledRequest {
    /// 要修改的域名。
    #[serde(flatten)]
    pub domain: DomainRequest,
    /// 目标开关状态。
    pub enabled: bool,
}

/// 同步日志响应。
#[derive(Debug, Serialize)]
pub struct LogsResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 日志列表，最新的在前。
    pub logs: Vec<SyncLog>,
}

/// IP 探测请求体。
#[derive(Debug, Deserialize)]
pub struct IpTestRequest {
    /// 是否探测 IPv6；false 表示 IPv4。
    pub ipv6: bool,
    /// 待测试的 IP 获取设置（未保存的设置也可以测试）。
    pub setting: IpSetting,
}

/// 全局设置响应。
#[derive(Debug, Serialize)]
pub struct SettingsResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全局设置。
    pub settings: DdnsSettings,
}

/// 任务列表响应。
#[derive(Debug, Serialize)]
pub struct ListResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全部任务。
    pub list: Vec<TaskView>,
    /// 加载配置时发现的问题（如无法解析的任务），界面据此提示用户修正 `ddns.toml`；为空表示正常。
    pub warnings: Vec<String>,
}

/// 单个任务响应。
#[derive(Debug, Serialize)]
pub struct TaskResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 任务视图。
    pub task: TaskView,
}

/// IP 探测响应。
#[derive(Debug, Serialize)]
pub struct IpTestResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 探测到的 IP。
    pub ip: IpAddr,
}

/// 网卡可选地址请求体。
#[derive(Debug, Deserialize)]
pub struct NicAddressRequest {
    /// 是否列出 IPv6 地址；false 表示 IPv4。
    pub ipv6: bool,
    /// 网卡名，如 `eth0`。留空时直接返回空列表。
    pub nic: String,
}

/// 网卡可选地址响应。
#[derive(Debug, Serialize)]
pub struct NicAddressResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 可选地址，顺序即序号顺序：`list[0]` 对应序号 1。界面下拉框据此生成选项。
    pub list: Vec<IpAddr>,
    /// 按网段前缀生成的正则选项（IPv4 前三段、IPv6 前四段），界面下拉框据此提供“正则”选项。
    pub prefixes: Vec<String>,
}

/// 本机网卡名列表响应。
#[derive(Debug, Serialize)]
pub struct NicNamesResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 本机网卡名，已去重并按名称排序。界面下拉框据此生成网卡选项。
    pub list: Vec<String>,
}

/// 无数据的成功响应。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// 读取全局设置。
pub async fn get_settings(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<SettingsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let settings = run_manager(&state, |manager| Ok(manager.settings())).await?;
    Ok(Json(SettingsResponse { ret: RET_OK, settings }))
}

/// 保存全局设置。
pub async fn put_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(settings): Json<DdnsSettings>,
) -> Result<Json<SettingsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let saved = run_manager(&state, move |manager| manager.update_settings(settings)).await?;
    Ok(Json(SettingsResponse {
        ret: RET_OK,
        settings: saved,
    }))
}

/// 任务列表。
pub async fn list_tasks(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<ListResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let (list, warnings) = run_manager(&state, |manager| Ok((manager.list(), manager.warnings()))).await?;
    Ok(Json(ListResponse {
        ret: RET_OK,
        list,
        warnings,
    }))
}

/// 新增任务。
pub async fn create_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<TaskSpec>,
) -> Result<Json<TaskResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let task = run_manager(&state, move |manager| manager.create(spec)).await?;
    Ok(Json(TaskResponse { ret: RET_OK, task }))
}

/// 修改任务。
pub async fn update_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(spec): Json<TaskSpec>,
) -> Result<Json<TaskResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let task = run_manager(&state, move |manager| manager.update(&id, spec)).await?;
    Ok(Json(TaskResponse { ret: RET_OK, task }))
}

/// 删除任务。
pub async fn delete_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    run_manager(&state, move |manager| manager.remove(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// 启用或停用任务。
pub async fn set_task_enabled(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(request): Json<EnabledRequest>,
) -> Result<Json<TaskResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let task = run_manager(&state, move |manager| manager.set_enabled(&id, request.enabled)).await?;
    Ok(Json(TaskResponse { ret: RET_OK, task }))
}

/// 手动触发一次同步。结果在后台完成，通过任务列表的状态查看。
pub async fn trigger_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    run_manager(&state, move |manager| manager.trigger(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// 探测 IP：按给定设置获取一次公网 IP，用于配置时验证“IP 选择匹配规则”是否正确。
pub async fn test_ip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<IpTestRequest>,
) -> Result<Json<IpTestResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let family = if request.ipv6 { IpFamily::V6 } else { IpFamily::V4 };
    let ip = probe_ip(family, &request.setting)
        .await
        .map_err(|err| ApiError::new(axum::http::StatusCode::BAD_REQUEST, err.to_string()))?;
    Ok(Json(IpTestResponse { ret: RET_OK, ip }))
}

/// 列出网卡上的可选地址，供界面下拉框选择“第 N 个”，避免用户手动输入序号。
pub async fn list_nic_addresses(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<NicAddressRequest>,
) -> Result<Json<NicAddressResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let family = if request.ipv6 { IpFamily::V6 } else { IpFamily::V4 };
    let nic = request.nic.trim();
    // 网卡名为空时没有可选地址，不查询系统网卡，避免把“未填写”误报为系统错误。
    let list = if nic.is_empty() {
        Vec::new()
    } else {
        nic_candidates(family, nic).map_err(|err| ApiError::new(axum::http::StatusCode::BAD_REQUEST, err.to_string()))?
    };
    let prefixes = prefix_patterns(&list);
    Ok(Json(NicAddressResponse { ret: RET_OK, list, prefixes }))
}

/// 列出本机网卡名，供界面下拉框选择网卡，无需手动输入。
pub async fn list_nic_names(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<NicNamesResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let list = nic_names().map_err(|err| ApiError::new(axum::http::StatusCode::BAD_REQUEST, err.to_string()))?;
    Ok(Json(NicNamesResponse { ret: RET_OK, list }))
}

/// 任务的同步日志，最新的在前。
pub async fn list_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<LogsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let logs = run_manager(&state, move |manager| manager.logs(&id)).await?;
    Ok(Json(LogsResponse { ret: RET_OK, logs }))
}

/// 设置单个域名的同步开关。
pub async fn set_domain_enabled(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(request): Json<DomainEnabledRequest>,
) -> Result<Json<TaskResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let task = run_manager(&state, move |manager| {
        let target = DomainTarget::from(request.domain);
        manager.set_domain_enabled(&id, &target, request.enabled)
    })
    .await?;
    Ok(Json(TaskResponse { ret: RET_OK, task }))
}

/// 从任务中删除单个域名。
pub async fn remove_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(request): Json<DomainRequest>,
) -> Result<Json<TaskResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let task = run_manager(&state, move |manager| {
        manager.remove_domain(&id, &DomainTarget::from(request))
    })
    .await?;
    Ok(Json(TaskResponse { ret: RET_OK, task }))
}

/// 立即执行单个域名的同步，结果在后台完成。
pub async fn trigger_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(request): Json<DomainRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    run_manager(&state, move |manager| manager.trigger_domain(&id, &DomainTarget::from(request))).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// 在阻塞线程中执行管理器的一个方法，并把错误转换为接口错误。
async fn run_manager<T, F>(state: &AppState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&DdnsManager) -> Result<T, DdnsError> + Send + 'static,
{
    let manager = state.ddns.clone();
    tokio::task::spawn_blocking(move || f(&manager))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "动态域名任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}
