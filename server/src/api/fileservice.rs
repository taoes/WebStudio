//! 文件服务接口：`/api/fileservice/*`，全部需要登录。
//!
//! 请求与响应字段使用 camelCase，与前端约定一致；存储层的 snake_case 结构在这里转换。
//! 响应中永远不包含密码哈希。写操作放到 `spawn_blocking` 中执行，避免阻塞异步运行时。

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK, require_login};
use crate::fileservice::model::{DlnaSettings, FtpSettings};
use crate::fileservice::{
    DlnaStatus, FileServiceError, FtpStatus, Grant, Mount, Snapshot, User, WebDavSettings,
    WebDavStatus,
};

/// WebDAV 状态视图。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavView {
    /// 是否启用（保存的设置）。
    pub enabled: bool,
    /// 监听 IP。
    pub listen_ip: String,
    /// 监听端口。
    pub port: u16,
    /// 是否正在监听。
    pub running: bool,
    /// 实际监听地址，未运行时为 null。
    pub addr: Option<String>,
    /// 最近一次启动失败的原因，正常时为 null。
    pub error: Option<String>,
}

/// FTP 状态视图。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FtpView {
    /// 是否启用（保存的设置）。
    pub enabled: bool,
    /// 服务类型：`dual`、`ipv4` 或 `ipv6`。
    pub ip_version: String,
    /// 控制端口。
    pub port: u16,
    /// 被动模式起始端口。
    pub passive_start: u16,
    /// 被动模式结束端口。
    pub passive_end: u16,
    /// 是否启用防火墙自动放行。
    pub firewall_auto_open: bool,
    /// 被动模式对外地址，未设置时为空字符串。
    pub passive_host: String,
    /// 是否正在监听。
    pub running: bool,
    /// 实际监听地址，未运行时为 null。
    pub addr: Option<String>,
    /// 最近一次启动失败的原因，正常时为 null。
    pub error: Option<String>,
    /// 防火墙是否已由本服务放行。
    pub firewall_open: bool,
    /// 防火墙自动放行失败的原因，正常时为 null。
    pub firewall_error: Option<String>,
}

/// FTP 设置的请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FtpBody {
    /// 是否启用。
    pub enabled: bool,
    /// 服务类型。
    pub ip_version: String,
    /// 控制端口。
    pub port: u16,
    /// 被动模式起始端口。
    pub passive_start: u16,
    /// 被动模式结束端口。
    pub passive_end: u16,
    /// 是否启用防火墙自动放行。
    pub firewall_auto_open: bool,
    /// 被动模式对外地址，可留空。
    #[serde(default)]
    pub passive_host: String,
}

/// DLNA 状态视图。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DlnaView {
    /// 是否启用（保存的设置）。
    pub enabled: bool,
    /// HTTP 端口。
    pub port: u16,
    /// 设备名称。
    pub friendly_name: String,
    /// 对外共享的共享目录 id 列表。
    pub mount_ids: Vec<String>,
    /// 是否正在运行。
    pub running: bool,
    /// 实际 HTTP 监听地址，未运行时为 null。
    pub addr: Option<String>,
    /// 最近一次启动失败的原因，正常时为 null。
    pub error: Option<String>,
}

/// DLNA 设置的请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DlnaBody {
    /// 是否启用。
    pub enabled: bool,
    /// HTTP 端口。
    pub port: u16,
    /// 设备名称。
    pub friendly_name: String,
    /// 对外共享的共享目录 id 列表，可为空。
    #[serde(default)]
    pub mount_ids: Vec<String>,
}

/// DLNA 设置保存后的响应。
#[derive(Debug, Serialize)]
pub struct DlnaResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 保存后的 DLNA 状态。
    pub dlna: DlnaView,
}

/// FTP 设置保存后的响应。
#[derive(Debug, Serialize)]
pub struct FtpResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 保存后的 FTP 状态。
    pub ftp: FtpView,
}

/// 共享目录视图。
#[derive(Debug, Serialize)]
pub struct MountView {
    /// 目录 id。
    pub id: String,
    /// 对外名称。
    pub name: String,
    /// 本地路径。
    pub path: String,
}

/// 用户授权视图。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantView {
    /// 共享目录 id。
    pub mount_id: String,
    /// 是否可写。
    pub writable: bool,
}

/// 用户视图，不含密码。
#[derive(Debug, Serialize)]
pub struct UserView {
    /// 用户 id。
    pub id: String,
    /// 用户名。
    pub username: String,
    /// 授权列表。
    pub grants: Vec<GrantView>,
}

/// 文件服务整体状态响应。
#[derive(Debug, Serialize)]
pub struct StateResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// WebDAV 状态。
    pub webdav: WebDavView,
    /// FTP 状态。
    pub ftp: FtpView,
    /// DLNA 状态。
    pub dlna: DlnaView,
    /// 共享目录列表。
    pub mounts: Vec<MountView>,
    /// 用户列表。
    pub users: Vec<UserView>,
    /// 配置加载提示，为空表示正常。
    pub warnings: Vec<String>,
}

/// WebDAV 设置保存后的响应。
#[derive(Debug, Serialize)]
pub struct WebDavResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 保存后的 WebDAV 状态。
    pub webdav: WebDavView,
}

/// `PUT /api/fileservice/ftp`：保存 FTP 设置并按新设置重启服务。
pub async fn put_ftp(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<FtpBody>,
) -> Result<Json<FtpResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let settings = FtpSettings {
        enabled: body.enabled,
        ip_version: body.ip_version.trim().to_string(),
        port: body.port,
        passive_start: body.passive_start,
        passive_end: body.passive_end,
        firewall_auto_open: body.firewall_auto_open,
        passive_host: body.passive_host.trim().to_string(),
    };
    let status = state.fileservice.clone().set_ftp(settings).await?;
    Ok(Json(FtpResponse {
        ret: RET_OK,
        ftp: ftp_view(status),
    }))
}

/// 单个共享目录的响应。
#[derive(Debug, Serialize)]
pub struct MountResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 共享目录。
    pub mount: MountView,
}

/// 单个用户的响应。
#[derive(Debug, Serialize)]
pub struct UserResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 用户。
    pub user: UserView,
}

/// 无数据的成功响应（如删除）。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// 保存 WebDAV 设置的请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavBody {
    /// 是否启用。
    pub enabled: bool,
    /// 监听 IP。
    pub listen_ip: String,
    /// 监听端口。
    pub port: u16,
}

/// 共享目录的请求体（新建与修改共用）。
#[derive(Debug, Deserialize)]
pub struct MountBody {
    /// 对外名称。
    pub name: String,
    /// 本地绝对路径。
    pub path: String,
}

/// 用户授权的请求项。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantBody {
    /// 共享目录 id。
    pub mount_id: String,
    /// 是否可写。
    pub writable: bool,
}

/// 用户的请求体。新建时密码必填；修改时密码为空或缺省表示不修改。
#[derive(Debug, Deserialize)]
pub struct UserBody {
    /// 用户名。
    pub username: String,
    /// 明文密码，仅用于计算哈希，不会被保存或返回。
    #[serde(default)]
    pub password: Option<String>,
    /// 授权列表。
    #[serde(default)]
    pub grants: Vec<GrantBody>,
}

/// `GET /api/fileservice/state`：返回 WebDAV 状态、共享目录与用户列表。
pub async fn get_state(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<StateResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let snapshot = state.fileservice.snapshot();
    Ok(Json(state_response(snapshot)))
}

/// `PUT /api/fileservice/webdav`：保存 WebDAV 设置并按新设置重启服务。
pub async fn put_webdav(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<WebDavBody>,
) -> Result<Json<WebDavResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let settings = WebDavSettings {
        enabled: body.enabled,
        listen_ip: body.listen_ip.trim().to_string(),
        port: body.port,
    };
    let status = state.fileservice.clone().set_webdav(settings).await?;
    Ok(Json(WebDavResponse {
        ret: RET_OK,
        webdav: webdav_view(status),
    }))
}

/// `PUT /api/fileservice/dlna`：保存 DLNA 设置并按新设置重启服务。
pub async fn put_dlna(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DlnaBody>,
) -> Result<Json<DlnaResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let settings = DlnaSettings {
        enabled: body.enabled,
        port: body.port,
        friendly_name: body.friendly_name,
        // 设备 UUID 由服务端保管，这里传入空值，管理器会沿用已有的 UUID。
        uuid: String::new(),
        mount_ids: body.mount_ids,
    };
    let status = state.fileservice.clone().set_dlna(settings).await?;
    Ok(Json(DlnaResponse {
        ret: RET_OK,
        dlna: dlna_view(status),
    }))
}

/// `POST /api/fileservice/mounts`：新建共享目录。
pub async fn create_mount(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MountBody>,
) -> Result<(StatusCode, Json<MountResponse>), ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.fileservice.clone();
    let mount = run_blocking(move || manager.create_mount(&body.name, &body.path)).await?;
    Ok((
        StatusCode::CREATED,
        Json(MountResponse {
            ret: RET_OK,
            mount: mount_view(mount),
        }),
    ))
}

/// `PUT /api/fileservice/mounts/{id}`：修改共享目录。
pub async fn update_mount(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<MountBody>,
) -> Result<Json<MountResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.fileservice.clone();
    let mount = run_blocking(move || manager.update_mount(&id, &body.name, &body.path)).await?;
    Ok(Json(MountResponse {
        ret: RET_OK,
        mount: mount_view(mount),
    }))
}

/// `DELETE /api/fileservice/mounts/{id}`：删除共享目录，并移除用户对它的授权。
pub async fn delete_mount(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.fileservice.clone();
    run_blocking(move || manager.delete_mount(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// `POST /api/fileservice/users`：新建用户。
pub async fn create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UserBody>,
) -> Result<(StatusCode, Json<UserResponse>), ApiError> {
    require_login(&state, &headers).await?;
    let password = body.password.clone().unwrap_or_default();
    let grants = grants_from_body(&body.grants);
    let manager = state.fileservice.clone();
    let user =
        run_blocking(move || manager.create_user(&body.username, &password, &grants)).await?;
    Ok((
        StatusCode::CREATED,
        Json(UserResponse {
            ret: RET_OK,
            user: user_view(user),
        }),
    ))
}

/// `PUT /api/fileservice/users/{id}`：修改用户。
pub async fn update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<UserBody>,
) -> Result<Json<UserResponse>, ApiError> {
    require_login(&state, &headers).await?;
    // 空字符串视为“不修改密码”，与前端表单的约定一致。
    let password = body.password.clone().filter(|value| !value.is_empty());
    let grants = grants_from_body(&body.grants);
    let manager = state.fileservice.clone();
    let user = run_blocking(move || {
        manager.update_user(&id, &body.username, password.as_deref(), &grants)
    })
    .await?;
    Ok(Json(UserResponse {
        ret: RET_OK,
        user: user_view(user),
    }))
}

/// `DELETE /api/fileservice/users/{id}`：删除用户。
pub async fn delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.fileservice.clone();
    run_blocking(move || manager.delete_user(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// 在阻塞线程池中执行管理器的同步方法，并把错误统一转换为接口错误。
async fn run_blocking<T, F>(task: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, FileServiceError> + Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "文件服务后台任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}

/// 请求体授权列表转换为存储结构。
fn grants_from_body(items: &[GrantBody]) -> Vec<Grant> {
    items
        .iter()
        .map(|item| Grant {
            mount_id: item.mount_id.clone(),
            writable: item.writable,
        })
        .collect()
}

/// 管理器快照转换为状态响应。
fn state_response(snapshot: Snapshot) -> StateResponse {
    StateResponse {
        ret: RET_OK,
        webdav: webdav_view(snapshot.webdav),
        ftp: ftp_view(snapshot.ftp),
        dlna: dlna_view(snapshot.dlna),
        mounts: snapshot.mounts.into_iter().map(mount_view).collect(),
        users: snapshot.users.into_iter().map(user_view).collect(),
        warnings: snapshot.warnings,
    }
}

/// WebDAV 状态转换为视图。
fn webdav_view(status: WebDavStatus) -> WebDavView {
    WebDavView {
        enabled: status.settings.enabled,
        listen_ip: status.settings.listen_ip,
        port: status.settings.port,
        running: status.running,
        addr: status.addr.map(|addr| addr.to_string()),
        error: status.error,
    }
}

/// FTP 状态转换为视图。
fn ftp_view(status: FtpStatus) -> FtpView {
    FtpView {
        enabled: status.settings.enabled,
        ip_version: status.settings.ip_version,
        port: status.settings.port,
        passive_start: status.settings.passive_start,
        passive_end: status.settings.passive_end,
        firewall_auto_open: status.settings.firewall_auto_open,
        passive_host: status.settings.passive_host,
        running: status.running,
        addr: status.addr.map(|addr| addr.to_string()),
        error: status.error,
        firewall_open: status.firewall_open,
        firewall_error: status.firewall_error,
    }
}

/// DLNA 状态转换为视图。
fn dlna_view(status: DlnaStatus) -> DlnaView {
    DlnaView {
        enabled: status.settings.enabled,
        port: status.settings.port,
        friendly_name: status.settings.friendly_name,
        mount_ids: status.settings.mount_ids,
        running: status.running,
        addr: status.addr.map(|addr| addr.to_string()),
        error: status.error,
    }
}

/// 共享目录转换为视图。
fn mount_view(mount: Mount) -> MountView {
    MountView {
        id: mount.id,
        name: mount.name,
        path: mount.path,
    }
}

/// 用户转换为视图，丢弃密码哈希。
fn user_view(user: User) -> UserView {
    UserView {
        id: user.id,
        username: user.username,
        grants: user
            .grants
            .into_iter()
            .map(|grant| GrantView {
                mount_id: grant.mount_id,
                writable: grant.writable,
            })
            .collect(),
    }
}

impl From<FileServiceError> for ApiError {
    /// 参数错误为 400，资源不存在为 404，其余为 500（原因只记日志）。
    fn from(err: FileServiceError) -> Self {
        match err {
            FileServiceError::Invalid(msg) => ApiError::new(StatusCode::BAD_REQUEST, msg),
            FileServiceError::NotFound(id) => {
                ApiError::new(StatusCode::NOT_FOUND, format!("资源不存在: {id}"))
            }
            other => {
                tracing::error!(error = %other, "文件服务内部错误");
                ApiError::internal()
            }
        }
    }
}
