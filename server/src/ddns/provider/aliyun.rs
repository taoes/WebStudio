//! 阿里云云解析（Alidns）客户端。
//!
//! 接口采用 RPC 风格的 GET 请求，参数按名称排序后做 HMAC-SHA1 签名（签名规范见阿里云
//! “公共请求参数”文档）。更新策略为“先查后改，没有则建”：
//!
//! 1. `DescribeSubDomainRecords` 查询子域名下同类型、同线路的记录；
//! 2. 找到记录且值相同 → `Unchanged`；值不同 → `UpdateDomainRecord`；
//! 3. 没有记录 → `AddDomainRecord`。
//!
//! 签名与请求构造是纯函数，便于单元测试；真正的网络调用只在 `call` 中发生。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use sha1::Sha1;

use super::{Credentials, ProviderError, UpsertOutcome, UpsertRequest};

/// 阿里云云解析的默认接口地址。
pub const DEFAULT_ENDPOINT: &str = "https://alidns.aliyuncs.com/";
/// 接口版本号。
pub const API_VERSION: &str = "2015-01-09";
/// TTL 为 0（自动）时使用的默认值（秒）。
pub const DEFAULT_TTL: u32 = 600;
/// 线路为空时使用的默认线路标识。
pub const DEFAULT_LINE: &str = "default";

/// RFC 3986 的非保留字符集合：字母、数字与 `-_.~` 不编码，其余全部编码。
/// 阿里云要求签名时 `*` 必须编码为 `%2A`、空格为 `%20`，因此不能使用 `application/x-www-form-urlencoded` 规则。
const RFC3986: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

/// 阿里云客户端。持有凭据与已构造好的 HTTP 客户端，地址可替换以便测试。
#[derive(Debug)]
pub struct AliyunClient {
    /// 接口地址，默认 [`DEFAULT_ENDPOINT`]。
    endpoint: String,
    /// 访问凭据。
    credentials: Credentials,
    /// HTTP 客户端，协议族与代理由调用方决定。
    http: reqwest::Client,
}

/// 云解析中的一条记录（只保留本模块需要的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliRecord {
    /// 记录 id，修改时需要。
    pub record_id: String,
    /// 相对名。
    pub rr: String,
    /// 记录类型字符串，如 `AAAA`。
    pub record_type: String,
    /// 记录值。
    pub value: String,
    /// 线路。
    pub line: String,
}

impl AliyunClient {
    /// 使用默认接口地址创建客户端。
    pub fn new(credentials: Credentials, http: reqwest::Client) -> Self {
        Self::with_endpoint(DEFAULT_ENDPOINT, credentials, http)
    }

    /// 指定接口地址创建客户端，主要用于测试时指向本地模拟服务。
    pub fn with_endpoint(endpoint: &str, credentials: Credentials, http: reqwest::Client) -> Self {
        Self {
            endpoint: endpoint.to_string(),
            credentials,
            http,
        }
    }

    /// 创建或更新一条记录，返回本次结果。
    pub async fn upsert(&self, request: &UpsertRequest) -> Result<UpsertOutcome, ProviderError> {
        let line = normalize_line(&request.line);
        let ttl = if request.ttl == 0 { DEFAULT_TTL } else { request.ttl };
        let record_type = request.record_type.as_str();
        let sub_domain = if request.rr == "@" {
            request.zone.clone()
        } else {
            request.fqdn.clone()
        };

        let describe = self
            .call(
                "DescribeSubDomainRecords",
                &[("SubDomain", sub_domain.as_str()), ("Type", record_type)],
            )
            .await?;
        let existing = parse_records(&describe)?
            .into_iter()
            .find(|record| record.rr == request.rr && record.record_type == record_type && record.line == line);

        match existing {
            Some(record) if record.value == request.value => Ok(UpsertOutcome::Unchanged),
            Some(record) => {
                self.call(
                    "UpdateDomainRecord",
                    &[
                        ("RecordId", record.record_id.as_str()),
                        ("RR", request.rr.as_str()),
                        ("Type", record_type),
                        ("Value", request.value.as_str()),
                        ("TTL", &ttl.to_string()),
                        ("Line", line.as_str()),
                    ],
                )
                .await?;
                Ok(UpsertOutcome::Updated)
            }
            None => {
                self.call(
                    "AddDomainRecord",
                    &[
                        ("DomainName", request.zone.as_str()),
                        ("RR", request.rr.as_str()),
                        ("Type", record_type),
                        ("Value", request.value.as_str()),
                        ("TTL", &ttl.to_string()),
                        ("Line", line.as_str()),
                    ],
                )
                .await?;
                Ok(UpsertOutcome::Created)
            }
        }
    }

    /// 发起一次签名的 API 调用，返回解析后的 JSON。
    /// 返回体含 `Code` 字段时视为业务错误，统一转为 [`ProviderError::Api`]。
    async fn call(&self, action: &str, params: &[(&str, &str)]) -> Result<Value, ProviderError> {
        let query = build_signed_query(
            action,
            params,
            &self.credentials.access_key_id,
            &self.credentials.access_key_secret,
            &timestamp_now(),
            &next_nonce(),
        );
        let url = format!("{}?{}", self.endpoint, query);
        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|err| ProviderError::Transport(format!("阿里云接口请求失败: {err}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|err| ProviderError::Transport(format!("读取阿里云返回内容失败: {err}")))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|_| ProviderError::Parse(format!("阿里云返回了非 JSON 内容（HTTP {status}）")))?;
        if let Some(code) = value.get("Code").and_then(Value::as_str) {
            let message = value.get("Message").and_then(Value::as_str).unwrap_or("");
            return Err(ProviderError::Api(format!("{code}: {message}")));
        }
        Ok(value)
    }
}

/// 线路为空时使用默认线路。
fn normalize_line(line: &str) -> String {
    let line = line.trim();
    if line.is_empty() { DEFAULT_LINE.to_string() } else { line.to_string() }
}

/// 构造签名后的查询串（不含域名部分）。
///
/// 公共参数与动作参数合并后按名称排序，计算签名，最后追加 `Signature`。
/// 签名原文为 `GET&%2F&` + 编码后的规范化查询串，密钥为 `AccessKeySecret&`。
pub fn build_signed_query(
    action: &str,
    params: &[(&str, &str)],
    access_key_id: &str,
    access_key_secret: &str,
    timestamp: &str,
    nonce: &str,
) -> String {
    let mut all: BTreeMap<String, String> = BTreeMap::new();
    all.insert("Format".to_string(), "JSON".to_string());
    all.insert("Version".to_string(), API_VERSION.to_string());
    all.insert("AccessKeyId".to_string(), access_key_id.to_string());
    all.insert("SignatureMethod".to_string(), "HMAC-SHA1".to_string());
    all.insert("Timestamp".to_string(), timestamp.to_string());
    all.insert("SignatureVersion".to_string(), "1.0".to_string());
    all.insert("SignatureNonce".to_string(), nonce.to_string());
    all.insert("Action".to_string(), action.to_string());
    for (key, value) in params {
        all.insert((*key).to_string(), (*value).to_string());
    }

    let canonical = canonical_query(&all);
    let signature = sign(&canonical, access_key_secret);
    format!("{canonical}&Signature={}", encode(&signature))
}

/// 规范化查询串：键值分别编码后按键名排序（`BTreeMap` 已按字节序排序），用 `&` 连接。
pub fn canonical_query(params: &BTreeMap<String, String>) -> String {
    params
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// 计算 HMAC-SHA1 签名，返回 Base64 字符串。
pub fn sign(canonical: &str, access_key_secret: &str) -> String {
    let string_to_sign = format!("GET&{}&{}", encode("/"), encode(canonical));
    let key = format!("{access_key_secret}&");
    // HMAC 接受任意长度的密钥，这里不会失败；若真失败则返回空签名，由服务端拒绝并给出明确错误。
    let Ok(mut mac) = Hmac::<Sha1>::new_from_slice(key.as_bytes()) else {
        return String::new();
    };
    mac.update(string_to_sign.as_bytes());
    STANDARD.encode(mac.finalize().into_bytes())
}

/// 按 RFC 3986 编码一个参数片段。
fn encode(text: &str) -> String {
    utf8_percent_encode(text, RFC3986).to_string()
}

/// 当前 UTC 时间，格式 `YYYY-MM-DDThh:mm:ssZ`，阿里云要求的形式。
fn timestamp_now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// 生成签名随机数。同一进程内由纳秒时间与自增计数组成，保证短时间内不重复即可。
fn next_nonce() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// 从 `DescribeSubDomainRecords` 的返回中取出记录列表。缺失字段时对应位置给空字符串。
pub fn parse_records(value: &Value) -> Result<Vec<AliRecord>, ProviderError> {
    let Some(items) = value.pointer("/DomainRecords/Record") else {
        return Ok(Vec::new());
    };
    let items = items
        .as_array()
        .ok_or_else(|| ProviderError::Parse("阿里云返回的记录列表格式不正确".to_string()))?;
    let text = |item: &Value, key: &str| item.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    Ok(items
        .iter()
        .map(|item| AliRecord {
            record_id: text(item, "RecordId"),
            rr: text(item, "RR"),
            record_type: text(item, "Type"),
            value: text(item, "Value"),
            line: text(item, "Line"),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 编码_星号与空格按规范编码() {
        assert_eq!(encode("*.draw-x.com"), "%2A.draw-x.com");
        assert_eq!(encode("a b"), "a%20b");
        assert_eq!(encode("-_.~"), "-_.~");
    }

    #[test]
    fn 规范化查询串_按键名排序() {
        let mut params = BTreeMap::new();
        params.insert("Zeta".to_string(), "1".to_string());
        params.insert("Alpha".to_string(), "2 3".to_string());
        assert_eq!(canonical_query(&params), "Alpha=2%203&Zeta=1");
    }

    #[test]
    fn 签名_相同输入结果稳定且随密钥变化() {
        let a = sign("Action=AddDomainRecord", "secret-1");
        let b = sign("Action=AddDomainRecord", "secret-1");
        let c = sign("Action=AddDomainRecord", "secret-2");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(!a.is_empty());
    }

    #[test]
    fn 签名查询串_包含公共参数与签名() {
        let query = build_signed_query(
            "DescribeSubDomainRecords",
            &[("SubDomain", "web.draw-x.com")],
            "ak",
            "sk",
            "2026-12-30T00:00:00Z",
            "n1",
        );
        assert!(query.starts_with("AccessKeyId=ak&Action=DescribeSubDomainRecords&"));
        assert!(query.contains("SubDomain=web.draw-x.com"));
        assert!(query.contains("Timestamp=2026-12-30T00%3A00%3A00Z"));
        assert!(query.contains("&Signature="));
    }

    #[test]
    fn 解析记录_字段齐全() {
        let value = serde_json::json!({
            "DomainRecords": {"Record": [
                {"RecordId": "1", "RR": "web", "Type": "AAAA", "Value": "2408::1", "Line": "default"}
            ]}
        });
        let records = parse_records(&value).expect("应能解析");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].record_id, "1");
        assert_eq!(records[0].value, "2408::1");
    }

    #[test]
    fn 解析记录_无记录时为空() {
        let value = serde_json::json!({"DomainRecords": {"Record": []}});
        assert!(parse_records(&value).expect("应能解析").is_empty());
        assert!(parse_records(&serde_json::json!({})).expect("应能解析").is_empty());
    }

    #[test]
    fn 线路_空值使用默认线路() {
        assert_eq!(normalize_line(""), "default");
        assert_eq!(normalize_line(" telecom "), "telecom");
    }
}
