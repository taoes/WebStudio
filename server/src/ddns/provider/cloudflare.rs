//! Cloudflare DNS 客户端。
//!
//! 接口为 RESTful JSON，使用 API 令牌（`Authorization: Bearer <令牌>`）认证。
//! 更新策略与 lucky 保持一致，分三步：
//!
//! 1. `GET /zones?name=<主域名>&status=active` 查询区域 id，必须恰好匹配一个区域；
//! 2. `GET /zones/{id}/dns_records?type=&name=` 查询同名、同类型的记录；
//! 3. 有记录 → 逐条比对值，值不同则 `PUT` 修改（保留原有的 `proxied` 设置）；没有记录 → `POST` 新增。
//!
//! 注意事项：
//! - Cloudflare 不支持“线路”概念，`line` 字段被忽略；
//! - TTL 为 0 时使用 1，即 Cloudflare 的“自动”；
//! - 新增记录默认不开启橙色云朵代理（`proxied = false`），与 lucky 一致。
//!
//! 响应统一为 `{ "success": bool, "errors": [...], "result": ... }`，`success` 为 false 时转为 [`ProviderError::Api`]。
//! 解析与请求构造是纯函数，便于单元测试；网络调用只发生在 [`CloudflareClient::call`]。

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

use super::{Credentials, ProviderError, UpsertOutcome, UpsertRequest};

/// Cloudflare API 的根地址（含版本路径）。
pub const DEFAULT_BASE_URL: &str = "https://api.cloudflare.com/client/v4";
/// TTL 为 0（自动）时使用的取值，Cloudflare 中 1 表示自动。
pub const AUTO_TTL: u32 = 1;

/// 查询参数的编码集合：字母、数字与 `-_.~` 不编码，其余编码。域名中的 `.` 保持原样，便于阅读日志。
const QUERY_SET: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

/// Cloudflare 客户端。持有令牌与已构造好的 HTTP 客户端，地址可替换以便测试。
#[derive(Debug)]
pub struct CloudflareClient {
    /// API 根地址，默认 [`DEFAULT_BASE_URL`]。
    base_url: String,
    /// API 令牌，保存在任务配置的 `access_key_secret` 中。
    token: String,
    /// HTTP 客户端，协议族与代理由调用方决定。
    http: reqwest::Client,
}

/// Cloudflare 中的一条记录（只保留本模块需要的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfRecord {
    /// 记录 id，修改时需要。
    pub id: String,
    /// 记录值。
    pub content: String,
    /// 是否开启代理（橙色云朵），修改时原样保留。
    pub proxied: bool,
}

impl CloudflareClient {
    /// 使用默认地址创建客户端。令牌取自 `credentials.access_key_secret`，`access_key_id` 不使用。
    pub fn new(credentials: Credentials, http: reqwest::Client) -> Self {
        Self::with_base_url(DEFAULT_BASE_URL, credentials, http)
    }

    /// 指定根地址创建客户端，主要用于测试时指向本地模拟服务。
    pub fn with_base_url(base_url: &str, credentials: Credentials, http: reqwest::Client) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            token: credentials.access_key_secret,
            http,
        }
    }

    /// 创建或更新一条记录，返回本次结果。
    pub async fn upsert(&self, request: &UpsertRequest) -> Result<UpsertOutcome, ProviderError> {
        let zones = self
            .call(reqwest::Method::GET, &format!("/zones?name={}&status=active&per_page=50", encode(&request.zone)), None)
            .await?;
        let zone_id = parse_zone_id(&zones, &request.zone)?;

        let type_name = request.record_type.as_str();
        let ttl = if request.ttl == 0 { AUTO_TTL } else { request.ttl };
        let existing = self
            .call(
                reqwest::Method::GET,
                &format!(
                    "/zones/{zone_id}/dns_records?type={}&name={}&per_page=50",
                    encode(type_name),
                    encode(&request.fqdn)
                ),
                None,
            )
            .await?;
        let records = parse_records(&existing)?;

        if records.is_empty() {
            let body = json!({
                "type": type_name,
                "name": request.fqdn,
                "content": request.value,
                "ttl": ttl,
                "proxied": false,
            });
            self.call(reqwest::Method::POST, &format!("/zones/{zone_id}/dns_records"), Some(body))
                .await?;
            return Ok(UpsertOutcome::Created);
        }

        let mut updated = false;
        for record in records {
            if record.content == request.value {
                continue;
            }
            let body = json!({
                "type": type_name,
                "name": request.fqdn,
                "content": request.value,
                "ttl": ttl,
                "proxied": record.proxied,
            });
            self.call(
                reqwest::Method::PUT,
                &format!("/zones/{zone_id}/dns_records/{}", record.id),
                Some(body),
            )
            .await?;
            updated = true;
        }
        Ok(if updated {
            UpsertOutcome::Updated
        } else {
            UpsertOutcome::Unchanged
        })
    }

    /// 发起一次带令牌的请求，返回响应中的 `result` 字段。
    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value, ProviderError> {
        let url = format!("{}{}", self.base_url, path);
        let mut builder = self.http.request(method, &url).bearer_auth(&self.token);
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        let response = builder
            .send()
            .await
            .map_err(|err| ProviderError::Transport(format!("Cloudflare 接口请求失败: {err}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|err| ProviderError::Transport(format!("读取 Cloudflare 返回内容失败: {err}")))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|_| ProviderError::Parse(format!("Cloudflare 返回了非 JSON 内容（HTTP {status}）")))?;
        check_response(&value)
    }
}

/// 编码一个查询参数或路径片段。
fn encode(text: &str) -> String {
    utf8_percent_encode(text, QUERY_SET).to_string()
}

/// 检查统一响应格式：`success` 为 true 时返回 `result`，否则把 `errors` 转为可读的错误说明。
pub fn check_response(value: &Value) -> Result<Value, ProviderError> {
    if value.get("success").and_then(Value::as_bool) == Some(true) {
        return Ok(value.get("result").cloned().unwrap_or(Value::Null));
    }
    let messages: Vec<String> = value
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .map(|error| {
                    let code = error.get("code").and_then(Value::as_i64).map(|code| code.to_string()).unwrap_or_default();
                    let message = error.get("message").and_then(Value::as_str).unwrap_or("未知错误");
                    if code.is_empty() {
                        message.to_string()
                    } else {
                        format!("{code}: {message}")
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let text = if messages.is_empty() {
        "Cloudflare 返回失败且没有错误说明".to_string()
    } else {
        messages.join("；")
    };
    Err(ProviderError::Api(text))
}

/// 从区域列表中取出区域 id。必须恰好一个匹配，与 lucky 一致：没有或有多个都视为失败。
pub fn parse_zone_id(result: &Value, zone: &str) -> Result<String, ProviderError> {
    let zones = result
        .as_array()
        .ok_or_else(|| ProviderError::Parse("Cloudflare 返回的区域列表格式不正确".to_string()))?;
    match zones.as_slice() {
        [only] => only
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| ProviderError::Parse("Cloudflare 返回的区域缺少 id".to_string())),
        [] => Err(ProviderError::Api(format!("未找到活动中的区域 {zone}，请确认令牌所属账号下有该域名"))),
        _ => Err(ProviderError::Api(format!("区域 {zone} 匹配到多个结果，无法确定要修改哪一个"))),
    }
}

/// 从记录列表中取出本模块需要的字段。缺失字段时取安全默认值（空串或 false）。
pub fn parse_records(result: &Value) -> Result<Vec<CfRecord>, ProviderError> {
    let items = result
        .as_array()
        .ok_or_else(|| ProviderError::Parse("Cloudflare 返回的记录列表格式不正确".to_string()))?;
    Ok(items
        .iter()
        .map(|item| CfRecord {
            id: item.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            content: item.get("content").and_then(Value::as_str).unwrap_or("").to_string(),
            proxied: item.get("proxied").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 统一响应_成功返回结果() {
        let value = json!({"success": true, "errors": [], "result": [1, 2]});
        assert_eq!(check_response(&value).expect("成功"), json!([1, 2]));
    }

    #[test]
    fn 统一响应_失败拼接错误说明() {
        let value = json!({"success": false, "errors": [{"code": 9109, "message": "Invalid access token"}]});
        let err = check_response(&value).expect_err("应失败");
        assert_eq!(err.to_string(), "9109: Invalid access token");
    }

    #[test]
    fn 统一响应_失败且无说明() {
        let err = check_response(&json!({"success": false})).expect_err("应失败");
        assert!(err.to_string().contains("没有错误说明"));
    }

    #[test]
    fn 区域_恰好一个才可用() {
        let one = json!([{"id": "z1", "name": "draw-x.com"}]);
        assert_eq!(parse_zone_id(&one, "draw-x.com").expect("应唯一"), "z1");
        assert!(parse_zone_id(&json!([]), "draw-x.com").is_err());
        let two = json!([{"id": "z1"}, {"id": "z2"}]);
        assert!(parse_zone_id(&two, "draw-x.com").unwrap_err().to_string().contains("多个"));
    }

    #[test]
    fn 记录_解析字段并给默认值() {
        let value = json!([
            {"id": "r1", "content": "2408::1", "proxied": true},
            {"id": "r2"}
        ]);
        let records = parse_records(&value).expect("应能解析");
        assert_eq!(records[0], CfRecord { id: "r1".into(), content: "2408::1".into(), proxied: true });
        assert_eq!(records[1], CfRecord { id: "r2".into(), content: String::new(), proxied: false });
    }

    #[test]
    fn 查询参数编码保留域名符号() {
        assert_eq!(encode("web.draw-x.com"), "web.draw-x.com");
        assert_eq!(encode("a b"), "a%20b");
    }
}
