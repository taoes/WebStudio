//! 前端静态资源的两种来源：磁盘目录（开发与自定义部署）与编译进二进制（发布包）。
//!
//! 内嵌资源由 `build.rs` 预先处理：文本类资源只保存 brotli（`.br`）与 gzip（`.gz`）两份压缩副本，
//! 图片等已压缩格式原样保存。运行时按请求头 `Accept-Encoding` 选择版本，二进制体积因此明显小于直接嵌入原始文件。
//! 设置了 `WEBSTUDIO_WEB_DIR` 时始终从磁盘读取，便于替换前端而无需重新编译。

use std::path::{Path, PathBuf};

#[cfg(feature = "embed-web")]
use std::io::Read;

#[cfg(feature = "embed-web")]
use axum::body::Body;
#[cfg(feature = "embed-web")]
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
#[cfg(feature = "embed-web")]
use axum::response::{IntoResponse, Response};

/// 前端资源的提供方式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebSource {
    /// 从磁盘目录读取，目录内需要有 `index.html`。
    Dir(PathBuf),
    /// 使用编译进二进制的资源（仅 `embed-web` 特性下存在）。
    #[cfg(feature = "embed-web")]
    Embedded,
}

/// 编译时内嵌的压缩前端产物，目录由 `build.rs` 生成到 `OUT_DIR/web-embed`。
#[cfg(feature = "embed-web")]
#[derive(rust_embed::RustEmbed)]
#[folder = "$OUT_DIR/web-embed/"]
struct WebAssets;

/// 根据配置选择前端来源：`embedded` 为 true 时使用内嵌资源，否则读取磁盘目录 `dir`。
#[cfg(feature = "embed-web")]
pub fn select(embedded: bool, dir: &Path) -> WebSource {
    if embedded { WebSource::Embedded } else { WebSource::Dir(dir.to_path_buf()) }
}

/// 未启用 `embed-web` 时没有内嵌资源，始终读取磁盘目录。
#[cfg(not(feature = "embed-web"))]
pub fn select(_embedded: bool, dir: &Path) -> WebSource {
    WebSource::Dir(dir.to_path_buf())
}

/// 内嵌资源中是否包含入口 `index.html`，启动时用于检查发布包是否完整。
#[cfg(feature = "embed-web")]
pub fn has_index() -> bool {
    exists("index.html")
}

/// 未启用 `embed-web` 时不存在内嵌资源。
#[cfg(not(feature = "embed-web"))]
pub fn has_index() -> bool {
    false
}

/// 一次响应要发送的内容：正文与其 Content-Encoding（None 表示未压缩）。
#[cfg(feature = "embed-web")]
struct Asset {
    body: Vec<u8>,
    encoding: Option<&'static str>,
}

/// 内嵌资源中是否存在该路径：原始文件，或其压缩副本。
#[cfg(feature = "embed-web")]
fn exists(name: &str) -> bool {
    WebAssets::get(name).is_some() || WebAssets::get(&format!("{name}.gz")).is_some()
}

/// 提供内嵌的前端资源。
///
/// - 只接受 GET 与 HEAD，其他方法返回 405，与磁盘目录的行为一致；
/// - 找不到的路径回退到 `index.html`，以支持前端 history 路由刷新，状态码保持 200；
/// - `index.html` 不缓存；`assets/` 下的文件名带内容哈希，可以长期缓存；
/// - 响应带 `Vary: Accept-Encoding`，使缓存按编码区分。
#[cfg(feature = "embed-web")]
pub async fn serve(method: Method, uri: Uri, headers: HeaderMap) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let requested = uri.path().trim_start_matches('/');
    let name = if requested.is_empty() || !exists(requested) { "index.html" } else { requested };
    let Some(asset) = select_asset(name, &headers) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let cache = if name.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let length = asset.body.len();
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.to_string())
        .header(header::CACHE_CONTROL, cache)
        .header(header::VARY, "Accept-Encoding")
        .header(header::CONTENT_LENGTH, length);
    if let Some(encoding) = asset.encoding {
        builder = builder.header(header::CONTENT_ENCODING, encoding);
    }
    // HEAD 请求只返回头部，正文不发送。
    let body = if method == Method::HEAD { Body::empty() } else { Body::from(asset.body) };
    match builder.body(body) {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// 按客户端能力选择资源版本：优先 brotli，其次 gzip；都不接受时在服务端解压 gzip 版本。
#[cfg(feature = "embed-web")]
fn select_asset(name: &str, headers: &HeaderMap) -> Option<Asset> {
    // 图片等没有压缩副本的文件直接返回原始内容。
    if let Some(raw) = WebAssets::get(name) {
        return Some(Asset { body: raw.data.into_owned(), encoding: None });
    }
    if accepts(headers, "br") {
        if let Some(br) = WebAssets::get(&format!("{name}.br")) {
            return Some(Asset { body: br.data.into_owned(), encoding: Some("br") });
        }
    }
    let gz = WebAssets::get(&format!("{name}.gz"))?;
    if accepts(headers, "gzip") {
        return Some(Asset { body: gz.data.into_owned(), encoding: Some("gzip") });
    }
    let mut plain = Vec::new();
    flate2::read::GzDecoder::new(&gz.data[..]).read_to_end(&mut plain).ok()?;
    Some(Asset { body: plain, encoding: None })
}

/// 判断 `Accept-Encoding` 是否接受某种编码。q=0 表示明确拒绝，不算接受。
#[cfg(feature = "embed-web")]
fn accepts(headers: &HeaderMap, coding: &str) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|item| {
            let mut parts = item.split(';');
            let name = parts.next().unwrap_or("").trim();
            let refused = parts.any(|param| {
                param
                    .trim()
                    .strip_prefix("q=")
                    .is_some_and(|q| q.trim().parse::<f32>().is_ok_and(|q| q <= 0.0))
            });
            name.eq_ignore_ascii_case(coding) && !refused
        })
}

#[cfg(all(test, feature = "embed-web"))]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::HeaderValue;

    /// 构造带 Accept-Encoding 的请求头。
    fn with_encoding(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[tokio::test]
    async fn unknown_route_falls_back_to_index_html() {
        let resp = serve(Method::GET, "/some/spa/route".parse().unwrap(), HeaderMap::new()).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/html"));
        let body = to_bytes(resp.into_body(), 16 << 20).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("<html"));
    }

    #[tokio::test]
    async fn no_accept_encoding_gets_plain_body() {
        let resp = serve(Method::GET, "/".parse().unwrap(), HeaderMap::new()).await;
        assert!(!resp.headers().contains_key(header::CONTENT_ENCODING));
        let body = to_bytes(resp.into_body(), 16 << 20).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("<html"));
    }

    #[tokio::test]
    async fn gzip_is_preferred_when_only_gzip_accepted() {
        let resp = serve(Method::GET, "/".parse().unwrap(), with_encoding("gzip, deflate")).await;
        assert_eq!(resp.headers()[header::CONTENT_ENCODING], "gzip");
        assert_eq!(resp.headers()[header::VARY], "Accept-Encoding");
        let body = to_bytes(resp.into_body(), 16 << 20).await.unwrap();
        assert_eq!(&body[..2], &[0x1f, 0x8b]);
    }

    #[tokio::test]
    async fn brotli_is_chosen_when_accepted() {
        let resp = serve(Method::GET, "/".parse().unwrap(), with_encoding("gzip, br")).await;
        assert_eq!(resp.headers()[header::CONTENT_ENCODING], "br");
    }

    #[tokio::test]
    async fn refused_encoding_is_not_used() {
        let resp = serve(Method::GET, "/".parse().unwrap(), with_encoding("br;q=0, gzip")).await;
        assert_eq!(resp.headers()[header::CONTENT_ENCODING], "gzip");
    }

    #[tokio::test]
    async fn head_returns_headers_without_body() {
        let resp = serve(Method::HEAD, "/".parse().unwrap(), HeaderMap::new()).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().contains_key(header::CONTENT_LENGTH));
        let body = to_bytes(resp.into_body(), 16 << 20).await.unwrap();
        assert!(body.is_empty());
    }

    #[tokio::test]
    async fn post_is_rejected() {
        let resp = serve(Method::POST, "/".parse().unwrap(), HeaderMap::new()).await;
        assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}
