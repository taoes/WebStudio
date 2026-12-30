//! Cloudflare DNS 记录操作，用于 ACME 的 DNS-01 验证：创建与删除 `_acme-challenge` TXT 记录。
//!
//! 使用 Cloudflare API 令牌（需要区域的 DNS 编辑权限）。全局 API Key 不支持。
//! 令牌只放在请求头中，错误信息与日志中都不包含令牌。

use std::time::Duration;

use reqwest::RequestBuilder;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::error::SslError;

/// Cloudflare API 地址。
const API_BASE: &str = "https://api.cloudflare.com/client/v4";
/// 单次请求的超时时间。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// TXT 记录的 TTL（秒），取 Cloudflare 允许的最小值，便于验证结束后尽快失效。
const TXT_TTL: u32 = 120;

/// 已创建的 TXT 记录，用于事后删除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxtRecord {
    /// 记录所在区域（zone）的 id。
    pub zone_id: String,
    /// 记录 id。
    pub record_id: String,
}

/// Cloudflare 客户端，绑定一个 API 令牌。
pub struct Cloudflare {
    /// 复用的 HTTP 客户端。
    http: reqwest::Client,
    /// API 令牌。
    token: String,
}

/// Cloudflare 统一响应外壳。
#[derive(Deserialize)]
struct Envelope<T> {
    /// 是否成功。
    success: bool,
    /// 失败时的错误列表。
    #[serde(default)]
    errors: Vec<ApiMessage>,
    /// 成功时的结果。
    result: Option<T>,
}

/// 错误条目。
#[derive(Deserialize)]
struct ApiMessage {
    /// 面向人的错误说明。
    message: String,
}

/// 只关心 id 字段的结果（区域与记录都有 id）。
#[derive(Deserialize)]
struct IdResult {
    /// 对象 id。
    id: String,
}

impl Cloudflare {
    /// 创建客户端。令牌为空时报错，避免发出注定失败的请求。
    pub fn new(token: &str) -> Result<Self, SslError> {
        let token = token.trim().to_string();
        if token.is_empty() {
            return Err(SslError::Invalid("请填写 Cloudflare API 令牌".to_string()));
        }
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|err| SslError::Internal(format!("创建 HTTP 客户端失败: {err}")))?;
        Ok(Self { http, token })
    }

    /// 在域名所在区域创建 TXT 记录。`base_domain` 用于查找区域，`name` 为完整的记录名。
    pub async fn create_txt(&self, base_domain: &str, name: &str, content: &str) -> Result<TxtRecord, SslError> {
        let zone_id = self.find_zone(base_domain).await?;
        let url = format!("{API_BASE}/zones/{zone_id}/dns_records");
        let body = serde_json::json!({ "type": "TXT", "name": name, "content": content, "ttl": TXT_TTL });
        let created: IdResult = self.send(self.http.post(url).json(&body)).await?;
        Ok(TxtRecord {
            zone_id,
            record_id: created.id,
        })
    }

    /// 删除之前创建的 TXT 记录。
    pub async fn delete_txt(&self, record: &TxtRecord) -> Result<(), SslError> {
        let url = format!("{API_BASE}/zones/{}/dns_records/{}", record.zone_id, record.record_id);
        let _: IdResult = self.send(self.http.delete(url)).await?;
        Ok(())
    }

    /// 查找域名所在的区域：从最具体的名称开始，逐级去掉最左侧标签，直到找到区域。
    ///
    /// 例如 `a.b.example.com` 依次尝试 `a.b.example.com`、`b.example.com`、`example.com`。
    async fn find_zone(&self, domain: &str) -> Result<String, SslError> {
        let labels: Vec<&str> = domain.split('.').collect();
        for start in 0..labels.len().saturating_sub(1) {
            let candidate = labels[start..].join(".");
            let url = format!("{API_BASE}/zones?name={candidate}&per_page=1");
            let zones: Vec<IdResult> = self.send(self.http.get(url)).await?;
            if let Some(zone) = zones.into_iter().next() {
                return Ok(zone.id);
            }
        }
        Err(SslError::Acme(format!(
            "未在 Cloudflare 中找到域名 {domain} 所在的区域，请确认令牌具有该区域的 DNS 编辑权限"
        )))
    }

    /// 发送请求并解析统一响应。`success` 为 false 时把 Cloudflare 的错误说明返回给用户。
    async fn send<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, SslError> {
        let response = request
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|err| SslError::Acme(format!("访问 Cloudflare 失败: {err}")))?;
        let envelope: Envelope<T> = response
            .json()
            .await
            .map_err(|err| SslError::Acme(format!("Cloudflare 返回内容无法解析: {err}")))?;
        match (envelope.success, envelope.result) {
            (true, Some(result)) => Ok(result),
            _ => {
                let detail = envelope
                    .errors
                    .iter()
                    .map(|item| item.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ");
                Err(SslError::Acme(format!("Cloudflare 接口返回错误: {detail}")))
            }
        }
    }
}
