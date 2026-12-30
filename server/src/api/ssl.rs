//! SSL 证书接口：`/api/ssl/*`，全部需要登录。
//!
//! 请求与响应字段使用 snake_case，与前端 `services/ssl.ts` 的约定一致。
//! 响应中永远不包含私钥、Cloudflare 令牌与 EAB HMAC Key。写操作放到 `spawn_blocking` 中执行。

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK, parse_enum, require_login};
use crate::ssl::{AcmeInput, CaKind, CertRecord, CertSource, EabCredential, KeyAlgorithm, SslError};

/// ACME 申请配置的视图，不含令牌与 EAB 密钥。
#[derive(Debug, Serialize)]
pub struct AcmeView {
    /// 颁发机构：`letsencrypt`、`letsencrypt_staging`、`zerossl`、`self_signed`、`custom`。
    pub ca: String,
    /// 实际使用的 ACME 目录地址，自签证书为空字符串。
    pub ca_url: String,
    /// 账户邮箱。
    pub email: String,
    /// 私钥算法，如 `RSA2048`。
    pub key_algorithm: String,
    /// 是否自动续期。
    pub auto_renew: bool,
    /// 是否启用了 EAB 凭据。
    pub eab: bool,
}

/// 证书的视图，即接口返回的单条证书。
#[derive(Debug, Serialize)]
pub struct CertView {
    /// 记录 id。
    pub id: String,
    /// 备注。
    pub remark: String,
    /// 添加方式：`upload`、`paste`、`acme`。
    pub source: String,
    /// 状态：`ready`、`issuing`、`failed`。
    pub status: String,
    /// 域名或 IP 列表。
    pub domains: Vec<String>,
    /// 生效时间（Unix 秒），0 表示未知。
    pub not_before: i64,
    /// 到期时间（Unix 秒），0 表示未知。
    pub not_after: i64,
    /// 最近一次失败的原因，空字符串表示无。
    pub error: String,
    /// ACME 配置，非 ACME 来源为 null。
    pub acme: Option<AcmeView>,
    /// 创建时间（Unix 秒）。
    pub created_at: i64,
    /// 更新时间（Unix 秒）。
    pub updated_at: i64,
}

impl From<&CertRecord> for CertView {
    /// 裁剪掉私钥与令牌，只保留页面需要的字段。
    fn from(cert: &CertRecord) -> Self {
        Self {
            id: cert.id.clone(),
            remark: cert.remark.clone(),
            source: token(&cert.source),
            status: token(&cert.status),
            domains: cert.domains.clone(),
            not_before: cert.not_before,
            not_after: cert.not_after,
            error: cert.error.clone(),
            acme: cert.acme.as_ref().map(|acme| AcmeView {
                ca: token(&acme.ca),
                ca_url: acme.ca_url.clone(),
                email: acme.email.clone(),
                key_algorithm: token(&acme.key_algorithm),
                auto_renew: acme.auto_renew,
                eab: acme.eab.is_some(),
            }),
            created_at: cert.created_at,
            updated_at: cert.updated_at,
        }
    }
}

/// 把枚举序列化为其字符串取值（如 `letsencrypt`）。
fn token<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// 证书列表响应。
#[derive(Debug, Serialize)]
pub struct ListResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 证书列表。
    pub certs: Vec<CertView>,
    /// 配置加载时的问题提示。
    pub warnings: Vec<String>,
}

/// 单条证书响应。
#[derive(Debug, Serialize)]
pub struct CertResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 证书。
    pub cert: CertView,
}

/// 仅返回成功状态的响应。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// 导入证书的请求体。
#[derive(Debug, Deserialize)]
pub struct ImportBody {
    /// 备注，可留空。
    #[serde(default)]
    pub remark: String,
    /// 添加方式：`upload` 或 `paste`。
    pub source: String,
    /// 证书链（PEM）。
    pub cert_pem: String,
    /// 私钥（PEM）。
    pub key_pem: String,
}

/// EAB 凭据的请求体。
#[derive(Debug, Deserialize)]
pub struct EabBody {
    /// EAB Key ID。
    pub kid: String,
    /// EAB HMAC Key。
    pub hmac_key: String,
}

/// ACME 申请（或自签证书）的请求体。
#[derive(Debug, Deserialize)]
pub struct AcmeBody {
    /// 备注，可留空。
    #[serde(default)]
    pub remark: String,
    /// 颁发机构。
    pub ca: String,
    /// 自定义目录地址，仅 `custom` 时使用。
    #[serde(default)]
    pub ca_url: String,
    /// EAB 凭据，未启用时为 null。
    #[serde(default)]
    pub eab: Option<EabBody>,
    /// 域名列表。
    #[serde(default)]
    pub domains: Vec<String>,
    /// 邮箱，可留空。
    #[serde(default)]
    pub email: String,
    /// 私钥算法。
    pub key_algorithm: String,
    /// Cloudflare API 令牌，自签证书时忽略。
    #[serde(default)]
    pub cf_token: String,
    /// 是否自动续期。
    #[serde(default)]
    pub auto_renew: bool,
}

/// `GET /api/ssl/certs`：返回全部证书。
pub async fn list_certs(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<ListResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let certs = state.ssl.list().iter().map(CertView::from).collect();
    Ok(Json(ListResponse {
        ret: RET_OK,
        certs,
        warnings: state.ssl.warnings().to_vec(),
    }))
}

/// `POST /api/ssl/certs/import`：导入上传或粘贴的证书与私钥。
pub async fn import_cert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ImportBody>,
) -> Result<Json<CertResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let source: CertSource = parse_enum(&body.source, "添加方式")?;
    let manager = state.ssl.clone();
    let cert = run_blocking(move || manager.import(&body.remark, source, &body.cert_pem, &body.key_pem)).await?;
    Ok(Json(CertResponse {
        ret: RET_OK,
        cert: CertView::from(&cert),
    }))
}

/// `POST /api/ssl/certs/acme`：提交 ACME 申请；自签证书会同步生成。
pub async fn create_acme(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AcmeBody>,
) -> Result<Json<CertResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let input = AcmeInput {
        remark: body.remark,
        ca: parse_enum::<CaKind>(&body.ca, "颁发机构")?,
        ca_url: body.ca_url,
        eab: body.eab.map(|eab| EabCredential {
            kid: eab.kid,
            hmac_key: eab.hmac_key,
        }),
        domains: body.domains,
        email: body.email,
        key_algorithm: parse_enum::<KeyAlgorithm>(&body.key_algorithm, "算法")?,
        cf_token: body.cf_token,
        auto_renew: body.auto_renew,
    };
    let manager = state.ssl.clone();
    let cert = run_blocking(move || manager.create_acme(input)).await?;
    Ok(Json(CertResponse {
        ret: RET_OK,
        cert: CertView::from(&cert),
    }))
}

/// `POST /api/ssl/certs/{id}/renew`：重新申请一张 ACME 证书。
pub async fn renew_cert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<CertResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.ssl.clone();
    let cert = run_blocking(move || manager.renew(&id)).await?;
    Ok(Json(CertResponse {
        ret: RET_OK,
        cert: CertView::from(&cert),
    }))
}

/// `DELETE /api/ssl/certs/{id}`：删除证书记录。
pub async fn delete_cert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.ssl.clone();
    run_blocking(move || manager.delete(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// 在阻塞线程中执行证书操作，并把 join 错误转换为内部错误。
async fn run_blocking<T, F>(task: F) -> Result<T, ApiError>
where
    F: FnOnce() -> Result<T, SslError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "证书任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}
