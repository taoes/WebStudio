//! 路由装配：把 `/api` 接口与前端 SPA 静态资源组合成一个 Router。


use axum::Router;
use axum::http::{HeaderValue, Method, header};
use axum::middleware;
use axum::routing::{any, delete, get, post, put};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

use crate::web_assets::WebSource;
use tower_http::trace::TraceLayer;

use crate::api::{self, AppState};

/// 构建应用路由。
///
/// - `/api/health` 无需登录；`/api/auth/*` 为登录、登出与当前用户接口。
/// - 其他未知 `/api/*` 返回 JSON 404。
/// - 其余路径由 `web` 指定的前端资源提供（磁盘目录或编译进二进制的资源）；找不到文件时回退到 `index.html`，
///   以支持前端 history 路由刷新。
/// - `cors_origins` 为允许跨域访问的前端来源（见 `WEBSTUDIO_CORS_ORIGINS`）。生产环境前端与后端同源时
///   浏览器不会发起跨域请求，此处的配置只影响开发环境直连后端的场景。
pub fn build_router(web: WebSource, state: AppState, cors_origins: &[String]) -> Router {
    // 访问控制中间件需要共享状态，在 state 被 with_state 消耗前克隆一份。
    let guard_state = state.clone();
    // 前端资源两种来源：磁盘目录用 ServeDir；内嵌资源用 web_assets::serve，二者的 SPA 回退语义保持一致。
    let static_files: Router = match web {
        WebSource::Dir(dir) => {
            // 回退文件：SPA 入口。目录不存在时请求会得到 404，启动时由 main 打印提示。
            let index = ServeFile::new(dir.join("index.html"));
            // 注意用 fallback 而不是 not_found_service：SPA 回退需要保持 200 状态码。
            Router::new().fallback_service(ServeDir::new(dir).fallback(index))
        }
        #[cfg(feature = "embed-web")]
        WebSource::Embedded => Router::new().fallback(crate::web_assets::serve),
    };

    Router::new()
        .route("/api/health", get(api::health))
        .route("/api/auth/login", post(api::auth::login))
        .route("/api/auth/logout", post(api::auth::logout))
        .route("/api/auth/me", get(api::auth::me))
        .route("/api/auth/password", post(api::auth::change_password))
        // 端口转发接口，均需登录；各处理函数内部自行校验 token。
        .route(
            "/api/portforward/settings",
            get(api::portforward::get_settings).put(api::portforward::put_settings),
        )
        .route(
            "/api/portforward/rules",
            get(api::portforward::list_rules).post(api::portforward::create_rule),
        )
        .route(
            "/api/portforward/rules/{id}",
            put(api::portforward::update_rule).delete(api::portforward::delete_rule),
        )
        .route("/api/portforward/rules/{id}/enabled", post(api::portforward::set_rule_enabled))
        .route("/api/portforward/rules/{id}/logs", get(api::portforward::rule_logs))
        // 动态域名接口，均需登录；各处理函数内部自行校验 token。
        .route(
            "/api/ddns/settings",
            get(api::ddns::get_settings).put(api::ddns::put_settings),
        )
        .route("/api/ddns/tasks", get(api::ddns::list_tasks).post(api::ddns::create_task))
        .route(
            "/api/ddns/tasks/{id}",
            put(api::ddns::update_task).delete(api::ddns::delete_task),
        )
        .route("/api/ddns/tasks/{id}/enabled", post(api::ddns::set_task_enabled))
        .route("/api/ddns/tasks/{id}/sync", post(api::ddns::trigger_task))
        .route("/api/ddns/tasks/{id}/logs", get(api::ddns::list_logs))
        .route("/api/ddns/tasks/{id}/domains/enabled", put(api::ddns::set_domain_enabled))
        .route("/api/ddns/tasks/{id}/domains/remove", post(api::ddns::remove_domain))
        .route("/api/ddns/tasks/{id}/domains/sync", post(api::ddns::trigger_domain))
        .route("/api/ddns/ip-test", post(api::ddns::test_ip))
        .route("/api/ddns/nic-addresses", post(api::ddns::list_nic_addresses))
        .route("/api/ddns/nic-names", get(api::ddns::list_nic_names))
        // 文件服务接口（共享目录、用户、WebDAV），均需登录；各处理函数内部自行校验 token。
        .route("/api/fileservice/state", get(api::fileservice::get_state))
        .route("/api/fileservice/webdav", put(api::fileservice::put_webdav))
        .route("/api/fileservice/ftp", put(api::fileservice::put_ftp))
        .route("/api/fileservice/dlna", put(api::fileservice::put_dlna))
        .route("/api/fileservice/mounts", post(api::fileservice::create_mount))
        .route(
            "/api/fileservice/mounts/{id}",
            put(api::fileservice::update_mount).delete(api::fileservice::delete_mount),
        )
        .route("/api/fileservice/users", post(api::fileservice::create_user))
        .route(
            "/api/fileservice/users/{id}",
            put(api::fileservice::update_user).delete(api::fileservice::delete_user),
        )
        // 总览接口，需要登录。
        .route("/api/overview", get(api::overview::get_overview))
        // SSL 证书接口，均需登录；各处理函数内部自行校验 token。
        .route("/api/ssl/certs", get(api::ssl::list_certs))
        .route("/api/ssl/certs/import", post(api::ssl::import_cert))
        .route("/api/ssl/certs/acme", post(api::ssl::create_acme))
        .route("/api/ssl/certs/{id}", delete(api::ssl::delete_cert))
        .route("/api/ssl/certs/{id}/renew", post(api::ssl::renew_cert))
        .route("/api/ssl/certs/{id}/export", get(api::ssl::export_cert))
        // IP 访问管理接口，均需登录。
        .route("/api/ipaccess", get(api::ipaccess::get_state))
        .route("/api/ipaccess/mode", put(api::ipaccess::put_mode))
        .route("/api/ipaccess/{kind}", post(api::ipaccess::create_rule))
        .route(
            "/api/ipaccess/{kind}/{id}",
            put(api::ipaccess::update_rule).delete(api::ipaccess::delete_rule),
        )
        // Web 终端接口，均需登录；WebSocket 在首条消息中校验令牌。`/sessions/{id}` 与 `/connections/{id}` 为不同前缀，互不冲突。
        .route(
            "/api/webterminal/connections",
            get(api::webterminal::list_connections).post(api::webterminal::create_connection),
        )
        .route(
            "/api/webterminal/connections/{id}",
            put(api::webterminal::update_connection).delete(api::webterminal::delete_connection),
        )
        .route("/api/webterminal/connections/check", post(api::webterminal::check_draft))
        .route("/api/webterminal/connections/{id}/check", post(api::webterminal::check_saved))
        .route("/api/webterminal/sessions", get(api::webterminal::list_sessions))
        .route("/api/webterminal/sessions/{id}", delete(api::webterminal::close_session))
        .route("/api/webterminal/ws", get(api::webterminal::ws))
        // 网络唤醒接口，均需登录。
        .route("/api/wol/devices", get(api::wol::list_devices).post(api::wol::create_device))
        .route(
            "/api/wol/devices/{id}",
            put(api::wol::update_device).delete(api::wol::delete_device),
        )
        .route("/api/wol/devices/{id}/wake", post(api::wol::wake_device))
        // Web 服务（反向代理）规则接口，均需登录。`/rules/order` 是字面路径，axum 会优先于 `/rules/{id}` 匹配。
        .route(
            "/api/webservice/rules",
            get(api::webservice::list_rules).post(api::webservice::create_rule),
        )
        .route("/api/webservice/rules/order", put(api::webservice::reorder_rules))
        // 分组接口：分组是保存在 webservice.toml 中的名称列表。删除分组会取消已关联规则的关联。
        .route(
            "/api/webservice/groups",
            get(api::webservice::list_groups)
                .post(api::webservice::create_group)
                .put(api::webservice::rename_group),
        )
        .route("/api/webservice/groups/remove", post(api::webservice::remove_group))
        .route(
            "/api/webservice/rules/{id}",
            put(api::webservice::update_rule).delete(api::webservice::delete_rule),
        )
        .route("/api/webservice/rules/{id}/enabled", post(api::webservice::set_rule_enabled))
        .route("/api/webservice/rules/{id}/logs", get(api::webservice::rule_logs))
        .route("/api/webservice/logs", get(api::webservice::all_logs))
        // 具体路由优先于通配路由，因此上面的接口不会落入 404 分支。
        .route("/api/{*rest}", any(api::not_found))
        .with_state(state)
        .fallback_service(static_files)
        // 访问控制最外层：被拒绝的来源连接接口与静态资源都得不到响应。
        .layer(middleware::from_fn_with_state(guard_state, api::ipaccess::access_guard))
        .layer(TraceLayer::new_for_http())
        // 跨域层放在最外层：浏览器的预检请求（OPTIONS，不带令牌）由它直接应答，不进入访问控制与路由。
        .layer(cors_layer(cors_origins))
}

/// 构建跨域层。
///
/// - 只放行 `origins` 中列出的来源，不使用通配 `*`：开启 `allow_credentials` 时通配来源会被浏览器拒绝，
///   而且只放行明确的本机开发地址更安全。
/// - 方法与请求头显式列出，不使用 `Any`，原因同上（带凭据时通配不生效）。
/// - 不合法的来源（无法作为 HTTP 头值）会被跳过并记录警告，不会导致服务启动失败。
fn cors_layer(origins: &[String]) -> CorsLayer {
    let allowed: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|origin| match HeaderValue::from_str(origin) {
            Ok(value) => Some(value),
            Err(err) => {
                tracing::warn!(origin = %origin, error = %err, "忽略不合法的跨域来源");
                None
            }
        })
        .collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        .allow_credentials(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Arc;

    use axum::body::{Body, to_bytes};
    use axum::extract::ConnectInfo;
    use axum::http::{Method, Request, StatusCode, header};
    use std::net::SocketAddr;
    use tower::ServiceExt;

    use crate::auth::AuthService;
    use crate::config::ConfigStore;

    /// 临时目录：同时作为前端目录与配置目录，测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-app-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            std::fs::write(dir.join("index.html"), "<html>SPA</html>").expect("写入 index.html");
            std::fs::write(dir.join("app.js"), "console.log(1)").expect("写入静态文件");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 构造测试用应用：配置目录为临时目录，并已初始化默认账号。
    fn test_app(tag: &str) -> (TempDir, Router) {
        let dir = TempDir::new(tag);
        let auth = AuthService::new(ConfigStore::new(&dir.0));
        auth.ensure_initialized().expect("初始化授权");
        let portforward = crate::portforward::PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log"))
            .expect("加载端口转发配置");
        let ddns = crate::ddns::DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载动态域名配置");
        let state = AppState {
            auth: Arc::new(auth),
            portforward: Arc::new(portforward),
            ddns: Arc::new(ddns),
            fileservice: Arc::new(
                crate::fileservice::FileServiceManager::load(ConfigStore::new(&dir.0)).expect("加载文件服务配置"),
            ),
            sysmon: Arc::new(crate::sysmon::SysMonitor::new()),
            ssl: Arc::new(crate::ssl::SslManager::load(ConfigStore::new(&dir.0)).expect("加载证书配置")),
            ipaccess: Arc::new(
                crate::ipaccess::IpAccessManager::load(ConfigStore::new(&dir.0)).expect("加载 IP 访问配置"),
            ),
            wol: Arc::new(crate::wol::WolManager::load(ConfigStore::new(&dir.0)).expect("加载网络唤醒配置")),
            webservice: Arc::new(
                crate::webservice::WebServiceManager::load(ConfigStore::new(&dir.0)).expect("加载 Web 服务配置"),
            ),
            webterminal: Arc::new(
                crate::webterminal::WebTerminalManager::load(ConfigStore::new(&dir.0)).expect("加载 Web 终端配置"),
            ),
        };
        let app = build_router(WebSource::Dir(dir.0.clone()), state, &[]);
        (dir, app)
    }

    /// 发送请求并返回 (状态码, 响应体文本)。
    async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String) {
        let resp = app.clone().oneshot(request).await.expect("请求应当成功返回");
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.expect("读取响应体");
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    fn get_request(path: &str, token: Option<&str>) -> Request<Body> {
        let mut builder = Request::get(path);
        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        builder.body(Body::empty()).unwrap()
    }

    fn post_login(username: &str, password: &str) -> Request<Body> {
        let body = serde_json::json!({ "username": username, "password": password }).to_string();
        Request::post("/api/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap()
    }

    fn post_logout(token: &str) -> Request<Body> {
        Request::post("/api/auth/logout")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap()
    }

    /// 登录并取出 token。
    async fn login_token(app: &Router, username: &str, password: &str) -> String {
        let (status, body) = send(app, post_login(username, password)).await;
        assert_eq!(status, StatusCode::OK, "登录应成功: {body}");
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        json["token"].as_str().expect("响应应包含 token").to_string()
    }

    #[tokio::test]
    async fn 健康检查返回_ok() {
        let (_dir, app) = test_app("health");
        let (status, body) = send(&app, get_request("/api/health", None)).await;
        assert_eq!(status, StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["ret"], 0);
        assert_eq!(json["status"], "ok");
    }

    #[tokio::test]
    async fn 未知接口返回_json_404而不是_spa() {
        let (_dir, app) = test_app("api404");
        let (status, body) = send(&app, get_request("/api/no-such-thing", None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("\"ret\":404"), "响应应为 JSON 错误: {body}");
        assert!(!body.contains("SPA"), "未知 API 不应回退到 index.html");
    }

    #[tokio::test]
    async fn 静态文件原样返回() {
        let (_dir, app) = test_app("static");
        let (status, body) = send(&app, get_request("/app.js", None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "console.log(1)");
    }

    #[tokio::test]
    async fn 前端路由回退到_index_html() {
        let (_dir, app) = test_app("spa");
        let (status, body) = send(&app, get_request("/login", None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "<html>SPA</html>");
    }

    #[tokio::test]
    async fn 默认账号登录成功并返回_token() {
        let (_dir, app) = test_app("login-ok");
        let (status, body) = send(&app, post_login("admin", "admin")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["ret"], 0);
        assert_eq!(json["username"], "admin");
        assert!(json["token"].as_str().is_some_and(|t| !t.is_empty()));
    }

    #[tokio::test]
    async fn 密码错误返回_401_与_json_消息() {
        let (_dir, app) = test_app("login-bad");
        let (status, body) = send(&app, post_login("admin", "wrong")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["ret"], 401);
        assert_eq!(json["msg"], "用户名或密码错误");
    }

    #[tokio::test]
    async fn 无_token_访问当前用户返回_401() {
        let (_dir, app) = test_app("me-none");
        let (status, _) = send(&app, get_request("/api/auth/me", None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn 有效_token_可以查询当前用户() {
        let (_dir, app) = test_app("me-ok");
        let token = login_token(&app, "admin", "admin").await;
        let (status, body) = send(&app, get_request("/api/auth/me", Some(&token))).await;
        assert_eq!(status, StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["username"], "admin");
    }

    #[tokio::test]
    async fn 重新登录后旧_token_失效() {
        let (_dir, app) = test_app("relogin");
        let old = login_token(&app, "admin", "admin").await;
        let new = login_token(&app, "admin", "admin").await;

        let (old_status, _) = send(&app, get_request("/api/auth/me", Some(&old))).await;
        assert_eq!(old_status, StatusCode::UNAUTHORIZED, "旧 token 应失效");
        let (new_status, _) = send(&app, get_request("/api/auth/me", Some(&new))).await;
        assert_eq!(new_status, StatusCode::OK);
    }

    #[tokio::test]
    async fn 登出后_token_失效() {
        let (_dir, app) = test_app("logout");
        let token = login_token(&app, "admin", "admin").await;
        let (status, _) = send(&app, post_logout(&token)).await;
        assert_eq!(status, StatusCode::OK);

        let (after, _) = send(&app, get_request("/api/auth/me", Some(&token))).await;
        assert_eq!(after, StatusCode::UNAUTHORIZED);
    }

    /// 构造修改密码请求；`token` 为 None 时不带请求头。
    fn post_change_password(token: Option<&str>, old: &str, new: &str) -> Request<Body> {
        let body = serde_json::json!({ "old_password": old, "new_password": new }).to_string();
        let mut builder = Request::post("/api/auth/password").header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        builder.body(Body::from(body)).unwrap()
    }

    #[tokio::test]
    async fn 修改密码未登录返回_401() {
        let (_dir, app) = test_app("chpw-noauth");
        let (status, _) = send(&app, post_change_password(None, "admin", "new-secret-1")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn 原密码错误返回_400_且消息明确() {
        let (_dir, app) = test_app("chpw-badold");
        let token = login_token(&app, "admin", "admin").await;
        let (status, body) = send(&app, post_change_password(Some(&token), "wrong", "new-secret-1")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["ret"], 400);
        assert_eq!(json["msg"], "原密码错误");
    }

    #[tokio::test]
    async fn 新密码过短返回_400() {
        let (_dir, app) = test_app("chpw-short");
        let token = login_token(&app, "admin", "admin").await;
        let (status, body) = send(&app, post_change_password(Some(&token), "admin", "abc")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("至少"), "应提示长度要求: {body}");
    }

    #[tokio::test]
    async fn 修改密码成功后旧_token_失效且可用新密码登录() {
        let (_dir, app) = test_app("chpw-flow");
        let token = login_token(&app, "admin", "admin").await;

        let (status, body) = send(&app, post_change_password(Some(&token), "admin", "new-secret-1")).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (me_status, _) = send(&app, get_request("/api/auth/me", Some(&token))).await;
        assert_eq!(me_status, StatusCode::UNAUTHORIZED, "改密后旧 token 应失效");

        let (old_login, _) = send(&app, post_login("admin", "admin")).await;
        assert_eq!(old_login, StatusCode::UNAUTHORIZED, "旧密码应失效");
        let new_token = login_token(&app, "admin", "new-secret-1").await;
        let (me_new, _) = send(&app, get_request("/api/auth/me", Some(&new_token))).await;
        assert_eq!(me_new, StatusCode::OK);
    }

    #[tokio::test]
    async fn 非_bearer_格式的请求头被拒绝() {
        let (_dir, app) = test_app("bad-header");
        let token = login_token(&app, "admin", "admin").await;
        let request = Request::get("/api/auth/me")
            .header(header::AUTHORIZATION, format!("Basic {token}"))
            .body(Body::empty())
            .unwrap();
        let (status, _) = send(&app, request).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    /// 构造带 JSON 请求体的请求；`token` 为 None 时不带认证头。
    fn json_request(method: Method, path: &str, token: Option<&str>, body: serde_json::Value) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        builder.body(Body::from(body.to_string())).unwrap()
    }

    /// 为请求设置 TCP 对端地址（`ConnectInfo`），模拟真实的来源 IP。
    fn from_peer(mut request: Request<Body>, peer: &str) -> Request<Body> {
        let addr: SocketAddr = peer.parse().expect("测试地址格式正确");
        request.extensions_mut().insert(ConnectInfo(addr));
        request
    }

    #[tokio::test]
    async fn ip_黑名单生效后远程请求被拒绝而其他地址放行() {
        let (_dir, app) = test_app("ip-black");
        let token = login_token(&app, "admin", "admin").await;
        let local = "127.0.0.1:5000";

        let add = from_peer(
            json_request(Method::POST, "/api/ipaccess/blacklist", Some(&token), serde_json::json!({ "ip": "10.0.0.9", "remark": "测试" })),
            local,
        );
        let (status, body) = send(&app, add).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let mode = from_peer(
            json_request(Method::PUT, "/api/ipaccess/mode", Some(&token), serde_json::json!({ "mode": "blacklist" })),
            local,
        );
        let (status, body) = send(&app, mode).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = send(&app, from_peer(get_request("/api/health", None), "10.0.0.9:6000")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(body.contains("\"ret\":403"), "应为 JSON 错误: {body}");

        let (status, _) = send(&app, from_peer(get_request("/api/health", None), "10.0.0.8:6000")).await;
        assert_eq!(status, StatusCode::OK);
        // 回环地址始终放行，即使它在黑名单中也不受影响。
        let (status, _) = send(&app, from_peer(get_request("/api/health", None), local)).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn ip_白名单模式不能把当前远程地址锁在外面() {
        let (_dir, app) = test_app("ip-lock");
        let token = login_token(&app, "admin", "admin").await;
        let mode = from_peer(
            json_request(Method::PUT, "/api/ipaccess/mode", Some(&token), serde_json::json!({ "mode": "whitelist" })),
            "192.168.1.20:5000",
        );
        let (status, body) = send(&app, mode).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body.contains("拒之门外"), "应提示防锁死: {body}");
    }

    #[tokio::test]
    async fn ip_名单条目非法或重复被拒绝() {
        let (_dir, app) = test_app("ip-invalid");
        let token = login_token(&app, "admin", "admin").await;
        let local = "127.0.0.1:5000";
        let bad = from_peer(
            json_request(Method::POST, "/api/ipaccess/whitelist", Some(&token), serde_json::json!({ "ip": "not-ip" })),
            local,
        );
        let (status, _) = send(&app, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let ok = || {
            from_peer(
                json_request(Method::POST, "/api/ipaccess/whitelist", Some(&token), serde_json::json!({ "ip": "192.168.1.1" })),
                local,
            )
        };
        assert_eq!(send(&app, ok()).await.0, StatusCode::OK);
        assert_eq!(send(&app, ok()).await.0, StatusCode::BAD_REQUEST, "重复条目应被拒绝");

        let unknown_kind = from_peer(
            json_request(Method::POST, "/api/ipaccess/other", Some(&token), serde_json::json!({ "ip": "1.1.1.1" })),
            local,
        );
        assert_eq!(send(&app, unknown_kind).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn ssl_导入不匹配的私钥被拒绝且自签证书可以生成() {
        let (_dir, app) = test_app("ssl-flow");
        let token = login_token(&app, "admin", "admin").await;

        let acme = json_request(
            Method::POST,
            "/api/ssl/certs/acme",
            Some(&token),
            serde_json::json!({ "ca": "self_signed", "domains": ["app.test"], "key_algorithm": "EC256" }),
        );
        let (status, body) = send(&app, acme).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["cert"]["status"], "ready");
        assert_eq!(json["cert"]["domains"][0], "app.test");

        // 列表与响应都不能包含私钥
        let (status, body) = send(&app, get_request("/api/ssl/certs", Some(&token))).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.contains("PRIVATE KEY"), "列表不应返回私钥: {body}");

        let bad_import = json_request(
            Method::POST,
            "/api/ssl/certs/import",
            Some(&token),
            serde_json::json!({ "source": "paste", "cert_pem": "x", "key_pem": "y" }),
        );
        let (status, _) = send(&app, bad_import).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn ssl_acme_缺少令牌时直接返回_400() {
        let (_dir, app) = test_app("ssl-token");
        let token = login_token(&app, "admin", "admin").await;
        let request = json_request(
            Method::POST,
            "/api/ssl/certs/acme",
            Some(&token),
            serde_json::json!({ "ca": "letsencrypt", "domains": ["app.example.com"], "key_algorithm": "RSA2048" }),
        );
        let (status, body) = send(&app, request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body.contains("令牌"), "{body}");
    }

    #[tokio::test]
    async fn ssl_导出_ready_证书返回_zip_且需要登录() {
        let (_dir, app) = test_app("ssl-export");
        let token = login_token(&app, "admin", "admin").await;
        // 自签证书同步生成，状态直接为 ready，不需要网络。
        let create = json_request(
            Method::POST,
            "/api/ssl/certs/acme",
            Some(&token),
            serde_json::json!({ "ca": "self_signed", "remark": "导出 测试", "domains": ["app.test"], "key_algorithm": "EC256" }),
        );
        let (status, body) = send(&app, create).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let id = serde_json::from_str::<serde_json::Value>(&body).expect("JSON")["cert"]["id"]
            .as_str()
            .expect("包含证书 id")
            .to_string();

        // 未登录不能导出（私钥会离开服务器）。
        let (status, _) = send(&app, get_request(&format!("/api/ssl/certs/{id}/export"), None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let resp = app
            .clone()
            .oneshot(get_request(&format!("/api/ssl/certs/{id}/export"), Some(&token)))
            .await
            .expect("请求应当成功返回");
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "application/zip");
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
        let disposition = resp.headers()[header::CONTENT_DISPOSITION].to_str().expect("ASCII 响应头").to_string();
        assert!(disposition.starts_with("attachment; filename=\""), "{disposition}");
        assert!(disposition.contains("filename*=UTF-8''"), "{disposition}");
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.expect("读取响应体");

        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).expect("响应是合法的 ZIP");
        let mut names: Vec<String> = zip.file_names().filter_map(|name| name.ok().map(|n| n.into_owned())).collect();
        names.sort();
        assert_eq!(names, vec!["cert.pem", "fullchain.pem", "key.pem"]);
        let mut key = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("key.pem").expect("含私钥"), &mut key).expect("私钥为文本");
        assert!(key.contains("PRIVATE KEY"), "key.pem 应为 PEM 私钥");

        // 不存在的证书返回 404。
        let (status, _) = send(&app, get_request("/api/ssl/certs/not-exist/export", Some(&token))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn wol_设备的增删改唤醒与校验() {
        let (dir, app) = test_app("wol-flow");
        let token = login_token(&app, "admin", "admin").await;

        // MAC 格式不合法时返回 400，且不写入设备。
        let bad = json_request(
            Method::POST,
            "/api/wol/devices",
            Some(&token),
            serde_json::json!({ "name": "坏", "macs": "not-a-mac" }),
        );
        assert_eq!(send(&app, bad).await.0, StatusCode::BAD_REQUEST);

        // 合法设备：MAC 统一为小写，端口与重复次数取缺省值。
        let create = json_request(
            Method::POST,
            "/api/wol/devices",
            Some(&token),
            serde_json::json!({ "name": "default", "macs": "EA-75-7A-03-5B-C3", "broadcast_ips": "" }),
        );
        let (status, body) = send(&app, create).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let created: serde_json::Value = serde_json::from_str(&body).expect("响应为 JSON");
        let id = created["device"]["id"].as_str().expect("包含设备 id").to_string();
        assert_eq!(created["device"]["macs"][0], "ea:75:7a:03:5b:c3");
        assert_eq!(created["device"]["port"], 9);
        assert_eq!(created["device"]["repeat"], 5);

        // 列表中可以看到该设备，且已写入 wol.toml。
        let (status, body) = send(&app, get_request("/api/wol/devices", Some(&token))).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("ea:75:7a:03:5b:c3"), "{body}");
        assert!(dir.0.join("wol.toml").exists(), "应当写入 wol.toml");

        // 修改设备：id 保持不变。
        let update = json_request(
            Method::PUT,
            &format!("/api/wol/devices/{id}"),
            Some(&token),
            serde_json::json!({ "name": "书房", "macs": "11:22:33:44:55:66", "port": 7, "repeat": 3 }),
        );
        let (status, body) = send(&app, update).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let updated: serde_json::Value = serde_json::from_str(&body).expect("响应为 JSON");
        assert_eq!(updated["device"]["id"], id.as_str());
        assert_eq!(updated["device"]["name"], "书房");

        // 指定的广播地址不在本机网段（TEST-NET-3）时，唤醒返回 400 且不发送任何数据。
        let set_bcast = json_request(
            Method::PUT,
            &format!("/api/wol/devices/{id}"),
            Some(&token),
            serde_json::json!({ "name": "书房", "macs": "11:22:33:44:55:66", "broadcast_ips": "203.0.113.255" }),
        );
        assert_eq!(send(&app, set_bcast).await.0, StatusCode::OK);
        let wake = Request::builder()
            .method(Method::POST)
            .uri(format!("/api/wol/devices/{id}/wake"))
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .expect("构造请求");
        let (status, body) = send(&app, wake).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body.contains("广播地址"), "{body}");

        // 删除后列表为空；再次删除返回 404。
        let delete = Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/wol/devices/{id}"))
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .expect("构造请求");
        assert_eq!(send(&app, delete).await.0, StatusCode::OK);
        let delete_again = Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/wol/devices/{id}"))
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .expect("构造请求");
        assert_eq!(send(&app, delete_again).await.0, StatusCode::NOT_FOUND);
    }
}
