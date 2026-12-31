//! 反向代理的请求处理：域名匹配、基本认证、后端选择、请求与响应转发、访问日志。
//!
//! 处理顺序（与 lucky 的反向代理一致的思路，见 docs/lucky-implementation.md）：
//! 1. 规则级 IP 过滤与 404 黑名单 → 不通过返回 403；
//! 2. 按 Host 选择子规则，未命中则使用默认规则 → 无可用规则返回 404；
//! 3. 子规则开启基本认证时校验 `Authorization`；
//! 4. 轮询选择一个后端地址，拼出目标 URL，过滤逐跳头，补充 `X-Forwarded-*`；
//! 5. 请求体与响应体以流的方式转发，同时累计流量；响应头返回后记录访问日志。
//!
//! 未实现的能力（TLS 终止、WebSocket 升级、限速、网页认证等）不在这里处理，见 `model.rs` 中各字段的说明。

use std::net::IpAddr;
use std::time::Instant;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{self, AUTHORIZATION, HOST, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::StreamExt;
use reqwest::Url;

use super::model::SubRuleSpec;
use super::runtime::RuleContext;
use super::stats::AccessLog;

/// 逐跳头：只对当前连接有意义，转发时必须去掉（RFC 7230 §6.1）。
const HOP_BY_HOP: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// 处理一条进入规则的请求并返回响应。
///
/// `peer_ip` 为直接连接的客户端地址；本版本不从 `X-Forwarded-For` 推断真实来源，
/// 因此 IP 过滤与封禁只看直连地址（与设置中“不从 header 识别访问 IP”一致）。
pub async fn forward(ctx: &RuleContext, peer_ip: IpAddr, req: Request) -> Response {
    let started = Instant::now();
    // 处理中计数的守卫随响应体一起移动，保证长时间下载期间计数不归零。
    let active = ctx.stats.begin_request();
    let method = req.method().clone();
    let host = request_host(req.headers());
    let path = req
        .uri()
        .path_and_query()
        .map(|value| value.as_str().to_string())
        .unwrap_or_else(|| "/".to_string());

    // 规则级 IP 过滤与 404 黑名单：未通过直接拒绝，不匹配子规则，也不计入转发。
    if !ctx.allows(peer_ip) {
        return finish(ctx, FinishInfo::new(peer_ip, &method, &host, &path, started), None, "", StatusCode::FORBIDDEN, active);
    }

    let Some(sub) = ctx.spec.route(&host) else {
        ctx.record_not_found(peer_ip);
        return finish(ctx, FinishInfo::new(peer_ip, &method, &host, &path, started), None, "", StatusCode::NOT_FOUND, active);
    };
    let info = FinishInfo::new(peer_ip, &method, &host, &path, started);

    // 基本认证：凭证来自规则的全局认证设置。没有配置任何凭证时一律拒绝，避免“开了认证却无人能进”以外的误放行。
    if sub.basic_auth && !basic_auth_ok(req.headers(), &ctx.spec.auth_lines) {
        return with_www_authenticate(finish(ctx, info, Some(sub), "", StatusCode::UNAUTHORIZED, active));
    }

    // 默认规则或子规则未配置后端：没有可转发的目标。
    let Some(backend) = pick_backend(ctx, sub) else {
        ctx.record_not_found(peer_ip);
        return finish(ctx, info, Some(sub), "", StatusCode::NOT_FOUND, active);
    };
    // 日志里展示去掉末尾斜杠的后端地址，与保存时填写的形式一致。
    let backend_text = backend.as_str().trim_end_matches('/').to_string();
    let target = target_url(&backend, &path);

    let client = if sub.ignore_backend_tls_verify {
        &ctx.clients.insecure
    } else {
        &ctx.clients.verify
    };
    let headers = outbound_headers(req.headers(), sub, &backend, peer_ip);
    // 请求行与请求头同样占用上行流量；不带请求体的 GET 请求只靠这里计数，否则上行会一直为 0。
    ctx.stats.add_upload(head_bytes(&format!("{method} {path} HTTP/1.1"), req.headers()));
    let upload = ctx.stats.clone();
    let body = req.into_body().into_data_stream().map(move |chunk| {
        if let Ok(bytes) = &chunk {
            upload.add_upload(bytes.len() as u64);
        }
        chunk
    });

    let upstream = client
        .request(method, target)
        .headers(headers)
        .body(reqwest::Body::wrap_stream(body))
        .send()
        .await;
    let upstream = match upstream {
        Ok(response) => response,
        Err(err) => {
            tracing::warn!(error = %err, backend = %backend_text, "请求后端失败");
            return finish(ctx, info, Some(sub), &backend_text, StatusCode::BAD_GATEWAY, active);
        }
    };

    let status = upstream.status();
    let response_headers = inbound_headers(upstream.headers(), sub, &backend, &host);
    let download = ctx.stats.clone();
    download.add_download(head_bytes(&format!("HTTP/1.1 {status}"), &response_headers));
    // 响应体流结束（或客户端断开）时 active 守卫才被丢弃。
    let stream = upstream.bytes_stream().map(move |chunk| {
        let _keep_active = &active;
        if let Ok(bytes) = &chunk {
            download.add_download(bytes.len() as u64);
        }
        chunk
    });

    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    *response.headers_mut() = response_headers;
    record_log(ctx, &info, Some(sub), &backend_text, status.as_u16());
    response
}

/// 访问日志与拒绝响应需要的请求信息，在请求处理开始时一次性取出。
struct FinishInfo {
    /// 客户端地址。
    ip: IpAddr,
    /// 请求方法。
    method: Method,
    /// Host（不含端口、小写）。
    host: String,
    /// 路径与查询串。
    path: String,
    /// 处理开始时间，用于计算耗时。
    started: Instant,
}

impl FinishInfo {
    /// 构造请求摘要。
    fn new(ip: IpAddr, method: &Method, host: &str, path: &str, started: Instant) -> Self {
        Self {
            ip,
            method: method.clone(),
            host: host.to_string(),
            path: path.to_string(),
            started,
        }
    }
}

/// 生成不转发时的响应（拒绝、未匹配、后端错误），并记录访问日志。
///
/// `active` 随函数返回而释放，这类响应没有流式响应体，不需要保留计数。
fn finish(
    ctx: &RuleContext,
    info: FinishInfo,
    sub: Option<&SubRuleSpec>,
    backend: &str,
    status: StatusCode,
    active: super::stats::ActiveGuard,
) -> Response {
    drop(active);
    record_log(ctx, &info, sub, backend, status.as_u16());
    let message = match status {
        StatusCode::FORBIDDEN => "访问被拒绝",
        StatusCode::NOT_FOUND => "not found service",
        StatusCode::UNAUTHORIZED => "需要认证",
        StatusCode::BAD_GATEWAY => "后端服务不可达",
        _ => "请求失败",
    };
    let mut response = Response::new(Body::from(message.to_string()));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    response
}

/// 为 401 响应补充 `WWW-Authenticate`，让浏览器弹出基本认证对话框。
fn with_www_authenticate(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"WebStudio\", charset=\"UTF-8\""),
    );
    response
}

/// 写入访问日志。子规则关闭访问日志时跳过；没有子规则（未匹配）时始终记录，便于排查域名配置问题。
fn record_log(ctx: &RuleContext, info: &FinishInfo, sub: Option<&SubRuleSpec>, backend: &str, status: u16) {
    if sub.is_some_and(|sub| !sub.access_log) {
        return;
    }
    ctx.logs.push(AccessLog {
        time: unix_now(),
        client_ip: info.ip.to_string(),
        method: info.method.to_string(),
        host: info.host.clone(),
        path: info.path.clone(),
        status,
        backend: backend.to_string(),
        duration_ms: u64::try_from(info.started.elapsed().as_millis()).unwrap_or(u64::MAX),
        rule_id: ctx.rule_id.clone(),
        sub_rule_id: sub.map(|sub| sub.id.clone()).unwrap_or_default(),
        sub_rule_name: sub.map(|sub| sub.name.clone()).unwrap_or_default(),
    });
}

/// 当前 Unix 时间（秒）。系统时间异常时记为 0。
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// 取请求的 Host：去掉端口、去掉末尾的点、转小写。缺失时为空串。
///
/// IPv6 字面量形如 `[::1]:8080`，需要整体去掉方括号与端口。
fn request_host(headers: &HeaderMap) -> String {
    let raw = headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .trim();
    let without_port = if let Some(rest) = raw.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default().to_string()
    } else {
        raw.rsplit_once(':').map_or(raw, |(host, _)| host).to_string()
    };
    without_port.trim_end_matches('.').to_ascii_lowercase()
}

/// 基本认证校验：`Authorization: Basic base64(用户名:密码)` 必须与某条全局认证设置完全一致。
fn basic_auth_ok(headers: &HeaderMap, lines: &[String]) -> bool {
    let Some(value) = headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Some(encoded) = value.strip_prefix("Basic ") else {
        return false;
    };
    let Ok(decoded) = BASE64_STANDARD.decode(encoded.trim()) else {
        return false;
    };
    let Ok(credential) = String::from_utf8(decoded) else {
        return false;
    };
    lines.contains(&credential)
}

/// 轮询选择后端地址。没有后端时返回 `None`。
fn pick_backend(ctx: &RuleContext, sub: &SubRuleSpec) -> Option<Url> {
    if sub.backend_addrs.is_empty() {
        return None;
    }
    let index = ctx.round_robin.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % sub.backend_addrs.len();
    // 规则保存时已校验过后端地址；这里仍然容错，解析失败时视为没有后端。
    Url::parse(&sub.backend_addrs[index]).ok()
}

/// 拼出目标 URL：后端地址的路径前缀 + 客户端请求的路径与查询串。
fn target_url(backend: &Url, path_and_query: &str) -> Url {
    let mut url = backend.clone();
    let base = backend.path().trim_end_matches('/');
    let (path, query) = path_and_query.split_once('?').unwrap_or((path_and_query, ""));
    url.set_path(&format!("{base}{path}"));
    url.set_query((!query.is_empty()).then_some(query));
    url
}

/// 构造发往后端的请求头：去掉逐跳头与原 Host，按设置决定 Host，并补充 `X-Forwarded-*`。
/// 估算一条 HTTP 报文头部的字节数：起始行（请求行或状态行）加上每个头的“名称: 值\r\n”，再加结尾的空行。
///
/// 这是按 HTTP/1.1 文本格式的近似值，用于流量统计，不影响转发内容。
fn head_bytes(start_line: &str, headers: &HeaderMap) -> u64 {
    // 起始行 CRLF + 每个头 (名称 + ": " + 值 + CRLF) + 结尾 CRLF
    let header_len: usize = headers
        .iter()
        .map(|(name, value)| name.as_str().len() + 2 + value.len() + 2)
        .sum();
    (start_line.len() + 2 + header_len + 2) as u64
}

fn outbound_headers(source: &HeaderMap, sub: &SubRuleSpec, backend: &Url, peer_ip: IpAddr) -> HeaderMap {
    let mut headers = strip_hop_by_hop(source);
    let original_host = source.get(HOST).cloned();

    // 使用目标地址 Host：后端看到的 Host 是自己的地址；否则保留客户端访问的域名，便于后端生成正确的链接。
    if sub.use_target_host {
        if let Some(host) = backend.host_str() {
            let value = match backend.port() {
                Some(port) => format!("{host}:{port}"),
                None => host.to_string(),
            };
            if let Ok(value) = HeaderValue::from_str(&value) {
                headers.insert(HOST, value);
            }
        }
    } else if let Some(host) = original_host.clone() {
        headers.insert(HOST, host);
    }

    // X-Forwarded-For 追加直连地址，保留上游代理已经写入的链路。
    let client = peer_ip.to_string();
    let forwarded_for = match source.get("x-forwarded-for").and_then(|value| value.to_str().ok()) {
        Some(previous) if !previous.trim().is_empty() => format!("{previous}, {client}"),
        _ => client.clone(),
    };
    set_header(&mut headers, "x-forwarded-for", &forwarded_for);
    set_header(&mut headers, "x-real-ip", &client);
    set_header(&mut headers, "x-forwarded-proto", "http");
    if let Some(host) = original_host.and_then(|value| value.to_str().ok().map(str::to_string)) {
        set_header(&mut headers, "x-forwarded-host", &host);
    }
    headers
}

/// 构造返回给客户端的响应头：去掉逐跳头；开启“自动反代重定向”时把指向后端的 Location 改为前端域名。
fn inbound_headers(source: &HeaderMap, sub: &SubRuleSpec, backend: &Url, frontend_host: &str) -> HeaderMap {
    let mut headers = strip_hop_by_hop(source);
    if !sub.auto_redirect {
        return headers;
    }
    let backend_origin = backend.origin().ascii_serialization();
    let rewritten = headers
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|location| {
            location.strip_prefix(&backend_origin).map(|rest| {
                // 前端只支持 http（TLS 尚未实现），因此改写为 http://前端域名 加原路径。
                format!("http://{frontend_host}{rest}")
            })
        });
    if let Some(value) = rewritten.and_then(|text| HeaderValue::from_str(&text).ok()) {
        headers.insert(header::LOCATION, value);
    }
    headers
}

/// 复制请求或响应头并去掉逐跳头，包括 `Connection` 中列出的自定义逐跳头。
fn strip_hop_by_hop(source: &HeaderMap) -> HeaderMap {
    let listed: Vec<String> = source
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    let mut headers = HeaderMap::with_capacity(source.len());
    for (name, value) in source {
        let key = name.as_str();
        if HOP_BY_HOP.contains(&key) || listed.iter().any(|item| item == key) {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    headers
}

/// 覆盖（而非追加）一个头。名称为固定字符串，值来自连接地址或已校验的请求头；解析失败时忽略。
fn set_header(headers: &mut HeaderMap, name: &str, value: &str) {
    if let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value)) {
        headers.insert(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 报文头部字节数包含起始行与每个头() {
        // 起始行 "GET / HTTP/1.1"（14 字节）+ CRLF；头 "host: a" 占 4+2+1+2 = 9 字节；结尾空行 CRLF。
        let mut headers = HeaderMap::new();
        set_header(&mut headers, "host", "a");
        assert_eq!(head_bytes("GET / HTTP/1.1", &headers), 14 + 2 + 9 + 2);
    }

    #[test]
    fn 无请求头时只计起始行与空行() {
        assert_eq!(head_bytes("GET / HTTP/1.1", &HeaderMap::new()), 14 + 2 + 2);
    }
}
