//! 网络唤醒接口：`/api/wol/*`，全部需要登录。
//!
//! 请求与响应字段使用 snake_case，与前端 `services/wol.ts` 对应。

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK, require_login};
use crate::wol::{Device, DeviceDraft, WolError, sender};

/// 设备列表响应。
#[derive(Debug, Serialize)]
pub struct ListResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全部设备。
    pub devices: Vec<Device>,
    /// 配置加载时的问题提示。
    pub warnings: Vec<String>,
}

/// 单个设备的响应。
#[derive(Debug, Serialize)]
pub struct DeviceResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 设备。
    pub device: Device,
}

/// 唤醒结果响应。
#[derive(Debug, Serialize)]
pub struct WakeResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 实际发送到的广播地址。
    pub targets: Vec<String>,
}

/// 仅返回成功状态的响应。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// 新增或修改设备的请求体。
///
/// `macs` 与 `broadcast_ips` 为文本，可用空格、逗号、分号或换行分隔；
/// `port` 与 `repeat` 为空时使用缺省值。
#[derive(Debug, Deserialize)]
pub struct DeviceBody {
    /// 设备名称，可留空。
    #[serde(default)]
    pub name: String,
    /// 网卡 MAC 地址，可多个。
    #[serde(default)]
    pub macs: String,
    /// 广播地址，可多个，可留空。
    #[serde(default)]
    pub broadcast_ips: String,
    /// 端口，留空为 9。
    #[serde(default)]
    pub port: Option<i64>,
    /// 重复次数，留空为 5。
    #[serde(default)]
    pub repeat: Option<i64>,
}

impl DeviceBody {
    /// 把请求体转换为规范化的草稿，不合法时返回错误。
    fn into_draft(self) -> Result<DeviceDraft, WolError> {
        DeviceDraft::new(&self.name, &self.macs, &self.broadcast_ips, self.port, self.repeat)
    }
}

/// `GET /api/wol/devices`：返回全部设备。
pub async fn list_devices(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<ListResponse>, ApiError> {
    require_login(&state, &headers).await?;
    Ok(Json(ListResponse {
        ret: RET_OK,
        devices: state.wol.list(),
        warnings: state.wol.warnings().to_vec(),
    }))
}

/// `POST /api/wol/devices`：新增设备。
pub async fn create_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DeviceBody>,
) -> Result<Json<DeviceResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let draft = body.into_draft()?;
    let manager = state.wol.clone();
    let device = run_blocking(move || manager.create(draft)).await?;
    Ok(Json(DeviceResponse { ret: RET_OK, device }))
}

/// `PUT /api/wol/devices/{id}`：修改设备。
pub async fn update_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<DeviceBody>,
) -> Result<Json<DeviceResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let draft = body.into_draft()?;
    let manager = state.wol.clone();
    let device = run_blocking(move || manager.update(&id, draft)).await?;
    Ok(Json(DeviceResponse { ret: RET_OK, device }))
}

/// `DELETE /api/wol/devices/{id}`：删除设备。
pub async fn delete_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.wol.clone();
    run_blocking(move || manager.remove(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// `POST /api/wol/devices/{id}/wake`：向设备的所有 MAC 发送唤醒包。
pub async fn wake_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<WakeResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let device = state.wol.get(&id)?;
    let report = sender::wake(&device).await?;
    Ok(Json(WakeResponse {
        ret: RET_OK,
        targets: report.targets,
    }))
}

/// 在阻塞线程中执行会读写配置文件的操作，并把任务异常转换为内部错误。
async fn run_blocking<T, F>(task: F) -> Result<T, ApiError>
where
    F: FnOnce() -> Result<T, WolError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "网络唤醒任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}
