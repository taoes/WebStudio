//! WebDAV 服务：独立监听一个端口，按共享目录提供 WebDAV 访问。
//!
//! 访问路径约定：
//! - `/` 为根，列出当前用户有权访问的共享目录（PROPFIND / GET）；
//! - `/{共享目录名}/...` 交给 `dav-server` 处理，目录内部的路径由它负责规范化与越界检查。
//!
//! 认证：HTTP Basic，用户名与密码来自文件服务用户列表，密码用 argon2id 校验。
//! 每个请求都会校验一次（WebDAV 客户端本身每次请求都带凭据），因此校验放到阻塞线程池中执行。
//!
//! 权限：只读授权使用只读方法集，写方法直接由 `dav-server` 返回 405，不进入文件系统。

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dav_server::fakels::FakeLs;
use dav_server::localfs::LocalFs;
use dav_server::{DavConfig, DavMethodSet};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use super::manager::FileServiceManager;
use super::model::{Grant, User};
use crate::auth::verify_password;

/// 认证失败时返回的 realm，浏览器与 Finder 会据此弹出登录框。
const REALM: &str = "WebStudio";

/// 运行 WebDAV 服务直到收到停止信号或监听出错。
///
/// 停止时直接丢弃服务 future，监听 socket 与未完成的连接随之关闭，端口立即释放。
/// 这里不用优雅停止：WebDAV 客户端常保持长连接，优雅停止可能长时间不返回。
pub async fn serve(listener: TcpListener, manager: Arc<FileServiceManager>, stop: oneshot::Receiver<()>) {
    let app = Router::new().fallback(handle).with_state(manager);
    tokio::select! {
        result = axum::serve(listener, app) => {
            if let Err(err) = result {
                tracing::error!(error = %err, "WebDAV 服务异常退出");
            }
        }
        _ = stop => {}
    }
}

/// 所有 WebDAV 请求的入口：先认证，再按路径分派到根目录或某个共享目录。
async fn handle(State(manager): State<Arc<FileServiceManager>>, req: Request) -> Response {
    let Some(user) = authenticate(&manager, req.headers()).await else {
        return unauthorized();
    };

    let path = req.uri().path().to_string();
    let first = path.trim_matches('/').split('/').next().unwrap_or("");
    if first.is_empty() {
        return root(&manager, &user, req).await;
    }

    // 不存在的目录与无权访问的目录都返回 404，不暴露目录是否存在。
    let Some(mount) = manager.find_mount_by_name(first) else {
        return not_found();
    };
    let Some(grant) = user.grants.iter().find(|grant| grant.mount_id == mount.id) else {
        return not_found();
    };

    let methods = if grant.writable {
        DavMethodSet::WEBDAV_RW
    } else {
        DavMethodSet::WEBDAV_RO
    };
    // 每个请求构造一次处理器：构造成本很低，且能直接使用最新的目录路径与权限，无需额外的缓存失效逻辑。
    let dav = DavConfig::<()>::new()
        .filesystem(LocalFs::new(&mount.path, false, false, false))
        // 锁只为满足 Finder、Windows 资源管理器对 LOCK 方法的要求，不做真正的互斥。
        .locksystem(FakeLs::new())
        .strip_prefix(format!("/{}", mount.name))
        .methods(methods)
        .build_handler();
    dav.handle(req).await.map(Body::new)
}

/// 解析 `Authorization: Basic` 并校验用户名与密码，成功返回用户。
async fn authenticate(manager: &FileServiceManager, headers: &HeaderMap) -> Option<User> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let encoded = value.strip_prefix("Basic ").or_else(|| value.strip_prefix("basic "))?;
    let decoded = STANDARD.decode(encoded.trim()).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    // 用户名不允许包含冒号，因此按第一个冒号切分；密码中的冒号原样保留。
    let (username, password) = text.split_once(':')?;
    let user = manager.find_user(username)?;

    let hash = user.password_hash.clone();
    let password = password.to_string();
    let verified = tokio::task::spawn_blocking(move || verify_password(&password, &hash).unwrap_or(false))
        .await
        .unwrap_or(false);
    verified.then_some(user)
}

/// 根路径：列出用户可访问的共享目录。支持 OPTIONS、PROPFIND、GET、HEAD，其余方法返回 405。
async fn root(manager: &FileServiceManager, user: &User, req: Request) -> Response {
    let accessible = accessible_names(manager, user);
    match *req.method() {
        Method::OPTIONS => Response::builder()
            .status(StatusCode::OK)
            .header("DAV", "1, 2")
            .header(header::ALLOW, "OPTIONS, PROPFIND, GET, HEAD")
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        ref method if method.as_str() == "PROPFIND" => {
            // Depth: 0 只返回根本身，缺省或 1 时附带各共享目录。
            let depth_zero = req
                .headers()
                .get("Depth")
                .and_then(|value| value.to_str().ok())
                .map(|value| value.trim() == "0")
                .unwrap_or(false);
            let children: &[String] = if depth_zero { &[] } else { &accessible };
            multistatus(children)
        }
        Method::GET | Method::HEAD => {
            let mut html = String::from("<!doctype html><meta charset=\"utf-8\"><title>WebStudio</title><ul>");
            for name in &accessible {
                html.push_str(&format!("<li><a href=\"/{name}/\">{name}</a></li>"));
            }
            html.push_str("</ul>");
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(Body::from(html))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

/// 用户有授权的共享目录名称，按共享目录的创建顺序排列。
fn accessible_names(manager: &FileServiceManager, user: &User) -> Vec<String> {
    let snapshot = manager.snapshot();
    snapshot
        .mounts
        .iter()
        .filter(|mount| user.grants.iter().any(|grant: &Grant| grant.mount_id == mount.id))
        .map(|mount| mount.name.clone())
        .collect()
}

/// 生成根目录的 207 Multi-Status 响应。共享目录名只含安全字符，无需转义。
fn multistatus(children: &[String]) -> Response {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">");
    xml.push_str(&collection_response("/", "WebStudio"));
    for name in children {
        xml.push_str(&collection_response(&format!("/{name}/"), name));
    }
    xml.push_str("</D:multistatus>");
    Response::builder()
        .status(StatusCode::MULTI_STATUS)
        .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
        .body(Body::from(xml))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// 单个集合资源的 `<D:response>` 片段。
fn collection_response(href: &str, display_name: &str) -> String {
    format!(
        "<D:response><D:href>{href}</D:href><D:propstat><D:prop><D:displayname>{display_name}</D:displayname>\
         <D:resourcetype><D:collection/></D:resourcetype></D:prop>\
         <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
    )
}

/// 401 响应，带 `WWW-Authenticate`，客户端才会提示输入凭据。
fn unauthorized() -> Response {
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(header::WWW_AUTHENTICATE, format!("Basic realm=\"{REALM}\", charset=\"UTF-8\""))
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::UNAUTHORIZED.into_response())
}

/// 404 响应。
fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    use crate::config::ConfigStore;
    use crate::fileservice::model::Grant;

    /// 临时目录：测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-webdav-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 生成 Basic 认证头。
    fn basic(username: &str, password: &str) -> String {
        format!("Basic {}", STANDARD.encode(format!("{username}:{password}")))
    }

    /// 测试环境：`media` 只授权给两个用户的只读访问，`shared` 只授权给 alice 且可写。
    /// alice：media 只读 + shared 可写；bob：仅 media 只读。
    fn setup(tag: &str) -> (TempDir, Router) {
        let dir = TempDir::new(tag);
        let media = dir.0.join("media");
        let shared = dir.0.join("shared");
        std::fs::create_dir_all(&media).expect("创建 media");
        std::fs::create_dir_all(&shared).expect("创建 shared");
        std::fs::write(media.join("hello.txt"), "hello").expect("写入测试文件");

        let manager = Arc::new(
            FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).expect("加载文件服务配置"),
        );
        let media_mount = manager.create_mount("media", media.to_str().unwrap()).expect("创建 media");
        let shared_mount = manager.create_mount("shared", shared.to_str().unwrap()).expect("创建 shared");
        manager
            .create_user(
                "alice",
                "secret123",
                &[
                    Grant {
                        mount_id: media_mount.id.clone(),
                        writable: false,
                    },
                    Grant {
                        mount_id: shared_mount.id.clone(),
                        writable: true,
                    },
                ],
            )
            .expect("创建 alice");
        manager
            .create_user(
                "bob",
                "secret456",
                &[Grant {
                    mount_id: media_mount.id,
                    writable: false,
                }],
            )
            .expect("创建 bob");
        let app = Router::new().fallback(handle).with_state(manager);
        (dir, app)
    }

    /// 发送请求，返回 (状态码, 响应头, 响应体)。
    async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
        let response = app.clone().oneshot(request).await.expect("请求应当成功返回");
        let status = response.status();
        let headers = response.headers().clone();
        let body = to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("读取响应体")
            .to_vec();
        (status, headers, body)
    }

    /// 构造带认证头的请求。
    fn request(method: &str, uri: &str, auth: Option<&str>, body: &'static str) -> Request<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(auth) = auth {
            builder = builder.header(header::AUTHORIZATION, auth);
        }
        builder.body(Body::from(body)).expect("构造请求")
    }

    #[tokio::test]
    async fn 未认证请求返回_401_并带_realm() {
        let (_dir, app) = setup("noauth");
        let (status, headers, _) = send(&app, request("GET", "/media/hello.txt", None, "")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let challenge = headers.get(header::WWW_AUTHENTICATE).expect("应返回认证质询").to_str().unwrap();
        assert!(challenge.contains("realm=\"WebStudio\""), "质询内容: {challenge}");
    }

    #[tokio::test]
    async fn 密码错误返回_401() {
        let (_dir, app) = setup("badpass");
        let auth = basic("alice", "wrong-password");
        let (status, _, _) = send(&app, request("GET", "/media/hello.txt", Some(&auth), "")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn 只读用户可以读取文件() {
        let (_dir, app) = setup("read");
        let auth = basic("alice", "secret123");
        let (status, _, body) = send(&app, request("GET", "/media/hello.txt", Some(&auth), "")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"hello");
    }

    #[tokio::test]
    async fn 只读用户不能写入() {
        let (dir, app) = setup("ro-write");
        let auth = basic("alice", "secret123");
        let (status, _, _) = send(&app, request("PUT", "/media/new.txt", Some(&auth), "x")).await;
        assert!(!status.is_success(), "只读目录不应允许写入，实际状态: {status}");
        assert!(!dir.0.join("media").join("new.txt").exists());
    }

    #[tokio::test]
    async fn 可写用户可以上传() {
        let (dir, app) = setup("rw-write");
        let auth = basic("alice", "secret123");
        let (status, _, _) = send(&app, request("PUT", "/shared/up.txt", Some(&auth), "uploaded")).await;
        assert!(status.is_success(), "可写目录应允许上传，实际状态: {status}");
        assert_eq!(std::fs::read_to_string(dir.0.join("shared").join("up.txt")).unwrap(), "uploaded");
    }

    #[tokio::test]
    async fn 无授权的目录返回_404() {
        let (_dir, app) = setup("no-grant");
        let auth = basic("bob", "secret456");
        let (status, _, _) = send(&app, request("PROPFIND", "/shared/", Some(&auth), "")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn 不存在的目录返回_404() {
        let (_dir, app) = setup("no-mount");
        let auth = basic("alice", "secret123");
        let (status, _, _) = send(&app, request("GET", "/nope/hello.txt", Some(&auth), "")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn 根目录只列出有授权的共享目录() {
        let (_dir, app) = setup("root-list");
        let auth = basic("bob", "secret456");
        let mut req = request("PROPFIND", "/", Some(&auth), "");
        req.headers_mut().insert("Depth", "1".parse().unwrap());
        let (status, _, body) = send(&app, req).await;
        assert_eq!(status, StatusCode::MULTI_STATUS);
        let xml = String::from_utf8(body).unwrap();
        assert!(xml.contains("/media/"), "应包含 media: {xml}");
        assert!(!xml.contains("/shared/"), "不应包含 bob 无权访问的 shared: {xml}");
    }

    #[tokio::test]
    async fn 路径穿越不能逃出共享目录() {
        let (dir, app) = setup("traversal");
        std::fs::write(dir.0.join("secret.txt"), "top-secret").unwrap();
        let auth = basic("alice", "secret123");
        let (status, _, body) = send(&app, request("GET", "/media/../secret.txt", Some(&auth), "")).await;
        assert_ne!(status, StatusCode::OK, "不应读到共享目录之外的文件");
        assert!(!String::from_utf8_lossy(&body).contains("top-secret"));
    }
}
