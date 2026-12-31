//! 端口转发管理器：规则与设置的增删改查、启停控制、运行状态汇总。
//!
//! 管理器是唯一持有运行期状态（监听句柄、统计、规则列表）的对象。
//! 接口层只通过本模块的公开方法操作，不直接接触 tcp / udp，也不接触配置文件格式。
//!
//! 同步约定：所有公开方法都是同步的，内部使用 std 互斥锁，临界区内只做内存操作与文件写入，
//! 不跨越 await。接口层应放到 `spawn_blocking` 中调用，避免阻塞异步运行时。

use std::io;
use std::path::{Path, PathBuf};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;

use super::error::PortForwardError;
use crate::netutil::ip_filter::IpFilter;
use super::limit::{GlobalLimits, RateLimiter};
use super::model::{self, Plan, RuleRecord, RuleSpec, Settings};
use super::runtime::RuleContext;
use super::access_file;
use super::stats::{AccessLog, RuleStats};
use super::stats_file::{self, Totals};
use super::{store, tcp, udp};
use crate::config::ConfigStore;

/// 规则的运行状态，用于列表展示。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    /// 正在监听。
    Running,
    /// 未运行：规则被停用，或全局开关关闭。
    Stopped,
    /// 应当运行但启动失败，原因见 `RuleView::error`。
    Error,
}

/// 规则视图：配置加运行状态与统计，接口返回给前端的结构。
#[derive(Debug, Clone, Serialize)]
pub struct RuleView {
    /// 规则配置，字段与 id 平铺在同一层。
    #[serde(flatten)]
    pub record: RuleRecord,
    /// 运行状态。
    pub status: RunStatus,
    /// 启动失败时的错误信息，运行正常时为 None。
    pub error: Option<String>,
    /// 当前监听 socket 数量。
    pub listeners: usize,
    /// 上行累计字节数。
    pub upload_bytes: u64,
    /// 下行累计字节数。
    pub download_bytes: u64,
    /// 当前活跃 TCP 连接数。
    pub tcp_connections: usize,
    /// 当前活跃 UDP 会话数。
    pub udp_sessions: usize,
}

/// 运行中的规则句柄。
struct Running {
    /// 停止信号发送端。发送 true 即通知所有任务退出。
    stop: watch::Sender<bool>,
    /// 已创建的监听 socket 数量，用于全局监听数量统计。
    listeners: usize,
}

/// 管理器内部保存的一条规则。
struct Entry {
    /// 持久化的规则内容。
    record: RuleRecord,
    /// 运行统计。跨重启保留累计流量，因此独立于 `running` 存放。
    stats: Arc<RuleStats>,
    /// 运行句柄；None 表示当前没有监听。
    running: Option<Running>,
    /// 最近一次启动失败的原因。
    error: Option<String>,
    /// 最近一次写入磁盘的累计流量。与当前值不同才需要再次写盘，避免频繁写文件。
    saved: Totals,
}

impl Entry {
    /// 为一条规则创建条目，初始状态为未运行、累计流量为 0。
    ///
    /// 同时绑定访问日志文件并读回最近的记录；文件不存在时日志为空。
    fn new(record: RuleRecord, log_dir: &Path) -> Self {
        let stats = RuleStats::default();
        let max = record.spec.access_log_max as usize;
        stats.attach_logs(access_file::access_path(log_dir, &record.id), max);
        Self {
            record,
            stats: Arc::new(stats),
            running: None,
            error: None,
            saved: Totals::default(),
        }
    }

    /// 创建条目并恢复磁盘上保存的累计流量；文件不存在或无法识别时从 0 开始。
    fn with_saved_totals(record: RuleRecord, log_dir: &Path) -> Self {
        let mut entry = Self::new(record, log_dir);
        if let Some(path) = stats_file::stats_path(log_dir, &entry.record.id) {
            let totals = stats_file::load(&path);
            entry.stats.restore(totals);
            entry.saved = totals;
        }
        entry
    }

    /// 生成展示用的视图。
    fn view(&self) -> RuleView {
        let (status, listeners) = match &self.running {
            Some(running) => (RunStatus::Running, running.listeners),
            None if self.error.is_some() => (RunStatus::Error, 0),
            None => (RunStatus::Stopped, 0),
        };
        RuleView {
            record: self.record.clone(),
            status,
            error: self.error.clone(),
            listeners,
            upload_bytes: self.stats.upload_total(),
            download_bytes: self.stats.download_total(),
            tcp_connections: self.stats.tcp_connections.load(Ordering::Relaxed),
            udp_sessions: self.stats.udp_sessions.load(Ordering::Relaxed),
        }
    }
}

/// 管理器的可变状态，全部由一把互斥锁保护。
struct Inner {
    /// 所有规则，按创建顺序排列。
    entries: Vec<Entry>,
    /// 加载配置时发现的问题（无法解析的规则、设置段错误），供界面提示；服务运行期间不变。
    warnings: Vec<String>,
}

/// 端口转发管理器。整个服务只创建一个实例，由应用状态持有。
pub struct PortForwardManager {
    /// 配置文件存储，仅用于读写 `portforward.toml`。
    store: ConfigStore,
    /// 全局限制状态与设置快照，与运行中的连接共享。
    limits: Arc<GlobalLimits>,
    /// 规则与运行句柄。
    inner: Mutex<Inner>,
    /// 日志根目录，规则统计位于其下的 `portforward/` 子目录。
    log_dir: PathBuf,
}

impl PortForwardManager {
    /// 从配置目录加载设置与规则。
    ///
    /// 首次加载（文件不存在）时会把默认配置写入文件，便于用户直接查看与修改。
    /// 此时只加载配置，不启动任何监听；启动请调用 [`PortForwardManager::start_enabled`]。
    ///
    /// 配置问题不阻止启动：无法解析的规则与设置段错误会记入 [`PortForwardManager::warnings`]，
    /// 原始内容保留在文件中；`portforward.toml` 本身不是合法 TOML 时仍然整体失败。
    pub fn load(store: ConfigStore, log_dir: PathBuf) -> Result<Self, PortForwardError> {
        let loaded_settings = store::load_settings(&store)?;
        let loaded_rules = store::load_rules(&store)?;
        let mut warnings = loaded_settings.warnings;
        warnings.extend(loaded_rules.warnings);
        warnings.iter().for_each(|warning| tracing::warn!(%warning, "端口转发配置存在问题"));
        let manager = Self {
            store,
            limits: Arc::new(GlobalLimits::new(loaded_settings.settings)),
            inner: Mutex::new(Inner {
                entries: loaded_rules
                    .valid
                    .into_iter()
                    .map(|record| Entry::with_saved_totals(record, &log_dir))
                    .collect(),
                warnings,
            }),
            log_dir,
        };
        if !manager.store.path_of(crate::config::ConfigModule::PortForward).exists() {
            let inner = manager.lock();
            manager.persist(&inner)?;
        }
        Ok(manager)
    }

    /// 按配置启动所有应当运行的规则。
    ///
    /// 单条规则启动失败只记录在该规则的错误信息里，不影响其他规则，也不影响服务启动。
    pub fn start_enabled(&self) {
        let mut inner = self.lock();
        for index in 0..inner.entries.len() {
            self.apply(&mut inner, index);
        }
        // 启动汇总：全局开关关闭时规则一律不监听，日志需要说明原因，避免看起来像"规则丢失"。
        let total = inner.entries.len();
        let configured = inner.entries.iter().filter(|entry| entry.record.spec.enabled).count();
        let running = inner.entries.iter().filter(|entry| entry.running.is_some()).count();
        if self.limits.settings().enabled {
            tracing::info!(rules = total, enabled = configured, running, "端口转发配置已加载");
        } else {
            tracing::info!(rules = total, enabled = configured, "端口转发全局开关未开启，所有规则保持停止");
        }
    }

    /// 返回当前全局设置的快照。
    pub fn settings(&self) -> Settings {
        self.limits.settings()
    }

    /// 保存全局设置并持久化。
    ///
    /// 全局开关发生变化时，所有规则按新状态重新对齐；其他限制项对新连接立即生效，不需要重启。
    pub fn update_settings(&self, settings: Settings) -> Result<Settings, PortForwardError> {
        settings.validate().map_err(PortForwardError::Invalid)?;
        let mut inner = self.lock();
        let previous_enabled = self.limits.settings().enabled;
        self.limits.set_settings(settings.clone());
        if previous_enabled != settings.enabled {
            for index in 0..inner.entries.len() {
                self.apply(&mut inner, index);
            }
        }
        self.persist(&inner)?;
        Ok(settings)
    }

    /// 返回全部规则的视图，顺序与创建顺序一致。
    pub fn list(&self) -> Vec<RuleView> {
        let inner = self.lock();
        inner.entries.iter().map(Entry::view).collect()
    }

    /// 返回加载配置时发现的问题，供界面提示用户修正 `portforward.toml`（修正后需重启服务）。
    pub fn warnings(&self) -> Vec<String> {
        self.lock().warnings.clone()
    }

    /// 新增规则。校验失败或启动失败（如端口被占用）时直接返回错误且不保存，
    /// 保证配置文件里的规则状态与实际运行状态一致，服务重启后不会出现偏差。
    pub fn create(&self, spec: RuleSpec) -> Result<RuleView, PortForwardError> {
        let settings = self.limits.settings();
        model::plan(&spec, &settings).map_err(PortForwardError::Invalid)?;

        let mut inner = self.lock();
        // 先以“停用”状态占位，真正的配置在启动成功后才写入；失败时占位条目随之移除。
        let mut placeholder = spec.clone();
        placeholder.enabled = false;
        inner.entries.push(Entry::new(
            RuleRecord {
                id: new_id(),
                spec: placeholder,
            },
            &self.log_dir,
        ));
        let index = inner.entries.len() - 1;
        if let Err(err) = self.apply_then_persist(&mut inner, index, spec) {
            inner.entries.pop();
            return Err(err);
        }
        Ok(inner.entries[index].view())
    }

    /// 修改规则内容。规则会先按新配置启动，成功后才保存；启动失败时恢复修改前的配置与运行状态，并返回错误。
    pub fn update(&self, id: &str, spec: RuleSpec) -> Result<RuleView, PortForwardError> {
        let settings = self.limits.settings();
        model::plan(&spec, &settings).map_err(PortForwardError::Invalid)?;

        let mut inner = self.lock();
        let index = find(&inner, id)?;
        self.apply_then_persist(&mut inner, index, spec)?;
        Ok(inner.entries[index].view())
    }

    /// 删除规则：先停止监听，再从列表中移除并持久化，同时删除其统计文件。
    pub fn remove(&self, id: &str) -> Result<(), PortForwardError> {
        let mut inner = self.lock();
        let index = find(&inner, id)?;
        stop_entry(&mut inner.entries[index]);
        let removed = inner.entries.remove(index);
        self.persist(&inner)?;
        if let Some(path) = stats_file::stats_path(&self.log_dir, &removed.record.id) {
            stats_file::remove(&path);
        }
        if let Some(path) = access_file::access_path(&self.log_dir, &removed.record.id) {
            access_file::remove(&path);
        }
        Ok(())
    }

    /// 把各规则的累计流量写入磁盘，只写自上次写盘后有变化的规则。
    ///
    /// 由服务定时调用（约每 10 秒）以及关闭前调用一次，因此异常退出时最多丢失最近一个周期的流量。
    /// 写入失败只记录警告，下次调用会重试。
    pub fn flush_stats(&self) {
        let mut inner = self.lock();
        for entry in inner.entries.iter_mut() {
            let current = entry.stats.totals();
            if current == entry.saved {
                continue;
            }
            let Some(path) = stats_file::stats_path(&self.log_dir, &entry.record.id) else {
                continue;
            };
            match stats_file::save(&path, &current) {
                Ok(()) => entry.saved = current,
                Err(err) => tracing::warn!(file = %path.display(), error = %err, "保存端口转发统计失败"),
            }
        }
    }

    /// 启用或停用规则。先执行（启动或停止监听），成功后才持久化启用状态；
    /// 启动失败时规则保持原状态（仍为停用），并返回错误说明。
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<RuleView, PortForwardError> {
        let mut inner = self.lock();
        let index = find(&inner, id)?;
        let mut candidate = inner.entries[index].record.spec.clone();
        candidate.enabled = enabled;
        self.apply_then_persist(&mut inner, index, candidate)?;
        Ok(inner.entries[index].view())
    }

    /// 返回某条规则的访问日志，最新的在前。
    pub fn logs(&self, id: &str) -> Result<Vec<AccessLog>, PortForwardError> {
        let inner = self.lock();
        let index = find(&inner, id)?;
        Ok(inner.entries[index].stats.logs())
    }

    /// 获取内部锁。中毒时取回内部值继续使用，因为数据结构在每个临界区结束时都保持一致。
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// “先执行、后改配置”的统一流程。
    ///
    /// 把第 `index` 条规则的配置替换为 `candidate`，并按新配置对齐运行状态；
    /// 启动失败或保存失败时，恢复替换前的配置并按旧配置重新对齐运行状态，然后返回错误。
    /// 因此配置文件只会记录已经成功执行的状态。
    fn apply_then_persist(&self, inner: &mut Inner, index: usize, candidate: RuleSpec) -> Result<(), PortForwardError> {
        let previous = std::mem::replace(&mut inner.entries[index].record.spec, candidate);
        if let Err(message) = self.try_apply(inner, index) {
            inner.entries[index].record.spec = previous;
            self.apply(inner, index);
            return Err(PortForwardError::Invalid(format!("启动失败，配置未保存: {message}")));
        }
        if let Err(err) = self.persist(inner) {
            inner.entries[index].record.spec = previous;
            self.apply(inner, index);
            return Err(err);
        }
        Ok(())
    }

    /// 把第 `index` 条规则的运行状态对齐到期望状态，失败只记录在规则的错误信息中。
    /// 用于服务启动、全局开关切换与回滚等不需要向用户返回错误的场景。
    fn apply(&self, inner: &mut Inner, index: usize) {
        let _ = self.try_apply(inner, index);
    }

    /// 把第 `index` 条规则的运行状态对齐到期望状态，并返回结果。
    ///
    /// 期望状态 = 全局开关开启且规则启用。先停止已有监听（配置可能已变化），再按需启动。
    /// 启动失败时错误信息同时写入规则视图，并以 `Err` 返回给调用方。
    fn try_apply(&self, inner: &mut Inner, index: usize) -> Result<(), String> {
        // 记录停止前是否在运行：若是，本次重新绑定可能要等旧监听任务释放端口。
        let was_running = inner.entries[index].running.is_some();
        stop_entry(&mut inner.entries[index]);
        let settings = self.limits.settings();
        if !(settings.enabled && inner.entries[index].record.spec.enabled) {
            inner.entries[index].error = None;
            return Ok(());
        }

        // 其他规则已占用的监听数量，用于全局上限检查。
        let used: usize = inner
            .entries
            .iter()
            .filter_map(|entry| entry.running.as_ref())
            .map(|running| running.listeners)
            .sum();
        let entry = &mut inner.entries[index];
        match start_listeners(&entry.record, &entry.stats, &self.limits, &settings, used, was_running) {
            Ok(running) => {
                tracing::info!(
                    rule = %entry.record.id,
                    name = %entry.record.spec.name,
                    listeners = running.listeners,
                    "端口转发规则已启动"
                );
                entry.running = Some(running);
                entry.error = None;
                Ok(())
            }
            Err(message) => {
                tracing::warn!(rule = %entry.record.id, error = %message, "端口转发规则启动失败");
                entry.error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// 把全部设置与规则写回配置文件。
    fn persist(&self, inner: &Inner) -> Result<(), PortForwardError> {
        store::save_settings(&self.store, &self.limits.settings())?;
        let records: Vec<RuleRecord> = inner.entries.iter().map(|entry| entry.record.clone()).collect();
        store::save_rules(&self.store, &records)
    }
}

/// 停止一条规则的全部监听与连接。停止信号发出后，任务会在下一个 await 点退出。
fn stop_entry(entry: &mut Entry) {
    if let Some(running) = entry.running.take() {
        // 没有接收端时发送会失败，说明任务已经全部结束，忽略即可。
        let _ = running.stop.send(true);
    }
}

/// 按 id 查找规则的下标，找不到时返回 NotFound。
fn find(inner: &Inner, id: &str) -> Result<usize, PortForwardError> {
    inner
        .entries
        .iter()
        .position(|entry| entry.record.id == id)
        .ok_or_else(|| PortForwardError::NotFound(id.to_string()))
}

/// 生成规则 id：当前纳秒时间与进程内递增计数的十六进制拼接。
///
/// 只需在本地配置内唯一，不需要密码学随机性，因此不依赖授权模块。
fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// 重新绑定遇到地址占用时的最大重试次数与间隔。
///
/// 规则刚被停止时，旧监听任务要在下一次调度时才会真正关闭 socket，立即重绑会报 `AddrInUse`。
/// 总等待约 2 秒，足以覆盖正常调度延迟，又不会让一个真正被占用的端口拖住请求太久。
const REBIND_ATTEMPTS: u32 = 40;
/// 两次重绑之间的等待间隔。
const REBIND_INTERVAL: Duration = Duration::from_millis(50);

/// 绑定 socket，`retry` 为真时对 `AddrInUse` 进行有限次重试。
///
/// 重试使用阻塞睡眠，因此只能在阻塞线程（接口层的 `spawn_blocking`）中调用。
fn bind_with_retry<T>(addr: SocketAddr, bind: impl Fn(SocketAddr) -> io::Result<T>, retry: bool) -> io::Result<T> {
    let mut attempt = 0;
    loop {
        match bind(addr) {
            Ok(value) => return Ok(value),
            Err(err) if retry && err.kind() == io::ErrorKind::AddrInUse && attempt < REBIND_ATTEMPTS => {
                attempt += 1;
                std::thread::sleep(REBIND_INTERVAL);
            }
            Err(err) => return Err(err),
        }
    }
}

/// 为一条规则绑定全部监听 socket 并启动对应任务。
///
/// 先绑定全部 socket，任一绑定失败则整体放弃（已绑定的 socket 随作用域结束而关闭），
/// 避免规则只启动了一部分而处于半工作状态。全部绑定成功后才派生任务。
/// `rebinding` 表示该规则刚被停止过，绑定时允许等待旧端口释放。
fn start_listeners(
    record: &RuleRecord,
    stats: &Arc<RuleStats>,
    limits: &Arc<GlobalLimits>,
    settings: &Settings,
    used: usize,
    rebinding: bool,
) -> Result<Running, String> {
    let spec = &record.spec;
    let plan = model::plan(spec, settings)?;
    if used + plan.listener_count() > settings.max_listeners as usize {
        return Err(format!("超出全局端口转发数量限制（{}）", settings.max_listeners));
    }
    let filter = IpFilter::new(spec.ip_filter_mode, &spec.ip_filter_list)?;

    let mut tcp_listeners: Vec<(TcpListener, u16)> = Vec::new();
    let mut udp_sockets: Vec<(Arc<UdpSocket>, u16)> = Vec::new();
    for network in &plan.networks {
        let ip = plan.listen_ip.unwrap_or_else(|| network.default_listen_ip());
        for &(listen_port, target_port) in &plan.port_pairs {
            let addr = SocketAddr::new(ip, listen_port);
            if network.is_tcp() {
                let listener = bind_with_retry(addr, tcp::bind_tcp, rebinding).map_err(|err| bind_error(addr, &err))?;
                tcp_listeners.push((listener, target_port));
            } else {
                let socket = bind_with_retry(addr, udp::bind_udp, rebinding).map_err(|err| bind_error(addr, &err))?;
                udp_sockets.push((Arc::new(socket), target_port));
            }
        }
    }

    let (stop_tx, stop_rx) = watch::channel(false);
    let listeners = tcp_listeners.len() + udp_sockets.len();
    let ctx = Arc::new(RuleContext {
        rule_id: record.id.clone(),
        plan,
        filter,
        max_tcp_connections: spec.max_tcp_connections as usize,
        access_log_max: spec.access_log_max as usize,
        conn_limit_kbps: spec.rate_limit_conn_kbps,
        rule_upload_limit: RateLimiter::from_kbps(spec.rate_limit_rule_kbps),
        rule_download_limit: RateLimiter::from_kbps(spec.rate_limit_rule_kbps),
        stats: Arc::clone(stats),
        global: Arc::clone(limits),
        stop: stop_rx,
    });

    for (listener, target_port) in tcp_listeners {
        tokio::spawn(tcp::run_tcp_listener(Arc::clone(&ctx), listener, target_port));
    }
    for (socket, target_port) in udp_sockets {
        tokio::spawn(udp::run_udp_listener(Arc::clone(&ctx), socket, target_port));
    }
    Ok(Running {
        stop: stop_tx,
        listeners,
    })
}

/// 生成绑定失败的提示文案，例如端口被占用。
fn bind_error(addr: SocketAddr, err: &std::io::Error) -> String {
    format!("绑定 {addr} 失败: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use super::super::model::Network;

    /// 测试用临时配置目录，结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-pf-{tag}-{}-{}", std::process::id(), new_id()));
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 取一个当前空闲的本机端口。存在被其他进程抢占的极小概率，测试环境可接受。
    async fn free_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("绑定临时端口");
        listener.local_addr().expect("读取端口").port()
    }

    /// 启动一个回显服务：把收到的数据原样写回，返回其端口。
    async fn spawn_echo() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("绑定回显服务");
        let port = listener.local_addr().expect("读取端口").port();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { break };
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    loop {
                        match stream.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                if stream.write_all(&buf[..n]).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                });
            }
        });
        port
    }

    /// 构造一条指向本机回显服务的 TCP 规则。
    fn tcp_rule(listen: u16, target: u16) -> RuleSpec {
        RuleSpec {
            name: "测试".to_string(),
            networks: vec![Network::Tcp4],
            listen_addr: "127.0.0.1".to_string(),
            listen_ports: listen.to_string(),
            target_host: "127.0.0.1".to_string(),
            target_port: target.to_string(),
            ..RuleSpec::default()
        }
    }

    #[tokio::test]
    async fn tcp规则端到端转发并记录统计与日志() {
        let dir = TempDir::new("tcp");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载管理器");
        let echo = spawn_echo().await;
        let listen = free_port().await;

        let view = manager.create(tcp_rule(listen, echo)).expect("创建规则");
        assert_eq!(view.status, RunStatus::Running, "规则应处于运行状态: {:?}", view.error);

        let mut client = TcpStream::connect(("127.0.0.1", listen)).await.expect("连接转发端口");
        client.write_all(b"hello").await.expect("发送数据");
        let mut reply = [0u8; 5];
        client.read_exact(&mut reply).await.expect("读取回显");
        assert_eq!(&reply, b"hello");
        drop(client);

        // 连接关闭后日志才会写入，短暂轮询等待。
        let mut logs = Vec::new();
        for _ in 0..50 {
            logs = manager.logs(&view.record.id).expect("读取日志");
            if !logs.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].upload, 5);
        assert_eq!(logs[0].download, 5);

        manager.remove(&view.record.id).expect("删除规则");
        assert!(manager.list().is_empty());
    }

    /// 回归测试：修改运行中的规则时，旧监听释放前的立即重绑必须成功。
    /// 使用多线程运行时，保证阻塞重试期间旧监听任务能够运行并释放端口。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn 修改运行中的规则后可在同一端口重新监听() {
        let dir = TempDir::new("update");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载管理器");
        let echo = spawn_echo().await;
        let listen = free_port().await;

        let view = manager.create(tcp_rule(listen, echo)).expect("创建规则");
        assert_eq!(view.status, RunStatus::Running);

        let updated = manager
            .update(&view.record.id, RuleSpec {
                name: "改名".to_string(),
                ..tcp_rule(listen, echo)
            })
            .expect("修改规则");
        assert_eq!(updated.status, RunStatus::Running, "修改后应重新监听: {:?}", updated.error);

        let mut client = TcpStream::connect(("127.0.0.1", listen)).await.expect("连接转发端口");
        client.write_all(b"ok").await.expect("发送数据");
        let mut reply = [0u8; 2];
        client.read_exact(&mut reply).await.expect("读取回显");
        assert_eq!(&reply, b"ok");
        drop(client);
        manager.remove(&view.record.id).expect("删除规则");
    }

    #[tokio::test]
    async fn 停用规则后端口释放_重新启用可再次监听() {
        let dir = TempDir::new("toggle");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载管理器");
        let echo = spawn_echo().await;
        let listen = free_port().await;

        let view = manager.create(tcp_rule(listen, echo)).expect("创建规则");
        let stopped = manager.set_enabled(&view.record.id, false).expect("停用规则");
        assert_eq!(stopped.status, RunStatus::Stopped);
        // 监听任务退出需要一点时间，轮询等待端口释放。
        let mut released = false;
        for _ in 0..50 {
            if TcpListener::bind(("127.0.0.1", listen)).await.is_ok() {
                released = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(released, "停用后端口应释放");

        let restarted = manager.set_enabled(&view.record.id, true).expect("启用规则");
        assert_eq!(restarted.status, RunStatus::Running, "{:?}", restarted.error);
        manager.remove(&view.record.id).expect("删除规则");
    }

    #[tokio::test]
    async fn 无法解析的规则与设置段不阻止加载_提示且保存时保留() {
        let dir = TempDir::new("unparsable-rule");
        // 设置段类型错误（max_listeners 应为数字）；第一条规则缺少必填的 name 字段。
        std::fs::write(
            dir.0.join("portforward.toml"),
            r#"[settings]
max_listeners = "很多"

[[rules.list]]
id = "bad1"
listen_ports = 8080
"#,
        )
        .expect("写入测试配置");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("无法解析的配置不应阻止加载");
        assert!(manager.list().is_empty());
        let warnings = manager.warnings();
        assert!(warnings.iter().any(|w| w.contains("settings")), "应提示设置段错误: {warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("第 1 条规则")), "应提示规则错误: {warnings:?}");

        // 新增规则会触发保存，无法解析的原始规则必须保留。
        let free = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .expect("获取空闲端口")
            .port();
        manager.create(tcp_rule(free, 1)).expect("新增规则（未启用，只保存）");
        let text = std::fs::read_to_string(dir.0.join("portforward.toml")).expect("读取文件");
        assert!(text.contains("bad1"), "原始规则应保留: {text}");
        assert!(text.contains("测试"), "新规则应已保存: {text}");
    }

    #[tokio::test]
    async fn 累计流量写盘后重启可恢复_删除规则时清理统计文件() {
        let dir = TempDir::new("traffic");
        let log_dir = dir.0.join("log");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), log_dir.clone()).expect("加载管理器");
        let free = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .expect("获取空闲端口")
            .port();
        let view = manager.create(tcp_rule(free, 1)).expect("新增规则");
        {
            let inner = manager.lock();
            let stats = &inner.entries[0].stats;
            stats.upload.fetch_add(1500, std::sync::atomic::Ordering::Relaxed);
            stats.download.fetch_add(4096, std::sync::atomic::Ordering::Relaxed);
        }
        manager.flush_stats();
        let path = stats_file::stats_path(&log_dir, &view.record.id).expect("合法 id");
        assert!(path.exists(), "流量变化后应写入统计文件");
        drop(manager);

        let reloaded = PortForwardManager::load(ConfigStore::new(&dir.0), log_dir.clone()).expect("重新加载");
        let rule = reloaded.list().into_iter().next().expect("规则应保留");
        assert_eq!(rule.upload_bytes, 1500, "上行应从磁盘恢复");
        assert_eq!(rule.download_bytes, 4096, "下行应从磁盘恢复");

        reloaded.remove(&rule.record.id).expect("删除规则");
        assert!(!path.exists(), "删除规则时应清理统计文件");
    }

    #[tokio::test]
    async fn 端口被占用时新增失败且配置不保存() {
        let dir = TempDir::new("busy");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载管理器");
        let occupied = TcpListener::bind("127.0.0.1:0").await.expect("占用端口");
        let port = occupied.local_addr().expect("读取端口").port();

        assert!(manager.create(tcp_rule(port, 9)).is_err(), "启动失败应返回错误");
        assert!(manager.list().is_empty(), "启动失败的规则不应留在列表中");
        let reloaded = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("重新加载");
        assert!(reloaded.list().is_empty(), "配置文件不应记录未成功启动的规则");
    }

    #[tokio::test]
    async fn 启用失败时保持停用且配置不变() {
        let dir = TempDir::new("enable-fail");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载管理器");
        let port = free_port().await;
        let view = manager.create(tcp_rule(port, 9)).expect("创建规则");
        assert_eq!(view.status, RunStatus::Running, "{:?}", view.error);
        let id = view.record.id.clone();
        manager.set_enabled(&id, false).expect("停用规则");

        // 停止监听是异步完成的，端口释放需要一小段时间，这里重试绑定直到成功。
        let mut attempts = 0;
        let _occupied = loop {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => break listener,
                Err(_) if attempts < 50 => {
                    attempts += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                Err(err) => panic!("占用端口失败: {err}"),
            }
        };
        // 停用后端口被外部进程占用，再启用应失败，且配置文件中仍为停用。
        assert!(manager.set_enabled(&id, true).is_err(), "端口被占用时启用应返回错误");
        assert!(!manager.list()[0].record.spec.enabled, "内存中的配置应保持停用");
        let reloaded = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("重新加载");
        assert!(!reloaded.list()[0].record.spec.enabled, "启用失败不应写入配置文件");
    }

    #[tokio::test]
    async fn 配置持久化后可被新管理器读取() {
        let dir = TempDir::new("persist");
        {
            let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载管理器");
            manager
                .update_settings(Settings {
                    max_listeners: 16,
                    ..Settings::default()
                })
                .expect("保存设置");
            // 目标端口选 1，仅做配置测试，不启动监听（全局开关关闭）。
            manager.update_settings(Settings {
                enabled: false,
                ..manager.settings()
            })
            .expect("关闭全局开关");
            manager
                .create(RuleSpec {
                    enabled: false,
                    ..tcp_rule(20001, 1)
                })
                .expect("创建规则");
        }
        let reloaded = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("重新加载");
        assert_eq!(reloaded.settings().max_listeners, 16);
        assert_eq!(reloaded.list().len(), 1);
        assert!(dir.0.join("portforward.toml").exists());
    }

    #[test]
    fn 不存在的规则返回未找到() {
        let dir = TempDir::new("missing");
        let manager = PortForwardManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载管理器");
        assert!(matches!(manager.remove("nope"), Err(PortForwardError::NotFound(_))));
    }
}
