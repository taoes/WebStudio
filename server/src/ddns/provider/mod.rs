//! DNS 服务商适配层。
//!
//! 对上层只暴露统一的 [`Provider::upsert`]：给定记录的名称、类型、值、TTL 与线路，
//! 由服务商实现决定“查询、新增还是修改”，并返回本次结果。
//!
//! 新增服务商的步骤：在 [`ProviderKind`] 中加变体，在本目录新建文件实现客户端，
//! 再在 [`Provider::new`] 与 [`Provider::upsert`] 中分派即可；上层调度逻辑无需改动。

pub mod aliyun;
pub mod cloudflare;

use crate::ddns::model::{ProviderKind, RecordType};

/// 服务商访问凭据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    /// AccessKey ID。
    pub access_key_id: String,
    /// AccessKey Secret。
    pub access_key_secret: String,
}

/// 一次记录更新请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertRequest {
    /// 主域名，如 `example.com`。
    pub zone: String,
    /// 完整域名，如 `web.example.com`，用于查询。
    pub fqdn: String,
    /// 相对名，如 `web`，根域名为 `@`。
    pub rr: String,
    /// 记录类型。
    pub record_type: RecordType,
    /// 记录值（已渲染的 IP 或固定值）。
    pub value: String,
    /// TTL（秒），0 表示使用服务商默认值。
    pub ttl: u32,
    /// 线路，空表示默认线路。
    pub line: String,
}

/// 服务商返回的操作结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpsertOutcome {
    /// 新建了记录。
    Created,
    /// 修改了已有记录的值。
    Updated,
    /// 记录值已经是目标值，未做修改。
    Unchanged,
}

/// 服务商调用错误。
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// 服务商返回了业务错误，内容为“错误码: 说明”。
    #[error("{0}")]
    Api(String),
    /// 网络层失败（连接、超时、读取）。
    #[error("{0}")]
    Transport(String),
    /// 返回内容无法解析。
    #[error("{0}")]
    Parse(String),
}

/// 已绑定凭据的服务商客户端。以枚举分派，避免为异步方法引入额外的动态分发机制。
#[derive(Debug)]
pub enum Provider {
    /// 阿里云云解析。
    Aliyun(aliyun::AliyunClient),
    /// Cloudflare DNS。
    Cloudflare(cloudflare::CloudflareClient),
}

impl Provider {
    /// 按服务商类型创建客户端。`http` 由调用方构造，已决定协议族与代理。
    pub fn new(kind: ProviderKind, credentials: Credentials, http: reqwest::Client) -> Self {
        match kind {
            ProviderKind::Aliyun => Self::Aliyun(aliyun::AliyunClient::new(credentials, http)),
            ProviderKind::Cloudflare => Self::Cloudflare(cloudflare::CloudflareClient::new(credentials, http)),
        }
    }

    /// 创建或更新一条记录，返回本次结果。
    pub async fn upsert(&self, request: &UpsertRequest) -> Result<UpsertOutcome, ProviderError> {
        match self {
            Self::Aliyun(client) => client.upsert(request).await,
            Self::Cloudflare(client) => client.upsert(request).await,
        }
    }
}
