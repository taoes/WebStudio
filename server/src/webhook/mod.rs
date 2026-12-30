//! 通用 Webhook：把占位符替换后的 HTTP 请求发送出去，支持重试与返回内容校验。
//!
//! 本模块与业务无关：调用方提供请求模板和变量表，模块负责渲染、发送、重试与结果判定。
//! 占位符形式为 `{变量名}`，变量名只能由字母、数字与下划线组成；
//! 未提供的变量保持原样（不会被替换为空），便于调用方通过 [`missing_variables`] 判断缺失。
//! JSON 正文中的花括号只要内容不是合法变量名（如 `{ "a": 1 }`），就不会被误替换。

use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::Method;

use crate::netutil::{NetError, http};

/// 重试之间的等待时间。
const RETRY_DELAY: Duration = Duration::from_secs(1);
/// 允许的最大重试次数（不含首次请求）。
pub const MAX_RETRIES: u32 = 10;

/// 一次 Webhook 调用的完整描述，所有字段都是未渲染的模板。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookRequest {
    /// 请求地址模板。
    pub url: String,
    /// 请求方法，如 `GET`、`POST`。
    pub method: String,
    /// 请求头，每项为 `(名称, 值模板)`。
    pub headers: Vec<(String, String)>,
    /// 请求体模板，`GET` 时可以为空。
    pub body: String,
    /// 失败后的重试次数，0 表示不重试，上限为 [`MAX_RETRIES`]。
    pub retries: u32,
    /// 返回内容必须包含的文本；为空表示只看 HTTP 状态码。
    pub success_keyword: String,
}

/// Webhook 的执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookOutcome {
    /// 最终是否成功。
    pub success: bool,
    /// 实际发起的请求次数（含首次）。
    pub attempts: u32,
    /// 最后一次响应的 HTTP 状态码；请求未得到响应时为 `None`。
    pub status: Option<u16>,
    /// 面向用户的说明，成功时为简短结果，失败时为原因。
    pub message: String,
}

/// 用变量表渲染模板。单次扫描完成替换，变量值中出现的花括号不会被二次替换。
///
/// 未知变量保持原样，例如模板 `{ip}-{unknown}` 渲染为 `1.2.3.4-{unknown}`。
pub fn render(template: &str, variables: &BTreeMap<String, String>) -> String {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) if is_variable_name(&after[..end]) => {
                let name = &after[..end];
                match variables.get(name) {
                    Some(value) => output.push_str(value),
                    None => {
                        output.push('{');
                        output.push_str(name);
                        output.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                output.push('{');
                rest = after;
            }
        }
    }
    output.push_str(rest);
    output
}

/// 找出模板中引用、但变量表里没有提供的变量名（去重，按出现顺序）。
pub fn missing_variables(template: &str, variables: &BTreeMap<String, String>) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) if is_variable_name(&after[..end]) => {
                let name = &after[..end];
                if !variables.contains_key(name) && !missing.iter().any(|known| known == name) {
                    missing.push(name.to_string());
                }
                rest = &after[end + 1..];
            }
            _ => rest = after,
        }
    }
    missing
}

/// 解析多行请求头文本，每行格式为 `名称: 值`。
///
/// 空行被忽略；没有冒号或名称为空的行同样忽略，不报错，由保存时的校验负责提示。
pub fn parse_headers(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            let name = name.trim();
            (!name.is_empty()).then(|| (name.to_string(), value.trim().to_string()))
        })
        .collect()
}

/// 校验请求方法是否受支持。
pub fn is_supported_method(method: &str) -> bool {
    matches!(method.trim().to_ascii_uppercase().as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE")
}

/// 执行 Webhook：渲染模板、发送请求，失败时按 `retries` 重试。
///
/// 成功条件：HTTP 状态码为 2xx，且（若配置了 `success_keyword`）返回内容包含该文本。
/// 客户端构造失败（如代理地址错误）时直接返回失败，不发起请求。
pub async fn send(request: &WebhookRequest, variables: &BTreeMap<String, String>, timeout: Duration, proxy: &str) -> WebhookOutcome {
    let client = match http::client(timeout, None, proxy) {
        Ok(client) => client,
        Err(err) => return failed(0, None, err),
    };
    let method = match Method::from_bytes(request.method.trim().to_ascii_uppercase().as_bytes()) {
        Ok(method) => method,
        Err(_) => {
            return failed(0, None, NetError::InvalidArgument(format!("不支持的请求方法: {}", request.method)));
        }
    };
    let url = render(&request.url, variables);
    let body = render(&request.body, variables);
    let retries = request.retries.min(MAX_RETRIES);
    let total_attempts = retries + 1;

    let mut last_status = None;
    let mut last_message = String::new();
    for attempt in 1..=total_attempts {
        let mut builder = client.request(method.clone(), &url);
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), render(value, variables));
        }
        if !body.is_empty() && method != Method::GET {
            builder = builder.body(body.clone());
        }
        match builder.send().await {
            Ok(response) => {
                let status = response.status();
                last_status = Some(status.as_u16());
                match response.text().await {
                    Ok(text) => {
                        if !status.is_success() {
                            last_message = format!("返回状态 {status}");
                        } else if !request.success_keyword.is_empty() && !text.contains(&request.success_keyword) {
                            last_message = "返回内容中没有成功标识".to_string();
                        } else {
                            return WebhookOutcome {
                                success: true,
                                attempts: attempt,
                                status: last_status,
                                message: format!("返回状态 {status}"),
                            };
                        }
                    }
                    Err(err) => last_message = format!("读取返回内容失败: {err}"),
                }
            }
            Err(err) => {
                last_status = None;
                last_message = format!("请求失败: {err}");
            }
        }
        if attempt < total_attempts {
            tokio::time::sleep(RETRY_DELAY).await;
        }
    }
    WebhookOutcome {
        success: false,
        attempts: total_attempts,
        status: last_status,
        message: last_message,
    }
}

/// 构造失败结果。
fn failed(attempts: u32, status: Option<u16>, err: NetError) -> WebhookOutcome {
    WebhookOutcome {
        success: false,
        attempts,
        status,
        message: err.to_string(),
    }
}

/// 变量名只能是非空的字母、数字与下划线。
fn is_variable_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造变量表。
    fn vars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn 渲染_替换已知变量() {
        let table = vars(&[("ipv6Addr", "2408::1")]);
        assert_eq!(render("ip={ipv6Addr}", &table), "ip=2408::1");
    }

    #[test]
    fn 渲染_未知变量保持原样() {
        assert_eq!(render("{ip}-{unknown}", &vars(&[("ip", "1.2.3.4")])), "1.2.3.4-{unknown}");
    }

    #[test]
    fn 渲染_json花括号不被误替换() {
        let body = r#"{"msgtype": "text", "text": {"content": "{ip}"}}"#;
        let rendered = render(body, &vars(&[("ip", "1.2.3.4")]));
        assert_eq!(rendered, r#"{"msgtype": "text", "text": {"content": "1.2.3.4"}}"#);
    }

    #[test]
    fn 渲染_值中的花括号不被二次替换() {
        let table = vars(&[("a", "{b}"), ("b", "X")]);
        assert_eq!(render("{a}", &table), "{b}");
    }

    #[test]
    fn 缺失变量_按出现顺序去重() {
        let table = vars(&[("ip", "1")]);
        assert_eq!(missing_variables("{ip}{x}{y}{x}", &table), vec!["x".to_string(), "y".to_string()]);
    }

    #[test]
    fn 请求头_解析并忽略非法行() {
        let headers = parse_headers("Content-Type: application/json\n\nbad line\n: no-name\nX-Token:  abc ");
        assert_eq!(
            headers,
            vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("X-Token".to_string(), "abc".to_string()),
            ]
        );
    }

    #[test]
    fn 请求方法_只允许常见方法() {
        assert!(is_supported_method("post"));
        assert!(!is_supported_method("TRACE"));
    }
}
