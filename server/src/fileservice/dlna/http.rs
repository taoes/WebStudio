//! DLNA 的 HTTP 接口：设备描述、服务描述、SOAP 控制、事件订阅占位与媒体文件下载。
//!
//! 媒体文件由 `tower-http` 的 `ServeFile` 输出，自动支持 Range 请求，电视与播放器拖动进度条依赖它。

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use super::content::{self, ObjectRef};
use super::xml::{self, CONNECTION_MANAGER, CONTENT_DIRECTORY};
use crate::fileservice::FileServiceManager;

/// XML 响应的 Content-Type，UPnP 规范要求带字符集。
const XML_CONTENT_TYPE: &str = "text/xml; charset=\"utf-8\"";

/// 构造 DLNA 的 HTTP 路由。
pub fn router(manager: Arc<FileServiceManager>) -> Router {
    Router::new()
        .route("/device.xml", get(device))
        .route("/ContentDirectory.xml", get(content_directory_scpd))
        .route("/ConnectionManager.xml", get(connection_manager_scpd))
        .route("/control/ContentDirectory", post(content_directory_control))
        .route(
            "/control/ConnectionManager",
            post(connection_manager_control),
        )
        .route("/media/{id}", get(media))
        .fallback(fallback)
        .with_state(manager)
}

/// 请求的 Host 头对应的基址（`http://host:port`）。缺失时使用本机地址。
fn base_url(headers: &HeaderMap, port: u16) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}:{port}", super::ssdp::local_host()));
    format!("http://{host}")
}

/// 带 XML Content-Type 的响应。
fn xml_response(status: StatusCode, body: String) -> Response {
    let mut response = (status, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(XML_CONTENT_TYPE),
    );
    response
}

/// `GET /device.xml`：设备描述。
async fn device(State(manager): State<Arc<FileServiceManager>>, headers: HeaderMap) -> Response {
    let settings = manager.dlna_settings();
    let base = base_url(&headers, settings.port);
    xml_response(
        StatusCode::OK,
        xml::device_description(&base, &settings.friendly_name, &settings.uuid),
    )
}

/// `GET /ContentDirectory.xml`：内容目录服务描述。
async fn content_directory_scpd() -> Response {
    xml_response(StatusCode::OK, xml::CONTENT_DIRECTORY_SCPD.to_string())
}

/// `GET /ConnectionManager.xml`：连接管理服务描述。
async fn connection_manager_scpd() -> Response {
    xml_response(StatusCode::OK, xml::CONNECTION_MANAGER_SCPD.to_string())
}

/// 从 SOAPAction 头取出动作名，形如 `"urn:...:ContentDirectory:1#Browse"`。
fn soap_action(headers: &HeaderMap) -> String {
    headers
        .get("soapaction")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().trim_matches('"'))
        .and_then(|value| value.rsplit_once('#').map(|(_, action)| action.to_string()))
        .unwrap_or_default()
}

/// `POST /control/ContentDirectory`：内容目录的 SOAP 动作。
async fn content_directory_control(
    State(manager): State<Arc<FileServiceManager>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    match soap_action(&headers).as_str() {
        "Browse" => browse(manager, headers, body).await,
        "GetSearchCapabilities" => soap_ok(format!(
            r#"<u:GetSearchCapabilitiesResponse xmlns:u="{CONTENT_DIRECTORY}"><SearchCaps></SearchCaps></u:GetSearchCapabilitiesResponse>"#
        )),
        "GetSortCapabilities" => soap_ok(format!(
            r#"<u:GetSortCapabilitiesResponse xmlns:u="{CONTENT_DIRECTORY}"><SortCaps></SortCaps></u:GetSortCapabilitiesResponse>"#
        )),
        "GetSystemUpdateID" => soap_ok(format!(
            r#"<u:GetSystemUpdateIDResponse xmlns:u="{CONTENT_DIRECTORY}"><Id>0</Id></u:GetSystemUpdateIDResponse>"#
        )),
        _ => soap_error(401, "Invalid Action"),
    }
}

/// `POST /control/ConnectionManager`：连接管理的 SOAP 动作，只实现 GetProtocolInfo。
async fn connection_manager_control(headers: HeaderMap) -> Response {
    match soap_action(&headers).as_str() {
        "GetProtocolInfo" => soap_ok(format!(
            r#"<u:GetProtocolInfoResponse xmlns:u="{CONNECTION_MANAGER}"><Source>http-get:*:*:*</Source><Sink></Sink></u:GetProtocolInfoResponse>"#
        )),
        _ => soap_error(401, "Invalid Action"),
    }
}

/// 执行 Browse。参数缺省值按规范：ObjectID 必填（缺失视为根），BrowseFlag 缺省为直接子对象。
async fn browse(manager: Arc<FileServiceManager>, headers: HeaderMap, body: String) -> Response {
    let object_id =
        xml::soap_arg(&body, "ObjectID").unwrap_or_else(|| content::ROOT_ID.to_string());
    let direct = xml::soap_arg(&body, "BrowseFlag").as_deref() != Some("BrowseMetadata");
    let start = xml::soap_arg(&body, "StartingIndex")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let count = xml::soap_arg(&body, "RequestedCount")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let base = base_url(&headers, manager.dlna_settings().port);
    let mounts = manager.dlna_shared_mounts();

    // 目录读取是阻塞的文件系统操作，放到阻塞线程池里执行。
    let result = tokio::task::spawn_blocking(move || {
        content::browse(&mounts, &object_id, direct, start, count)
    })
    .await
    .unwrap_or(None);
    match result {
        Some(result) => {
            let returned = result.children.len();
            let didl = xml::didl(&result.children, &base);
            soap_ok_raw(xml::browse_response(&didl, returned, result.total))
        }
        None => soap_error(701, "No such object"),
    }
}

/// 包装为 SOAP 成功应答。`inner` 为 `<u:XxxResponse>` 元素。
fn soap_ok(inner: String) -> Response {
    soap_ok_raw(xml::soap_envelope(&inner))
}

/// 直接返回已经完整的 SOAP 报文。
fn soap_ok_raw(envelope: String) -> Response {
    xml_response(StatusCode::OK, envelope)
}

/// SOAP 错误应答，HTTP 状态为 500，错误码放在报文体中。
fn soap_error(code: u16, description: &str) -> Response {
    xml_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        xml::soap_fault(code, description),
    )
}

/// `GET /media/{id}`：返回媒体文件内容，支持 Range。
///
/// 只有当前仍处于共享列表中的目录下的媒体文件才会返回；其他情况统一 404。
async fn media(
    State(manager): State<Arc<FileServiceManager>>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(ObjectRef::Path { mount_id, rel }) = content::parse_object_id(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(mount) = manager
        .dlna_shared_mounts()
        .into_iter()
        .find(|mount| mount.id == mount_id)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(path) = content::resolve(&PathBuf::from(&mount.path), &rel) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let is_media = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(content::media_type)
        .is_some();
    if !path.is_file() || !is_media {
        return StatusCode::NOT_FOUND.into_response();
    }
    match ServeFile::new(path).oneshot(req).await {
        Ok(response) => response.map(Body::new),
        Err(never) => match never {},
    }
}

/// 其余请求：事件订阅（SUBSCRIBE / UNSUBSCRIBE）返回成功但不推送事件，其余返回 404。
///
/// 不推送事件意味着客户端不会得到内容变化的通知，需要手动刷新列表；这是当前实现的已知限制。
async fn fallback(request: Request) -> Response {
    match request.method().as_str() {
        "SUBSCRIBE" => {
            let mut response = StatusCode::OK.into_response();
            let headers = response.headers_mut();
            headers.insert(
                "SID",
                HeaderValue::from_static("uuid:webstudio-dlna-subscription"),
            );
            headers.insert("TIMEOUT", HeaderValue::from_static("Second-1800"));
            response
        }
        "UNSUBSCRIBE" => StatusCode::OK.into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use axum::body::to_bytes;
    use axum::http::Request as HttpRequest;

    use crate::config::ConfigStore;
    use crate::fileservice::model::DlnaSettings;

    /// 临时目录：测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("webstudio-dlna-http-{tag}-{}", std::process::id()));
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

    /// 构造一个已共享 `media` 目录的管理器；目录里有一个视频、一个子目录与一个文本文件。
    async fn setup(tag: &str) -> (TempDir, Arc<FileServiceManager>, String) {
        let dir = TempDir::new(tag);
        let media = dir.0.join("media");
        std::fs::create_dir_all(media.join("sub")).unwrap();
        std::fs::write(media.join("movie.mp4"), "0123456789").unwrap();
        std::fs::write(media.join("notes.txt"), "text").unwrap();
        let manager =
            Arc::new(FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).unwrap());
        let mount = manager
            .create_mount("media", media.to_str().unwrap())
            .unwrap();
        manager
            .clone()
            .set_dlna(DlnaSettings {
                enabled: false,
                port: 8200,
                friendly_name: "测试 & 设备".to_string(),
                uuid: String::new(),
                mount_ids: vec![mount.id.clone()],
            })
            .await
            .unwrap();
        (dir, manager, mount.id)
    }

    async fn send(app: &Router, request: HttpRequest<Body>) -> (StatusCode, HeaderMap, String) {
        use tower::ServiceExt;
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    fn browse_body(object_id: &str, flag: &str, start: usize, count: usize) -> String {
        format!(
            r#"<?xml version="1.0"?><s:Envelope><s:Body><u:Browse xmlns:u="{CONTENT_DIRECTORY}"><ObjectID>{object_id}</ObjectID><BrowseFlag>{flag}</BrowseFlag><Filter>*</Filter><StartingIndex>{start}</StartingIndex><RequestedCount>{count}</RequestedCount><SortCriteria></SortCriteria></u:Browse></s:Body></s:Envelope>"#
        )
    }

    fn soap_request(action: &str, body: String) -> HttpRequest<Body> {
        HttpRequest::builder()
            .method("POST")
            .uri("/control/ContentDirectory")
            .header(header::HOST, "192.168.1.2:8200")
            .header("SOAPAction", format!("\"{CONTENT_DIRECTORY}#{action}\""))
            .body(Body::from(body))
            .unwrap()
    }

    #[tokio::test]
    async fn 设备描述使用设置中的名称并转义() {
        let (_dir, manager, _) = setup("device").await;
        let app = router(manager);
        let request = HttpRequest::builder()
            .uri("/device.xml")
            .header(header::HOST, "192.168.1.2:8200")
            .body(Body::empty())
            .unwrap();
        let (status, headers, body) = send(&app, request).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            headers[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/xml")
        );
        assert!(body.contains("<friendlyName>测试 &amp; 设备</friendlyName>"));
        assert!(body.contains("<URLBase>http://192.168.1.2:8200</URLBase>"));
    }

    #[tokio::test]
    async fn 浏览根目录列出共享目录() {
        let (_dir, manager, mount_id) = setup("root").await;
        let app = router(manager);
        let (status, _, body) = send(
            &app,
            soap_request(
                "Browse",
                browse_body(content::ROOT_ID, "BrowseDirectChildren", 0, 0),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        // Result 内的 DIDL 被转义，这里检查转义后的形式。
        assert!(
            body.contains("&lt;container id=&quot;m"),
            "应包含共享目录容器"
        );
        assert!(body.contains("<NumberReturned>1</NumberReturned>"));
        assert!(body.contains("<TotalMatches>1</TotalMatches>"));
        assert!(body.contains(&xml::escape(&content::object_id(&mount_id, ""))));
    }

    #[tokio::test]
    async fn 浏览目录返回媒体文件且媒体地址可以按区间下载() {
        let (_dir, manager, mount_id) = setup("browse-media").await;
        let app = router(manager);
        let mount_object = content::object_id(&mount_id, "");
        let (status, _, body) = send(
            &app,
            soap_request(
                "Browse",
                browse_body(&mount_object, "BrowseDirectChildren", 0, 0),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("&lt;container id=&quot;p"), "子目录应出现");
        assert!(body.contains("movie.mp4"), "视频应出现");
        assert!(!body.contains("notes.txt"), "不支持的文件不应出现");
        assert!(body.contains("<TotalMatches>2</TotalMatches>"));

        // 从 DIDL 中取出媒体对象 id，再用 Range 请求前 4 字节。
        let movie_id = content::object_id(&mount_id, "movie.mp4");
        let media_uri = format!("/media/{movie_id}");
        let request = HttpRequest::builder()
            .uri(&media_uri)
            .header(header::RANGE, "bytes=0-3")
            .body(Body::empty())
            .unwrap();
        let (status, headers, bytes) = send(&app, request).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(bytes, "0123");
        assert!(headers.contains_key(header::CONTENT_RANGE));
    }

    #[tokio::test]
    async fn 元数据浏览与分页参数生效() {
        let (_dir, manager, mount_id) = setup("paging").await;
        let app = router(manager);
        let (_, _, body) = send(
            &app,
            soap_request(
                "Browse",
                browse_body(
                    &content::object_id(&mount_id, "movie.mp4"),
                    "BrowseMetadata",
                    0,
                    0,
                ),
            ),
        )
        .await;
        assert!(body.contains("<NumberReturned>1</NumberReturned>"));
        assert!(body.contains("movie.mp4"));

        let (_, _, page) = send(
            &app,
            soap_request(
                "Browse",
                browse_body(
                    &content::object_id(&mount_id, ""),
                    "BrowseDirectChildren",
                    1,
                    1,
                ),
            ),
        )
        .await;
        assert!(page.contains("<NumberReturned>1</NumberReturned>"));
        assert!(page.contains("<TotalMatches>2</TotalMatches>"));
    }

    #[tokio::test]
    async fn 未知对象与越界路径返回错误或_404() {
        let (_dir, manager, mount_id) = setup("deny").await;
        let app = router(manager);
        let (status, _, body) = send(
            &app,
            soap_request(
                "Browse",
                browse_body("not-a-valid-id", "BrowseDirectChildren", 0, 0),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(body.contains("<errorCode>701</errorCode>"));

        // 以文件名构造的 .. 路径：对象 id 解析即失败。
        let traversal = format!(
            "/media/p{}.{}",
            b64(&mount_id),
            b64("../config/fileservice.toml")
        );
        let request = HttpRequest::builder()
            .uri(traversal)
            .body(Body::empty())
            .unwrap();
        let (status, _, _) = send(&app, request).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        // 非媒体文件即使存在也不输出。
        let text_id = content::object_id(&mount_id, "notes.txt");
        let request = HttpRequest::builder()
            .uri(format!("/media/{text_id}"))
            .body(Body::empty())
            .unwrap();
        let (status, _, _) = send(&app, request).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn 未知动作返回_401_订阅请求返回成功() {
        let (_dir, manager, _) = setup("actions").await;
        let app = router(manager);
        let (status, _, body) = send(
            &app,
            soap_request("Delete", browse_body("0", "BrowseDirectChildren", 0, 0)),
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(body.contains("<errorCode>401</errorCode>"));

        let request = HttpRequest::builder()
            .method("SUBSCRIBE")
            .uri("/event/ContentDirectory")
            .body(Body::empty())
            .unwrap();
        let (status, headers, _) = send(&app, request).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers.contains_key("SID"));
    }

    /// 测试用的 base64 编码，与 `content::object_id` 的编码方式一致。
    fn b64(text: &str) -> String {
        use base64::Engine;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text)
    }
}
