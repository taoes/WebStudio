//! Web 终端接口：`/api/webterminal/*`。
//!
//! 连接增删改查与会话列表均为普通 JSON 接口，需要登录。
//! 终端数据走 `/api/webterminal/ws`：浏览器原生 WebSocket 无法携带 `Authorization` 头，
//! 因此令牌放在连接建立后的第一条消息里，不放在 URL 中（URL 会被访问日志记录）。

use std::time::Duration;

use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, mpsc};

use super::{ApiError, AppState, RET_OK, require_login};
use crate::webterminal::backend::{self, Event, Input};
use crate::webterminal::check::{self, CheckReport};
use crate::webterminal::{Connection, ConnectionInput, ConnectionView, SessionView, WebTerminalError};

/// 等待第一条 `open` 消息的最长时间，超时即断开，避免空连接长期占用。
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// 客户端输入通道的容量。
const INPUT_QUEUE: usize = 256;
/// 后端输出通道的容量。
const EVENT_QUEUE: usize = 256;
/// 未指定终端尺寸时的缺省列数。
const DEFAULT_COLS: u16 = 80;
/// 未指定终端尺寸时的缺省行数。
const DEFAULT_ROWS: u16 = 24;

/// 连接列表响应。
#[derive(Debug, Serialize)]
pub struct ListResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 全部连接（不含敏感字段）。
    pub connections: Vec<ConnectionView>,
    /// 配置加载时的问题提示。
    pub warnings: Vec<String>,
}

/// 单个连接的响应。
#[derive(Debug, Serialize)]
pub struct ConnectionResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 连接。
    pub connection: ConnectionView,
}

/// 会话列表响应。
#[derive(Debug, Serialize)]
pub struct SessionsResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 正在进行中的会话。
    pub sessions: Vec<SessionView>,
}

/// 联通性检查响应。
#[derive(Debug, Serialize)]
pub struct CheckResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
    /// 检查报告：ping、连接、测试命令三步的结果。
    pub report: CheckReport,
}

/// 联通性检查请求（未保存的表单内容）。字段与新增、修改连接一致；
/// 编辑中的连接带上 `id`，留空的密码、私钥、口令沿用已保存的值，与保存时的规则相同。
#[derive(Debug, Deserialize)]
pub struct CheckRequest {
    /// 编辑中的连接 id；新增时省略。
    #[serde(default)]
    pub id: Option<String>,
    /// 与新增、修改连接相同的字段。
    #[serde(flatten)]
    pub input: ConnectionInput,
}

/// 仅返回成功状态的响应。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 业务返回码，固定为 0。
    pub ret: i32,
}

/// WebSocket 上客户端发来的控制消息（文本帧，JSON 格式）。
///
/// `open` 必须是第一条消息；之后只允许 `resize`。键盘数据走二进制帧，不经过 JSON。
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    /// 打开终端：携带登录令牌、连接 id 与初始尺寸。
    Open {
        /// 登录令牌，与 HTTP 接口的 `Authorization: Bearer` 相同。
        token: String,
        /// 要打开的连接 id。
        connection_id: String,
        /// 初始列数，缺省 80。
        #[serde(default = "default_cols")]
        cols: u16,
        /// 初始行数，缺省 24。
        #[serde(default = "default_rows")]
        rows: u16,
    },
    /// 窗口尺寸变化。
    Resize {
        /// 新的列数。
        cols: u16,
        /// 新的行数。
        rows: u16,
    },
}

/// `open` 消息缺省列数。
fn default_cols() -> u16 {
    DEFAULT_COLS
}

/// `open` 消息缺省行数。
fn default_rows() -> u16 {
    DEFAULT_ROWS
}

/// `GET /api/webterminal/connections`：返回全部连接。
pub async fn list_connections(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<ListResponse>, ApiError> {
    require_login(&state, &headers).await?;
    Ok(Json(ListResponse {
        ret: RET_OK,
        connections: state.webterminal.list(),
        warnings: state.webterminal.warnings().to_vec(),
    }))
}

/// `POST /api/webterminal/connections`：新增连接。
pub async fn create_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionInput>,
) -> Result<Json<ConnectionResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.webterminal.clone();
    let connection = run_blocking(move || manager.create(body)).await?;
    Ok(Json(ConnectionResponse { ret: RET_OK, connection }))
}

/// `PUT /api/webterminal/connections/{id}`：修改连接。
pub async fn update_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<ConnectionInput>,
) -> Result<Json<ConnectionResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.webterminal.clone();
    let connection = run_blocking(move || manager.update(&id, body)).await?;
    Ok(Json(ConnectionResponse { ret: RET_OK, connection }))
}

/// `DELETE /api/webterminal/connections/{id}`：删除连接，并关闭其正在进行的会话。
pub async fn delete_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.webterminal.clone();
    run_blocking(move || manager.remove(&id)).await?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// `POST /api/webterminal/connections/check`：检查表单中尚未保存的连接，不写入配置。
pub async fn check_draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CheckRequest>,
) -> Result<Json<CheckResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let manager = state.webterminal.clone();
    let connection = run_blocking(move || manager.prepare_check(body.id.as_deref(), body.input)).await?;
    let report = check::run(&connection).await;
    Ok(Json(CheckResponse { ret: RET_OK, report }))
}

/// `POST /api/webterminal/connections/{id}/check`：检查已保存的连接，使用其保存的测试命令。
pub async fn check_saved(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<CheckResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let connection = state.webterminal.get(&id)?;
    let report = check::run(&connection).await;
    Ok(Json(CheckResponse { ret: RET_OK, report }))
}

/// `GET /api/webterminal/sessions`：返回正在进行的会话。
pub async fn list_sessions(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<SessionsResponse>, ApiError> {
    require_login(&state, &headers).await?;
    Ok(Json(SessionsResponse {
        ret: RET_OK,
        sessions: state.webterminal.list_sessions(),
    }))
}

/// `DELETE /api/webterminal/sessions/{id}`：强制关闭一个会话。
pub async fn close_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    require_login(&state, &headers).await?;
    state.webterminal.close_session(&id)?;
    Ok(Json(OkResponse { ret: RET_OK }))
}

/// `GET /api/webterminal/ws`：升级为 WebSocket，之后的鉴权与会话在 [`serve`] 中完成。
pub async fn ws(State(state): State<AppState>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| serve(state, socket))
}

/// 一个终端会话的完整生命周期：等待 `open`、鉴权、启动后端、转发数据，直到任一方结束。
async fn serve(state: AppState, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();

    let (token, connection_id, cols, rows) = match tokio::time::timeout(OPEN_TIMEOUT, read_open(&mut stream)).await {
        Ok(Ok(open)) => open,
        Ok(Err(reason)) => return close_with_reason(&mut sink, &reason).await,
        Err(_) => return close_with_reason(&mut sink, "等待连接参数超时").await,
    };

    // 与 HTTP 接口使用同一套令牌校验；校验失败时不返回任何连接信息。
    if !verify_token(&state, token).await {
        return close_with_reason(&mut sink, "未登录或登录已失效").await;
    }

    let connection: Connection = match state.webterminal.get(&connection_id) {
        Ok(connection) => connection,
        Err(err) => return close_with_reason(&mut sink, &err.to_string()).await,
    };

    let (cols, rows) = backend::clamp_size(cols, rows);
    let session = state.webterminal.begin_session(&connection);
    let (input_tx, input_rx) = mpsc::channel::<Input>(INPUT_QUEUE);
    let (event_tx, mut event_rx) = mpsc::channel::<Event>(EVENT_QUEUE);
    backend::spawn(connection, cols, rows, input_rx, event_tx);

    relay(&mut sink, &mut stream, input_tx, &mut event_rx, &session.close).await;

    // 会话结束：移除登记并关闭 WebSocket。input_tx 随 relay 返回被释放，后端会随之结束。
    state.webterminal.end_session(&session.id);
    let _ = sink.close().await;
}

/// 读取第一条消息，必须是 `open`。返回令牌、连接 id 与初始尺寸；失败时返回面向用户的原因。
async fn read_open(
    stream: &mut SplitStream<WebSocket>,
) -> Result<(String, String, u16, u16), String> {
    match stream.next().await {
        Some(Ok(Message::Text(text))) => match serde_json::from_str::<ClientMessage>(text.as_str()) {
            Ok(ClientMessage::Open {
                token,
                connection_id,
                cols,
                rows,
            }) => Ok((token, connection_id, cols, rows)),
            _ => Err("首条消息必须是 open".to_string()),
        },
        _ => Err("首条消息必须是 open".to_string()),
    }
}

/// 在阻塞线程中校验令牌。任何异常都视为校验失败。
async fn verify_token(state: &AppState, token: String) -> bool {
    let auth = state.auth.clone();
    tokio::task::spawn_blocking(move || auth.verify_token(&token).is_ok())
        .await
        .unwrap_or(false)
}

/// 在两个方向之间转发数据，直到会话结束：
/// - 后端输出 -> WebSocket 二进制帧，状态变化与结束原因用文本帧（JSON）通知；
/// - WebSocket 二进制帧 -> 后端输入，文本帧中的 `resize` 转为窗口尺寸变化；
/// - 管理员强制关闭（`close` 信号）时结束。
async fn relay(
    sink: &mut SplitSink<WebSocket, Message>,
    stream: &mut SplitStream<WebSocket>,
    input: mpsc::Sender<Input>,
    events: &mut mpsc::Receiver<Event>,
    close: &Notify,
) {
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Some(Event::Connected) => {
                    if send_status(sink, "connected", None).await.is_err() {
                        break;
                    }
                }
                Some(Event::Data(bytes)) => {
                    if sink.send(Message::Binary(bytes.into())).await.is_err() {
                        break;
                    }
                }
                Some(Event::Closed(reason)) => {
                    let _ = send_status(sink, "closed", reason).await;
                    break;
                }
                // 后端任务已经结束且没有发送 Closed（不应发生），直接结束。
                None => break,
            },
            frame = stream.next() => match frame {
                Some(Ok(Message::Binary(bytes))) => {
                    if input.send(Input::Data(bytes.to_vec())).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Text(text))) => {
                    // 只接受 resize 控制消息；格式错误的消息直接忽略，不断开会话。
                    if let Ok(ClientMessage::Resize { cols, rows }) = serde_json::from_str::<ClientMessage>(text.as_str()) {
                        let (cols, rows) = backend::clamp_size(cols, rows);
                        if input.send(Input::Resize { cols, rows }).await.is_err() {
                            break;
                        }
                    }
                }
                // 客户端关闭、出错或连接结束。Ping、Pong 由 axum 自动处理，这里忽略。
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            _ = close.notified() => {
                let _ = send_status(sink, "closed", Some("会话已被管理员关闭".to_string())).await;
                break;
            }
        }
    }
}

/// 发送状态消息（文本帧）。`status` 为 `connected` 或 `closed`，`message` 为可选的原因。
async fn send_status(
    sink: &mut SplitSink<WebSocket, Message>,
    status: &str,
    message: Option<String>,
) -> Result<(), axum::Error> {
    let payload = serde_json::json!({ "type": "status", "status": status, "message": message });
    sink.send(Message::Text(payload.to_string().into())).await
}

/// 以一条 `closed` 状态消息结束 WebSocket。
async fn close_with_reason(sink: &mut SplitSink<WebSocket, Message>, reason: &str) {
    let _ = send_status(sink, "closed", Some(reason.to_string())).await;
    let _ = sink.close().await;
}

/// 在阻塞线程中执行会读写配置文件的操作，并把任务异常转换为内部错误。
async fn run_blocking<T, F>(task: F) -> Result<T, ApiError>
where
    F: FnOnce() -> Result<T, WebTerminalError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "Web 终端阻塞任务异常退出");
            ApiError::internal()
        })?
        .map_err(ApiError::from)
}
