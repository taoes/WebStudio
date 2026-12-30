//! 登录授权接口：登录、登出、查询当前用户。
//!
//! token 通过请求头 `Authorization: Bearer <token>` 传递。授权服务的读写是阻塞文件 IO
//! 并包含 argon2 计算，统一放到 `spawn_blocking` 中执行，避免阻塞异步运行时。

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::header::AUTHORIZATION;
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK};

/// 登录请求体。
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    /// 用户名。
    pub username: String,
    /// 明文密码，只在内存中短暂存在，用于与哈希比对。
    pub password: String,
}

/// 登录成功的响应。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LoginResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 新签发的 token，此前签发的 token 全部失效。
    pub token: String,
    /// 登录用户名。
    pub username: String,
}

/// 当前用户信息响应。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MeResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 当前登录用户名。
    pub username: String,
}

/// 通用的成功响应（如登出）。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// `POST /api/auth/login`：校验账号密码并签发 token。
pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, ApiError> {
    let auth = state.auth.clone();
    let username = req.username.clone();
    let token = tokio::task::spawn_blocking(move || auth.login(&req.username, &req.password))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "登录任务异常退出");
            ApiError::internal()
        })??;

    Ok(Json(LoginResponse {
        ret: RET_OK,
        token,
        username,
    }))
}

/// `POST /api/auth/logout`：清空当前会话，需携带有效 token。
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<OkResponse>, ApiError> {
    let token = bearer_token(&headers)?;
    run_blocking(state, move |auth| auth.logout(&token)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// 修改密码的请求体。
#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    /// 当前密码，用于确认操作者知道原密码。
    pub old_password: String,
    /// 新密码，长度与字符要求见 `auth::MIN_PASSWORD_LEN` 与 `auth::MAX_PASSWORD_LEN`。
    pub new_password: String,
}

/// `POST /api/auth/password`：修改当前账号的密码，需携带有效 token。
///
/// 修改成功后当前 token 立即失效，前端应跳转到登录页用新密码重新登录。
pub async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    let token = bearer_token(&headers)?;
    run_blocking(state, move |auth| {
        auth.change_password(&token, &req.old_password, &req.new_password)
    })
    .await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// `GET /api/auth/me`：返回当前 token 对应的用户名，用于前端判断登录态。
pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<MeResponse>, ApiError> {
    let token = bearer_token(&headers)?;
    let username = run_blocking(state, move |auth| auth.verify_token(&token)).await?;
    Ok(Json(MeResponse {
        ret: RET_OK,
        username,
    }))
}

/// 从 `Authorization` 头中取出 Bearer token，缺失或格式不对都视为未登录。
///
/// 设为 `pub(super)` 供端口转发等同级接口复用，避免各处重复解析请求头。
pub(super) fn bearer_token(headers: &HeaderMap) -> Result<String, ApiError> {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .ok_or_else(ApiError::unauthorized)
}

/// 在阻塞线程中执行授权服务的方法，并把授权错误转换为接口错误。
async fn run_blocking<T, F>(state: AppState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&crate::auth::AuthService) -> Result<T, crate::auth::AuthError> + Send + 'static,
{
    let auth = state.auth.clone();
    tokio::task::spawn_blocking(move || f(&auth))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "授权任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}
