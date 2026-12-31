//! 文件服务管理器：持有设置、共享目录与用户，并负责 WebDAV 服务的启停。
//!
//! 线程模型：
//! - 可变状态放在 `std::sync::Mutex` 里，只在短暂的读写中持有，不跨 `await`；
//! - 启停 WebDAV 的操作再加一把 `tokio::sync::Mutex`，串行化“停止旧服务 → 绑定新端口”，
//!   避免同一端口被快速重启时 `AddrInUse`；
//! - 所有写操作遵循“先写文件、成功后再更新内存”，文件写失败时内存与磁盘保持一致。

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::net::TcpListener;
use tokio::sync::{Mutex as AsyncMutex, oneshot};
use tokio::task::JoinHandle;

use super::dlna;
use super::dlna::ssdp::Identity;
use super::error::FileServiceError;
use super::ftp::{self, firewall, firewall::AppliedRule};
use super::model::{
    DlnaSettings, FtpSettings, Grant, Mount, User, WebDavSettings, validate_mount_name,
    validate_mount_path, validate_username,
};
use super::store;
use super::webdav;
use crate::auth::{MAX_PASSWORD_LEN, MIN_PASSWORD_LEN, hash_password};
use crate::config::ConfigStore;

/// WebDAV 服务的运行状态，供页面展示。
#[derive(Debug, Clone)]
pub struct WebDavStatus {
    /// 当前保存的设置（即使服务未运行也返回，便于页面回显）。
    pub settings: WebDavSettings,
    /// 服务是否正在监听。
    pub running: bool,
    /// 实际监听地址，未运行时为 None。
    pub addr: Option<SocketAddr>,
    /// 最近一次启动失败的原因（如端口被占用），启动成功或未启用时为 None。
    pub error: Option<String>,
}

/// FTP 服务的运行状态，供页面展示。
#[derive(Debug, Clone)]
pub struct FtpStatus {
    /// 当前保存的设置。
    pub settings: FtpSettings,
    /// 服务是否正在监听。
    pub running: bool,
    /// 实际监听地址，未运行时为 None。
    pub addr: Option<SocketAddr>,
    /// 最近一次启动失败的原因（如端口被占用），正常时为 None。
    pub error: Option<String>,
    /// 防火墙是否已由本服务放行（仅记录本次新增的规则）。
    pub firewall_open: bool,
    /// 防火墙自动放行失败的原因，未启用或成功时为 None。
    pub firewall_error: Option<String>,
}

/// DLNA 服务的运行状态，供页面展示。
#[derive(Debug, Clone)]
pub struct DlnaStatus {
    /// 当前保存的设置。
    pub settings: DlnaSettings,
    /// 服务是否正在运行（HTTP 与发现均已就绪）。
    pub running: bool,
    /// 实际 HTTP 监听地址，未运行时为 None。
    pub addr: Option<SocketAddr>,
    /// 最近一次启动失败的原因（如端口被占用），正常时为 None。
    pub error: Option<String>,
}

/// 某个用户对某个共享目录的访问权限，供 FTP 虚拟文件系统使用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountAccess {
    /// 共享目录名，即顶层目录名。
    pub name: String,
    /// 本地目录路径。
    pub path: PathBuf,
    /// 是否允许写入。
    pub writable: bool,
}

/// 管理器的只读快照，接口层据此组装响应。
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// WebDAV 状态。
    pub webdav: WebDavStatus,
    /// FTP 状态。
    pub ftp: FtpStatus,
    /// DLNA 状态。
    pub dlna: DlnaStatus,
    /// 全部共享目录，按创建顺序。
    pub mounts: Vec<Mount>,
    /// 全部用户，按创建顺序（含密码哈希，接口层不得原样返回）。
    pub users: Vec<User>,
    /// 加载配置时的提示，为空表示正常。
    pub warnings: Vec<String>,
}

/// 正在运行的 WebDAV 服务句柄。
struct RunningWebDav {
    /// 实际监听地址。
    addr: SocketAddr,
    /// 发送即表示请求优雅停止。
    stop: oneshot::Sender<()>,
    /// 服务任务句柄，停止时等待其结束以确保端口已释放。
    task: JoinHandle<()>,
}

/// 正在运行的 FTP 服务句柄。
struct RunningFtp {
    /// 实际监听地址。
    addr: SocketAddr,
    /// 发送即表示请求停止。
    stop: oneshot::Sender<()>,
    /// 服务任务句柄，停止时等待其结束。
    task: JoinHandle<()>,
}

/// 正在运行的 DLNA 服务句柄。
struct RunningDlna {
    /// 实际 HTTP 监听地址。
    addr: SocketAddr,
    /// 发送即表示请求停止。
    stop: oneshot::Sender<()>,
    /// 服务任务句柄，停止时等待其结束（任务内会先发送下线通知）。
    task: JoinHandle<()>,
}

/// 可变状态，全部由 `Mutex` 保护。
struct State {
    /// WebDAV 设置。
    webdav: WebDavSettings,
    /// FTP 设置。
    ftp: FtpSettings,
    /// 正在运行的 FTP 服务。
    ftp_running: Option<RunningFtp>,
    /// 最近一次 FTP 启动失败的原因。
    ftp_error: Option<String>,
    /// 本服务新增的防火墙规则，停止时删除。
    ftp_firewall: Vec<AppliedRule>,
    /// 最近一次防火墙放行失败的原因。
    ftp_firewall_error: Option<String>,
    /// 共享目录列表。
    mounts: Vec<Mount>,
    /// 用户列表。
    users: Vec<User>,
    /// 加载提示。
    warnings: Vec<String>,
    /// 正在运行的 WebDAV 服务，未运行时为 None。
    running: Option<RunningWebDav>,
    /// 最近一次启动失败的原因。
    error: Option<String>,
    /// DLNA 设置。
    dlna: DlnaSettings,
    /// 正在运行的 DLNA 服务。
    dlna_running: Option<RunningDlna>,
    /// 最近一次 DLNA 启动失败的原因。
    dlna_error: Option<String>,
}

/// 文件服务管理器，接口层与 WebDAV 服务共享同一个 `Arc`。
pub struct FileServiceManager {
    /// 配置文件存储，绑定到配置目录。
    store: ConfigStore,
    /// 可变状态。
    state: Mutex<State>,
    /// 串行化 WebDAV 的启停操作。
    lifecycle: AsyncMutex<()>,
}

impl FileServiceManager {
    /// 从配置目录加载全部设置。单条记录错误只产生提示，不阻止启动。
    pub fn load(store: ConfigStore) -> Result<Self, FileServiceError> {
        let (webdav, mut warnings) = store::load_webdav(&store)?;
        let (ftp, ftp_warnings) = store::load_ftp(&store)?;
        let (mounts, mount_warnings) = store::load_mounts(&store)?;
        let (users, user_warnings) = store::load_users(&store)?;
        let (mut dlna, dlna_warnings) = store::load_dlna(&store)?;
        if dlna.uuid.trim().is_empty() {
            // 首次加载：生成并保存设备 UUID，之后重启保持不变，客户端才能认出同一设备。
            dlna.uuid = new_uuid();
            store::save_dlna(&store, &dlna)?;
        }
        warnings.extend(dlna_warnings);
        warnings.extend(ftp_warnings);
        warnings.extend(mount_warnings);
        warnings.extend(user_warnings);
        warnings.iter().for_each(|warning| tracing::warn!(%warning, "文件服务配置存在问题"));
        Ok(Self {
            store,
            state: Mutex::new(State {
                webdav,
                ftp,
                ftp_running: None,
                ftp_error: None,
                ftp_firewall: Vec::new(),
                ftp_firewall_error: None,
                mounts,
                users,
                warnings,
                running: None,
                error: None,
                dlna,
                dlna_running: None,
                dlna_error: None,
            }),
            lifecycle: AsyncMutex::new(()),
        })
    }

    /// 启动时调用：若 WebDAV 已启用则开始监听。启动失败只记录在状态里，不阻止程序启动。
    pub async fn start_enabled(self: Arc<Self>) {
        let (webdav_enabled, ftp_enabled, dlna_enabled) = {
            let state = self.lock();
            (state.webdav.enabled, state.ftp.enabled, state.dlna.enabled)
        };
        tracing::info!(
            webdav = webdav_enabled,
            ftp = ftp_enabled,
            dlna = dlna_enabled,
            "文件服务配置已加载"
        );
        if webdav_enabled {
            self.start_webdav().await;
        }
        if ftp_enabled {
            let _guard = self.lifecycle.lock().await;
            self.start_ftp_locked().await;
        }
        if dlna_enabled {
            let _guard = self.lifecycle.lock().await;
            self.start_dlna_locked().await;
        }
    }

    /// 返回当前状态的快照。
    pub fn snapshot(&self) -> Snapshot {
        let state = self.lock();
        Snapshot {
            webdav: webdav_status(&state),
            ftp: ftp_status(&state),
            dlna: dlna_status(&state),
            mounts: state.mounts.clone(),
            users: state.users.clone(),
            warnings: state.warnings.clone(),
        }
    }

    /// 按名称查找共享目录，供 WebDAV 路由使用。
    pub fn find_mount_by_name(&self, name: &str) -> Option<Mount> {
        self.lock()
            .mounts
            .iter()
            .find(|mount| mount.name == name)
            .cloned()
    }

    /// 按用户名查找用户（克隆一份），供 WebDAV 认证使用。
    pub fn find_user(&self, username: &str) -> Option<User> {
        self.lock()
            .users
            .iter()
            .find(|user| user.username == username)
            .cloned()
    }

    /// 保存 WebDAV 设置并按新设置重启服务。
    ///
    /// 设置非法时直接返回错误，不改动运行中的服务。
    pub async fn set_webdav(
        self: Arc<Self>,
        settings: WebDavSettings,
    ) -> Result<WebDavStatus, FileServiceError> {
        settings.validate().map_err(FileServiceError::Invalid)?;
        let _guard = self.lifecycle.lock().await;
        store::save_webdav(&self.store, &settings)?;
        {
            // 新设置生效前清除旧的启动错误，避免关闭服务后仍显示上一次的绑定失败原因。
            let mut state = self.lock();
            state.webdav = settings.clone();
            state.error = None;
        }
        self.stop_webdav_locked().await;
        if settings.enabled {
            self.start_webdav_locked().await;
        }
        Ok(webdav_status(&self.lock()))
    }

    /// 保存 FTP 设置。设置非法时直接返回错误，不改动运行中的服务。
    ///
    /// 保存后先停止旧服务（并删除本服务添加的防火墙规则），再按新设置启动。
    pub async fn set_ftp(
        self: Arc<Self>,
        settings: FtpSettings,
    ) -> Result<FtpStatus, FileServiceError> {
        settings.validate().map_err(FileServiceError::Invalid)?;
        let _guard = self.lifecycle.lock().await;
        store::save_ftp(&self.store, &settings)?;
        {
            let mut state = self.lock();
            state.ftp = settings.clone();
            state.ftp_error = None;
        }
        self.stop_ftp_locked().await;
        if settings.enabled {
            self.start_ftp_locked().await;
        }
        Ok(ftp_status(&self.lock()))
    }

    /// 保存 DLNA 设置并按新设置重启服务。
    ///
    /// 设备 UUID 由服务端保管，请求中的值被忽略。共享目录 id 必须全部存在，重复项会被合并。
    pub async fn set_dlna(
        self: Arc<Self>,
        settings: DlnaSettings,
    ) -> Result<DlnaStatus, FileServiceError> {
        let mut settings = DlnaSettings {
            friendly_name: settings.friendly_name.trim().to_string(),
            ..settings
        };
        settings.validate().map_err(FileServiceError::Invalid)?;
        let _guard = self.lifecycle.lock().await;
        {
            let state = self.lock();
            settings.mount_ids = checked_dlna_mounts(&state.mounts, &settings.mount_ids)?;
            settings.uuid = state.dlna.uuid.clone();
        }
        store::save_dlna(&self.store, &settings)?;
        {
            let mut state = self.lock();
            state.dlna = settings.clone();
            state.dlna_error = None;
        }
        self.stop_dlna_locked().await;
        if settings.enabled {
            self.start_dlna_locked().await;
        }
        Ok(dlna_status(&self.lock()))
    }

    /// 当前 DLNA 设置的副本，供 DLNA 的 HTTP 接口读取端口、名称与 UUID。
    pub fn dlna_settings(&self) -> DlnaSettings {
        self.lock().dlna.clone()
    }

    /// DLNA 对外共享的共享目录，按共享目录的创建顺序排列。
    ///
    /// 设置里保存的 id 若已不存在（理论上删除时已清理），会被自然忽略。
    pub fn dlna_shared_mounts(&self) -> Vec<Mount> {
        let state = self.lock();
        state
            .mounts
            .iter()
            .filter(|mount| state.dlna.mount_ids.contains(&mount.id))
            .cloned()
            .collect()
    }

    /// 返回某个 FTP 用户当前可访问的共享目录（含读写权限）。
    ///
    /// 用户不存在时返回 None，已登录的 FTP 会话由此失效。
    pub fn resolve_ftp_mounts(&self, username: &str) -> Option<Vec<MountAccess>> {
        let state = self.lock();
        let user = state.users.iter().find(|user| user.username == username)?;
        Some(
            state
                .mounts
                .iter()
                .filter_map(|mount| {
                    user.grants
                        .iter()
                        .find(|grant| grant.mount_id == mount.id)
                        .map(|grant| MountAccess {
                            name: mount.name.clone(),
                            path: PathBuf::from(&mount.path),
                            writable: grant.writable,
                        })
                })
                .collect(),
        )
    }

    /// 新建共享目录。名称与路径都会校验，名称在所有共享目录中唯一。
    pub fn create_mount(&self, name: &str, path: &str) -> Result<Mount, FileServiceError> {
        let (name, path) = checked_mount_fields(name, path)?;
        let mut state = self.lock();
        ensure_unique_mount_name(&state.mounts, &name, None)?;
        let mount = Mount {
            id: new_id(),
            name,
            path,
        };
        let mut mounts = state.mounts.clone();
        mounts.push(mount.clone());
        store::save_mounts(&self.store, &mounts)?;
        state.mounts = mounts;
        Ok(mount)
    }

    /// 修改共享目录的名称与路径。
    pub fn update_mount(
        &self,
        id: &str,
        name: &str,
        path: &str,
    ) -> Result<Mount, FileServiceError> {
        let (name, path) = checked_mount_fields(name, path)?;
        let mut state = self.lock();
        ensure_unique_mount_name(&state.mounts, &name, Some(id))?;
        let mut mounts = state.mounts.clone();
        let mount = mounts
            .iter_mut()
            .find(|mount| mount.id == id)
            .ok_or_else(|| FileServiceError::NotFound(id.to_string()))?;
        mount.name = name;
        mount.path = path;
        let updated = mount.clone();
        store::save_mounts(&self.store, &mounts)?;
        state.mounts = mounts;
        Ok(updated)
    }

    /// 删除共享目录，并同时移除所有用户对它的授权（两处都成功写盘后才生效）。
    pub fn delete_mount(&self, id: &str) -> Result<(), FileServiceError> {
        let mut state = self.lock();
        if !state.mounts.iter().any(|mount| mount.id == id) {
            return Err(FileServiceError::NotFound(id.to_string()));
        }
        let mounts: Vec<Mount> = state
            .mounts
            .iter()
            .filter(|mount| mount.id != id)
            .cloned()
            .collect();
        let users: Vec<User> = state
            .users
            .iter()
            .map(|user| User {
                grants: user
                    .grants
                    .iter()
                    .filter(|grant| grant.mount_id != id)
                    .cloned()
                    .collect(),
                ..user.clone()
            })
            .collect();
        let mut dlna = state.dlna.clone();
        dlna.mount_ids.retain(|mount_id| mount_id != id);
        store::save_mounts(&self.store, &mounts)?;
        store::save_users(&self.store, &users)?;
        store::save_dlna(&self.store, &dlna)?;
        state.mounts = mounts;
        state.users = users;
        state.dlna = dlna;
        Ok(())
    }

    /// 新建文件服务用户。密码必填，哈希后保存。
    pub fn create_user(
        &self,
        username: &str,
        password: &str,
        grants: &[Grant],
    ) -> Result<User, FileServiceError> {
        validate_username(username).map_err(FileServiceError::Invalid)?;
        validate_password(password)?;
        let mut state = self.lock();
        ensure_unique_username(&state.users, username, None)?;
        let grants = checked_grants(&state.mounts, grants)?;
        let user = User {
            id: new_id(),
            username: username.to_string(),
            password_hash: hash_password(password)
                .map_err(|err| FileServiceError::Internal(err.to_string()))?,
            grants,
        };
        let mut users = state.users.clone();
        users.push(user.clone());
        store::save_users(&self.store, &users)?;
        state.users = users;
        Ok(user)
    }

    /// 修改用户。`password` 为 None 表示不修改密码；用户名与授权总是整体替换。
    pub fn update_user(
        &self,
        id: &str,
        username: &str,
        password: Option<&str>,
        grants: &[Grant],
    ) -> Result<User, FileServiceError> {
        validate_username(username).map_err(FileServiceError::Invalid)?;
        if let Some(password) = password {
            validate_password(password)?;
        }
        let mut state = self.lock();
        ensure_unique_username(&state.users, username, Some(id))?;
        let grants = checked_grants(&state.mounts, grants)?;
        let mut users = state.users.clone();
        let user = users
            .iter_mut()
            .find(|user| user.id == id)
            .ok_or_else(|| FileServiceError::NotFound(id.to_string()))?;
        if let Some(password) = password {
            user.password_hash = hash_password(password)
                .map_err(|err| FileServiceError::Internal(err.to_string()))?;
        }
        user.username = username.to_string();
        user.grants = grants;
        let updated = user.clone();
        store::save_users(&self.store, &users)?;
        state.users = users;
        Ok(updated)
    }

    /// 删除用户。
    pub fn delete_user(&self, id: &str) -> Result<(), FileServiceError> {
        let mut state = self.lock();
        if !state.users.iter().any(|user| user.id == id) {
            return Err(FileServiceError::NotFound(id.to_string()));
        }
        let users: Vec<User> = state
            .users
            .iter()
            .filter(|user| user.id != id)
            .cloned()
            .collect();
        store::save_users(&self.store, &users)?;
        state.users = users;
        Ok(())
    }

    /// 开始监听 WebDAV（调用方需持有 `lifecycle` 锁，或在启动阶段单线程调用）。
    async fn start_webdav_locked(self: &Arc<Self>) {
        let (ip, port) = {
            let state = self.lock();
            (state.webdav.listen_ip.clone(), state.webdav.port)
        };
        let bind = async {
            let ip = ip
                .trim()
                .parse::<std::net::IpAddr>()
                .map_err(|err| err.to_string())?;
            TcpListener::bind(SocketAddr::new(ip, port))
                .await
                .map_err(|err| format!("绑定 {ip}:{port} 失败: {err}"))
        };
        match bind.await {
            Ok(listener) => {
                let addr = listener.local_addr().ok();
                let (stop, stop_rx) = oneshot::channel();
                let task = tokio::spawn(webdav::serve(listener, self.clone(), stop_rx));
                let mut state = self.lock();
                state.error = None;
                if let Some(addr) = addr {
                    state.running = Some(RunningWebDav { addr, stop, task });
                }
                tracing::info!(addr = ?addr, "WebDAV 服务已启动");
            }
            Err(message) => {
                tracing::error!(error = %message, "WebDAV 服务启动失败");
                self.lock().error = Some(message);
            }
        }
    }

    /// 启动 WebDAV，自行获取 `lifecycle` 锁。
    async fn start_webdav(self: &Arc<Self>) {
        let _guard = self.lifecycle.lock().await;
        self.start_webdav_locked().await;
    }

    /// 启动 FTP：绑定端口、按需放行防火墙、启动服务任务。调用方需持有 `lifecycle` 锁。
    ///
    /// 绑定失败记录在 `ftp_error` 中；防火墙失败只记录原因，服务仍然启动，
    /// 因为管理员可能已经在外部手动放行。
    async fn start_ftp_locked(self: &Arc<Self>) {
        let settings = self.lock().ftp.clone();
        let addr = SocketAddr::new(settings.listen_ip(), settings.port);
        let listener = match TcpListener::bind(addr).await {
            Ok(listener) => listener,
            Err(err) => {
                let message = format!("绑定 {addr} 失败: {err}");
                tracing::error!(error = %message, "FTP 服务启动失败");
                self.lock().ftp_error = Some(message);
                return;
            }
        };
        let bound = listener.local_addr().unwrap_or(addr);

        if settings.firewall_auto_open {
            let plan = firewall::Plan {
                ip_version: settings.ip_version.clone(),
                port: settings.port,
                passive_start: settings.passive_start,
                passive_end: settings.passive_end,
            };
            let result = tokio::task::spawn_blocking(move || firewall::open(&plan))
                .await
                .unwrap_or_else(|err| Err(format!("防火墙放行任务异常: {err}")));
            let mut state = self.lock();
            match result {
                Ok(rules) => {
                    state.ftp_firewall = rules;
                    state.ftp_firewall_error = None;
                }
                Err(message) => {
                    tracing::warn!(error = %message, "FTP 防火墙自动放行失败");
                    state.ftp_firewall_error = Some(message);
                }
            }
        }

        let (stop, stop_rx) = oneshot::channel();
        let task = tokio::spawn(ftp::serve(listener, self.clone(), settings, stop_rx));
        let mut state = self.lock();
        state.ftp_error = None;
        state.ftp_running = Some(RunningFtp {
            addr: bound,
            stop,
            task,
        });
        tracing::info!(addr = %bound, "FTP 服务已启动");
    }

    /// 停止 FTP、等待其结束并删除本服务新增的防火墙规则。调用方需持有 `lifecycle` 锁。
    async fn stop_ftp_locked(&self) {
        let running = self.lock().ftp_running.take();
        if let Some(running) = running {
            let _ = running.stop.send(());
            if let Err(err) = running.task.await {
                tracing::error!(error = %err, "FTP 服务任务异常结束");
            }
            tracing::info!("FTP 服务已停止");
        }
        let rules = std::mem::take(&mut self.lock().ftp_firewall);
        if !rules.is_empty() {
            let _ = tokio::task::spawn_blocking(move || firewall::close(&rules)).await;
        }
        self.lock().ftp_firewall_error = None;
    }

    /// 启动 DLNA：绑定 HTTP 端口与 SSDP 组播端口，成功后启动服务任务。调用方需持有 `lifecycle` 锁。
    ///
    /// 两个端口任一绑定失败都不会启动，错误记录在 `dlna_error` 中，并释放已绑定的套接字。
    async fn start_dlna_locked(self: &Arc<Self>) {
        let settings = self.lock().dlna.clone();
        let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, settings.port));
        let listener = match TcpListener::bind(addr).await {
            Ok(listener) => listener,
            Err(err) => {
                let message = format!("绑定 {addr} 失败: {err}");
                tracing::error!(error = %message, "DLNA 服务启动失败");
                self.lock().dlna_error = Some(message);
                return;
            }
        };
        let socket = match dlna::ssdp::bind() {
            Ok(socket) => socket,
            Err(err) => {
                let message = format!("SSDP 发现端口 1900 绑定失败（DLNA 无法被发现）: {err}");
                tracing::error!(error = %message, "DLNA 服务启动失败");
                self.lock().dlna_error = Some(message);
                return;
            }
        };
        let bound = listener.local_addr().unwrap_or(addr);
        let identity = Identity {
            uuid: settings.uuid,
            port: settings.port,
        };
        let (stop, stop_rx) = oneshot::channel();
        let task = tokio::spawn(dlna::serve(
            listener,
            socket,
            self.clone(),
            identity,
            stop_rx,
        ));
        let mut state = self.lock();
        state.dlna_error = None;
        state.dlna_running = Some(RunningDlna {
            addr: bound,
            stop,
            task,
        });
        tracing::info!(addr = %bound, "DLNA 服务已启动");
    }

    /// 停止 DLNA 并等待其结束（结束前会发送下线通知）。调用方需持有 `lifecycle` 锁。
    async fn stop_dlna_locked(&self) {
        let running = self.lock().dlna_running.take();
        if let Some(running) = running {
            let _ = running.stop.send(());
            if let Err(err) = running.task.await {
                tracing::error!(error = %err, "DLNA 服务任务异常结束");
            }
            tracing::info!("DLNA 服务已停止");
        }
    }

    /// 停止 WebDAV 并等待其结束，确保端口已释放。调用方需持有 `lifecycle` 锁。
    async fn stop_webdav_locked(&self) {
        let running = self.lock().running.take();
        if let Some(running) = running {
            let _ = running.stop.send(());
            if let Err(err) = running.task.await {
                tracing::error!(error = %err, "WebDAV 服务任务异常结束");
            }
            tracing::info!("WebDAV 服务已停止");
        }
    }

    /// 获取状态锁。中毒时取回内部数据继续，保证服务不会因一次 panic 整体失效。
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// 从状态生成 FTP 状态视图。
fn ftp_status(state: &State) -> FtpStatus {
    FtpStatus {
        settings: state.ftp.clone(),
        running: state.ftp_running.is_some(),
        addr: state.ftp_running.as_ref().map(|running| running.addr),
        error: state.ftp_error.clone(),
        firewall_open: !state.ftp_firewall.is_empty(),
        firewall_error: state.ftp_firewall_error.clone(),
    }
}

/// 从状态生成 DLNA 状态视图。
fn dlna_status(state: &State) -> DlnaStatus {
    DlnaStatus {
        settings: state.dlna.clone(),
        running: state.dlna_running.is_some(),
        addr: state.dlna_running.as_ref().map(|running| running.addr),
        error: state.dlna_error.clone(),
    }
}

/// 从状态生成 WebDAV 状态视图。
fn webdav_status(state: &State) -> WebDavStatus {
    WebDavStatus {
        settings: state.webdav.clone(),
        running: state.running.is_some(),
        addr: state.running.as_ref().map(|running| running.addr),
        error: state.error.clone(),
    }
}

/// 校验并规范化共享目录的名称与路径。
fn checked_mount_fields(name: &str, path: &str) -> Result<(String, String), FileServiceError> {
    let name = name.trim();
    let path = path.trim();
    validate_mount_name(name).map_err(FileServiceError::Invalid)?;
    validate_mount_path(path).map_err(FileServiceError::Invalid)?;
    Ok((name.to_string(), path.to_string()))
}

/// 共享目录名必须唯一；`except_id` 用于修改时排除自身。
fn ensure_unique_mount_name(
    mounts: &[Mount],
    name: &str,
    except_id: Option<&str>,
) -> Result<(), FileServiceError> {
    let taken = mounts
        .iter()
        .any(|mount| mount.name == name && Some(mount.id.as_str()) != except_id);
    if taken {
        return Err(FileServiceError::Invalid(format!(
            "共享目录名已存在: {name}"
        )));
    }
    Ok(())
}

/// 用户名必须唯一；`except_id` 用于修改时排除自身。
fn ensure_unique_username(
    users: &[User],
    username: &str,
    except_id: Option<&str>,
) -> Result<(), FileServiceError> {
    let taken = users
        .iter()
        .any(|user| user.username == username && Some(user.id.as_str()) != except_id);
    if taken {
        return Err(FileServiceError::Invalid(format!(
            "用户名已存在: {username}"
        )));
    }
    Ok(())
}

/// 校验授权列表：每个授权指向的共享目录必须存在；同一目录只保留第一条，避免重复。
fn checked_grants(mounts: &[Mount], grants: &[Grant]) -> Result<Vec<Grant>, FileServiceError> {
    let mut result: Vec<Grant> = Vec::with_capacity(grants.len());
    for grant in grants {
        if !mounts.iter().any(|mount| mount.id == grant.mount_id) {
            return Err(FileServiceError::Invalid(format!(
                "共享目录不存在: {}",
                grant.mount_id
            )));
        }
        if result.iter().all(|kept| kept.mount_id != grant.mount_id) {
            result.push(grant.clone());
        }
    }
    Ok(result)
}

/// 校验密码长度，与 WebStudio 管理员密码的规则保持一致。
fn validate_password(password: &str) -> Result<(), FileServiceError> {
    let len = password.chars().count();
    if password.trim().is_empty() || !(MIN_PASSWORD_LEN..=MAX_PASSWORD_LEN).contains(&len) {
        return Err(FileServiceError::Invalid(format!(
            "密码需为 {MIN_PASSWORD_LEN}-{MAX_PASSWORD_LEN} 位，且不能全是空白"
        )));
    }
    Ok(())
}

/// 校验 DLNA 共享目录列表：去除空白与重复，每个 id 都必须是已存在的共享目录。
fn checked_dlna_mounts(mounts: &[Mount], ids: &[String]) -> Result<Vec<String>, FileServiceError> {
    let mut result: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids.iter().map(|id| id.trim()).filter(|id| !id.is_empty()) {
        if !mounts.iter().any(|mount| mount.id == id) {
            return Err(FileServiceError::Invalid(format!("共享目录不存在: {id}")));
        }
        if result.iter().all(|kept| kept != id) {
            result.push(id.to_string());
        }
    }
    Ok(result)
}

/// 生成 DLNA 设备 UUID（版本 4 格式），由 128 位随机数构成。
fn new_uuid() -> String {
    let hex = crate::auth::random_hex(2);
    format!(
        "{}-{}-4{}-8{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

/// 生成记录 id：纳秒时间与进程内递增计数拼接，只需在本地配置内唯一。
fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    use crate::auth::verify_password;

    /// 临时目录：测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("webstudio-fs-manager-{tag}-{}", std::process::id()));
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

    fn manager(dir: &TempDir) -> FileServiceManager {
        FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).expect("加载文件服务配置")
    }

    #[test]
    fn 共享目录名必须唯一且路径存在() {
        let dir = TempDir::new("mount-unique");
        let data = dir.0.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let manager = manager(&dir);
        manager
            .create_mount("media", data.to_str().unwrap())
            .expect("首次创建");
        let dup = manager.create_mount("media", data.to_str().unwrap());
        assert!(
            matches!(dup, Err(FileServiceError::Invalid(_))),
            "重名应被拒绝"
        );
        let missing = manager.create_mount("other", dir.0.join("nope").to_str().unwrap());
        assert!(
            matches!(missing, Err(FileServiceError::Invalid(_))),
            "不存在的目录应被拒绝"
        );
        let relative = manager.create_mount("rel", "data");
        assert!(
            matches!(relative, Err(FileServiceError::Invalid(_))),
            "相对路径应被拒绝"
        );
        let bad_name = manager.create_mount("../etc", data.to_str().unwrap());
        assert!(
            matches!(bad_name, Err(FileServiceError::Invalid(_))),
            "非法目录名应被拒绝"
        );
    }

    #[test]
    fn 删除共享目录会移除用户的对应授权() {
        let dir = TempDir::new("cascade");
        let data = dir.0.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let manager = manager(&dir);
        let mount = manager
            .create_mount("media", data.to_str().unwrap())
            .unwrap();
        let user = manager
            .create_user(
                "alice",
                "secret123",
                &[Grant {
                    mount_id: mount.id.clone(),
                    writable: true,
                }],
            )
            .unwrap();
        assert_eq!(user.grants.len(), 1);

        manager.delete_mount(&mount.id).expect("删除共享目录");
        let snapshot = manager.snapshot();
        assert!(snapshot.mounts.is_empty());
        assert!(
            snapshot.users[0].grants.is_empty(),
            "授权应随共享目录一起移除"
        );
    }

    #[test]
    fn 授权指向不存在的目录时拒绝创建用户() {
        let dir = TempDir::new("bad-grant");
        let manager = manager(&dir);
        let result = manager.create_user(
            "alice",
            "secret123",
            &[Grant {
                mount_id: "missing".to_string(),
                writable: false,
            }],
        );
        assert!(matches!(result, Err(FileServiceError::Invalid(_))));
    }

    #[test]
    fn 用户密码以哈希保存且修改时可留空() {
        let dir = TempDir::new("password");
        let manager = manager(&dir);
        let user = manager.create_user("alice", "secret123", &[]).unwrap();
        assert!(
            user.password_hash.starts_with("$argon2id$"),
            "应保存 argon2id 哈希"
        );
        assert!(verify_password("secret123", &user.password_hash).unwrap());

        let updated = manager.update_user(&user.id, "alice", None, &[]).unwrap();
        assert_eq!(
            updated.password_hash, user.password_hash,
            "留空时不应修改密码"
        );

        let renamed = manager
            .update_user(&user.id, "alice2", Some("another456"), &[])
            .unwrap();
        assert!(verify_password("another456", &renamed.password_hash).unwrap());
    }

    #[test]
    fn 用户名重复和弱密码被拒绝() {
        let dir = TempDir::new("user-check");
        let manager = manager(&dir);
        manager.create_user("alice", "secret123", &[]).unwrap();
        assert!(matches!(
            manager.create_user("alice", "secret123", &[]),
            Err(FileServiceError::Invalid(_))
        ));
        assert!(matches!(
            manager.create_user("bob", "123", &[]),
            Err(FileServiceError::Invalid(_))
        ));
    }

    #[test]
    fn 配置写入磁盘后重新加载可以读回() {
        let dir = TempDir::new("reload");
        let data = dir.0.join("data");
        std::fs::create_dir_all(&data).unwrap();
        {
            let manager = manager(&dir);
            let mount = manager
                .create_mount("media", data.to_str().unwrap())
                .unwrap();
            manager
                .create_user(
                    "alice",
                    "secret123",
                    &[Grant {
                        mount_id: mount.id,
                        writable: true,
                    }],
                )
                .unwrap();
        }
        let reloaded = manager(&dir).snapshot();
        assert_eq!(reloaded.mounts.len(), 1);
        assert_eq!(reloaded.users.len(), 1);
        assert!(reloaded.users[0].grants[0].writable);
        assert!(!reloaded.webdav.settings.enabled, "WebDAV 缺省应关闭");
    }
}

#[cfg(test)]
mod dlna_tests {
    use super::*;

    use std::path::PathBuf;

    /// 临时目录：测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("webstudio-fs-dlna-{tag}-{}", std::process::id()));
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

    fn settings(mount_ids: Vec<String>) -> DlnaSettings {
        DlnaSettings {
            enabled: false,
            port: 8200,
            friendly_name: "客厅".to_string(),
            uuid: String::new(),
            mount_ids,
        }
    }

    #[tokio::test]
    async fn 首次加载生成_uuid_且重启后保持不变() {
        let dir = TempDir::new("uuid");
        let store = || ConfigStore::new(dir.0.join("config"));
        let first = FileServiceManager::load(store())
            .unwrap()
            .dlna_settings()
            .uuid;
        assert_eq!(first.len(), 36, "UUID 应为 8-4-4-4-12 格式");
        let second = FileServiceManager::load(store())
            .unwrap()
            .dlna_settings()
            .uuid;
        assert_eq!(first, second);
    }

    #[tokio::test]
    async fn 保存设置时忽略请求中的_uuid_并合并重复共享目录() {
        let dir = TempDir::new("save");
        let data = dir.0.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let manager =
            Arc::new(FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).unwrap());
        let mount = manager
            .create_mount("media", data.to_str().unwrap())
            .unwrap();
        let uuid = manager.dlna_settings().uuid;

        let mut request = settings(vec![mount.id.clone(), mount.id.clone(), " ".to_string()]);
        request.uuid = "forged".to_string();
        let status = manager.clone().set_dlna(request).await.unwrap();
        assert_eq!(status.settings.uuid, uuid);
        assert_eq!(status.settings.mount_ids, vec![mount.id.clone()]);
        assert_eq!(manager.dlna_shared_mounts().len(), 1);
    }

    #[tokio::test]
    async fn 非法端口名称与未知共享目录被拒绝() {
        let dir = TempDir::new("invalid");
        let manager =
            Arc::new(FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).unwrap());
        let low_port = DlnaSettings {
            port: 80,
            ..settings(Vec::new())
        };
        assert!(matches!(
            manager.clone().set_dlna(low_port).await,
            Err(FileServiceError::Invalid(_))
        ));
        let blank_name = DlnaSettings {
            friendly_name: "   ".to_string(),
            ..settings(Vec::new())
        };
        assert!(matches!(
            manager.clone().set_dlna(blank_name).await,
            Err(FileServiceError::Invalid(_))
        ));
        let unknown = settings(vec!["missing".to_string()]);
        assert!(matches!(
            manager.clone().set_dlna(unknown).await,
            Err(FileServiceError::Invalid(_))
        ));
        assert!(!manager.snapshot().dlna.running, "校验失败不应启动服务");
    }

    #[tokio::test]
    async fn 删除共享目录会同时移除_dlna_共享() {
        let dir = TempDir::new("cascade");
        let data = dir.0.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let manager =
            Arc::new(FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).unwrap());
        let mount = manager
            .create_mount("media", data.to_str().unwrap())
            .unwrap();
        manager
            .clone()
            .set_dlna(settings(vec![mount.id.clone()]))
            .await
            .unwrap();
        assert_eq!(manager.dlna_shared_mounts().len(), 1);

        manager.delete_mount(&mount.id).unwrap();
        assert!(manager.dlna_settings().mount_ids.is_empty());
        let reloaded = FileServiceManager::load(ConfigStore::new(dir.0.join("config"))).unwrap();
        assert!(
            reloaded.dlna_settings().mount_ids.is_empty(),
            "删除应写入磁盘"
        );
    }
}
