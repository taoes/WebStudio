//! 前端静态资源的两种来源：磁盘目录（开发与自定义部署）与编译进二进制（发布包）。
//!
//! 发布包通过 `--features embed-web` 构建，把 `web/dist` 内嵌进可执行文件，只需分发一个文件。
//! 设置了 `WEBSTUDIO_WEB_DIR` 时始终从磁盘读取，便于替换前端而无需重新编译。

use std::path::{Path, PathBuf};

#[cfg(feature = "embed-web")]
use axum::http::{header, Method, StatusCode, Uri};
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

/// 编译时内嵌的前端产物目录。路径相对于 `server/`，即仓库内的 `web/dist`。
#[cfg(feature = "embed-web")]
#[derive(rust_embed::RustEmbed)]
#[folder = "../web/dist/"]
struct WebAssets;

/// 提供内嵌的前端资源。
///
/// - 只接受 GET 与 HEAD，其他方法返回 405，与磁盘目录的行为一致；
/// - 找不到的路径回退到 `index.html`，以支持前端 history 路由刷新，状态码保持 200；
/// - `index.html` 不缓存；`assets/` 下的文件名带内容哈希，可以长期缓存。
#[cfg(feature = "embed-web")]
pub async fn serve(method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let requested = uri.path().trim_start_matches('/');
    let name = if requested.is_empty() || WebAssets::get(requested).is_none() {
        "index.html"
    } else {
        requested
    };
    let Some(file) = WebAssets::get(name) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let mime = file.metadata.mimetype().to_string();
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let length = file.data.len();
    // HEAD 请求只返回头部，正文不发送。
    let body = if method == Method::HEAD {
        axum::body::Body::empty()
    } else {
        axum::body::Body::from(file.data.into_owned())
    };
    match Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, cache)
        .header(header::CONTENT_LENGTH, length)
        .body(body)
    {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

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
    WebAssets::get("index.html").is_some()
}

/// 未启用 `embed-web` 时不存在内嵌资源。
#[cfg(not(feature = "embed-web"))]
pub fn has_index() -> bool {
    false
}

#[cfg(all(test, feature = "embed-web"))]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::header;

    #[tokio::test]
    async fn unknown_route_falls_back_to_index_html() {
        let resp = serve(Method::GET, "/some/spa/route".parse().unwrap()).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/html"));
        let body = to_bytes(resp.into_body(), 16 << 20).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("<html"));
    }

    #[tokio::test]
    async fn head_returns_headers_without_body() {
        let resp = serve(Method::HEAD, "/".parse().unwrap()).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().contains_key(header::CONTENT_LENGTH));
        let body = to_bytes(resp.into_body(), 16 << 20).await.unwrap();
        assert!(body.is_empty());
    }

    #[tokio::test]
    async fn post_is_rejected() {
        let resp = serve(Method::POST, "/".parse().unwrap()).await;
        assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}
