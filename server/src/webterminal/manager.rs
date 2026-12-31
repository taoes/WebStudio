//! Web 终端连接的增删改查与会话登记。
//!
//! 连接列表保存在内存的互斥锁中；每次修改先写入 `webterminal.toml`，写入成功后再替换内存中的列表，
//! 写入失败时内存与文件保持一致（都不变）。
//!
//! 会话登记只记录“正在进行中的终端会话”，供会话列表展示与管理员强制关闭。
//! 会话本身的数据收发在 WebSocket 处理函数与后端任务中完成，这里不持有终端数据。

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::Notify;

use super::error::WebTerminalError;
use super::model::{Connection, ConnectionDraft, ConnectionInput, ConnectionKind, ConnectionView};
use super::store;
use crate::config::ConfigStore;

/// 正在进行中的会话登记项。
struct SessionEntry {
    /// 会话唯一标识，服务端生成。
    id: String,
    /// 所属连接的 id，删除连接时用来找出需要关闭的会话。
    connection_id: String,
    /// 连接名称快照，连接改名或删除后仍可展示。
    connection_name: String,
    /// 连接类型快照。
    kind: ConnectionKind,
    /// 开始时间（Unix 秒）。
    started_at: i64,
    /// 关闭信号：管理员强制关闭或删除连接时通知，WebSocket 处理函数收到后结束会话。
    close: Arc<Notify>,
}

/// 会话登记的返回视图，给会话列表页使用。
#[derive(Debug, Clone, Serialize)]
pub struct SessionView {
    /// 会话唯一标识。
    pub id: String,
    /// 所属连接的 id。
    pub connection_id: String,
    /// 连接名称。
    pub connection_name: String,
    /// 连接类型。
    pub kind: ConnectionKind,
    /// 开始时间（Unix 秒）。
    pub started_at: i64,
}

/// 新建会话时交给 WebSocket 处理函数的句柄。
pub struct SessionHandle {
    /// 会话唯一标识。
    pub id: String,
    /// 关闭信号，与登记项共享同一个 `Notify`。
    pub close: Arc<Notify>,
}

/// Web 终端管理器，供 API 层共享。
pub struct WebTerminalManager {
    /// `webterminal.toml` 的存储位置。
    store: ConfigStore,
    /// 连接列表。
    connections: Mutex<Vec<Connection>>,
    /// 正在进行中的会话。
    sessions: Mutex<Vec<SessionEntry>>,
    /// 加载时的配置问题提示。
    warnings: Vec<String>,
}

impl WebTerminalManager {
    /// 从配置文件加载连接列表。单条记录不合法时跳过并记录提示，不阻止服务启动。
    pub fn load(store: ConfigStore) -> Result<Self, WebTerminalError> {
        let loaded = store::load(&store)?;
        loaded
            .warnings
            .iter()
            .for_each(|warning| tracing::warn!(%warning, "Web 终端配置存在问题"));
        tracing::info!(connections = loaded.connections.len(), "Web 终端配置已加载");
        Ok(Self {
            store,
            connections: Mutex::new(loaded.connections),
            sessions: Mutex::new(Vec::new()),
            warnings: loaded.warnings,
        })
    }

    /// 加载时的配置提示。
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// 返回全部连接的视图（不含敏感字段）。
    pub fn list(&self) -> Vec<ConnectionView> {
        self.lock_connections().iter().map(ConnectionView::from).collect()
    }

    /// 按 id 取出连接的完整副本，仅供建立会话时使用，不对外返回。
    pub fn get(&self, id: &str) -> Result<Connection, WebTerminalError> {
        self.lock_connections()
            .iter()
            .find(|connection| connection.id == id)
            .cloned()
            .ok_or_else(|| WebTerminalError::NotFound(id.to_string()))
    }

    /// 新增连接。
    pub fn create(&self, input: ConnectionInput) -> Result<ConnectionView, WebTerminalError> {
        let draft = ConnectionDraft::new(input)?;
        let mut connections = self.lock_connections();
        let connection = draft.into_connection(new_id(), None, now())?;
        let mut next = connections.clone();
        next.push(connection.clone());
        store::save(&self.store, &next)?;
        *connections = next;
        Ok(ConnectionView::from(&connection))
    }

    /// 修改连接。连接 id 保持不变；密码、私钥、口令留空时沿用已保存的值。
    pub fn update(&self, id: &str, input: ConnectionInput) -> Result<ConnectionView, WebTerminalError> {
        let draft = ConnectionDraft::new(input)?;
        let mut connections = self.lock_connections();
        let index = connections
            .iter()
            .position(|connection| connection.id == id)
            .ok_or_else(|| WebTerminalError::NotFound(id.to_string()))?;
        let connection = draft.into_connection(id.to_string(), Some(&connections[index]), now())?;
        let mut next = connections.clone();
        next[index] = connection.clone();
        store::save(&self.store, &next)?;
        *connections = next;
        Ok(ConnectionView::from(&connection))
    }

    /// 为联通性检查准备连接：按提交内容构造连接，但不保存。
    ///
    /// `id` 为编辑中的连接时，留空的密码、私钥、口令沿用已保存的值，与保存时的规则一致；
    /// 新增时 `id` 为 `None`，所有必填敏感字段都需要提交。
    pub fn prepare_check(&self, id: Option<&str>, input: ConnectionInput) -> Result<Connection, WebTerminalError> {
        let draft = ConnectionDraft::new(input)?;
        let connections = self.lock_connections();
        let existing = match id {
            Some(id) => Some(
                connections
                    .iter()
                    .find(|connection| connection.id == id)
                    .ok_or_else(|| WebTerminalError::NotFound(id.to_string()))?,
            ),
            None => None,
        };
        draft.into_connection(id.unwrap_or_default().to_string(), existing, now())
    }

    /// 删除连接，并关闭该连接下正在进行的会话。
    pub fn remove(&self, id: &str) -> Result<(), WebTerminalError> {
        let mut connections = self.lock_connections();
        let index = connections
            .iter()
            .position(|connection| connection.id == id)
            .ok_or_else(|| WebTerminalError::NotFound(id.to_string()))?;
        let mut next = connections.clone();
        next.remove(index);
        store::save(&self.store, &next)?;
        *connections = next;
        // 删除前先关闭该连接的会话：连接的密码与私钥已不再保存，继续保持会话没有意义。
        self.lock_sessions()
            .iter()
            .filter(|entry| entry.connection_id == id)
            .for_each(|entry| entry.close.notify_one());
        Ok(())
    }

    /// 登记一个新会话，返回会话 id 与关闭信号。
    pub fn begin_session(&self, connection: &Connection) -> SessionHandle {
        let id = new_id();
        let close = Arc::new(Notify::new());
        self.lock_sessions().push(SessionEntry {
            id: id.clone(),
            connection_id: connection.id.clone(),
            connection_name: connection.name.clone(),
            kind: connection.kind,
            started_at: now(),
            close: close.clone(),
        });
        SessionHandle { id, close }
    }

    /// 会话结束时移除登记。重复调用无副作用。
    pub fn end_session(&self, id: &str) {
        self.lock_sessions().retain(|entry| entry.id != id);
    }

    /// 返回全部正在进行的会话。
    pub fn list_sessions(&self) -> Vec<SessionView> {
        self.lock_sessions()
            .iter()
            .map(|entry| SessionView {
                id: entry.id.clone(),
                connection_id: entry.connection_id.clone(),
                connection_name: entry.connection_name.clone(),
                kind: entry.kind,
                started_at: entry.started_at,
            })
            .collect()
    }

    /// 发出关闭信号。会话真正结束由 WebSocket 处理函数完成并移除登记。
    pub fn close_session(&self, id: &str) -> Result<(), WebTerminalError> {
        self.lock_sessions()
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.close.notify_one())
            .ok_or_else(|| WebTerminalError::SessionNotFound(id.to_string()))
    }

    /// 获取连接列表的锁。锁中毒时仍取出内部数据，列表只在持锁期间整体替换，不会处于半写状态。
    fn lock_connections(&self) -> MutexGuard<'_, Vec<Connection>> {
        self.connections.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// 获取会话登记的锁，锁中毒处理同上。
    fn lock_sessions(&self) -> MutexGuard<'_, Vec<SessionEntry>> {
        self.sessions.lock().unwrap_or_else(|err| err.into_inner())
    }
}

/// 生成一个随机标识（十六进制）。使用纳秒时间戳与进程内计数器，足以区分同一服务内的对象。
fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:x}{:04x}", nanos, seq & 0xffff)
}

/// 当前 Unix 时间戳（秒）。系统时钟早于 1970 年时返回 0。
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
