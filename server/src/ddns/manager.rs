//! DDNS 管理器：任务的增删改查、启停、域名级操作，以及每个任务的定时执行循环。
//!
//! 结构与端口转发的管理器一致，并遵守同一条原则：**先执行、后改配置**。
//!
//! - 启用、停用、新增、修改、删除任务时，先启停定时循环（执行），确认成功后再写 `ddns.toml`；
//!   写文件失败时回滚循环与内存中的配置，保证文件与运行状态始终一致。
//! - 域名级开关、删除只改配置，不影响正在运行的循环：循环每次执行都读取最新配置。
//! - 同一任务的执行通过执行锁串行化，定时检测与手动同步不会同时调用服务商接口。
//!
//! 同步的业务逻辑在 `runner`，这里只负责调度、状态与日志存放，不直接调用服务商。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::Utc;
use serde::Serialize;
use tokio::sync::{Notify, watch};

use super::error::DdnsError;
use super::log::{LogTrigger, SyncLog, SyncLogBook, log_path};
use super::model::{DdnsSettings, DomainTarget, TaskRecord, TaskSpec};
use super::runner::{RunOptions, RunOutcome, run_once};
use super::status::{TaskStatus, WebhookState};
use super::status_file;
use super::store;
use crate::config::ConfigStore;

/// 两次手动同步之间的最短间隔（秒），防止与定时检测挨得太近、重复调用服务商接口。
const MANUAL_SYNC_MIN_GAP: i64 = 15;

/// 任务的对外视图：配置、是否运行中、运行状态。
#[derive(Debug, Clone, Serialize)]
pub struct TaskView {
    /// 任务配置（含 id），与 `ddns.toml` 中的结构一致。
    #[serde(flatten)]
    pub record: TaskRecord,
    /// 定时循环是否在运行（即任务已启用）。
    pub running: bool,
    /// 运行时状态。
    pub status: TaskStatus,
    /// 配置校验错误。配置不合法的任务仍会出现在列表中，但不会启动，需在界面修正或删除；为 None 表示配置有效。
    pub config_error: Option<String>,
}

/// 一个正在运行的定时循环的控制句柄。
struct Running {
    /// 发送 `true` 通知循环退出。
    stop: watch::Sender<bool>,
    /// 唤醒循环立即执行（手动同步）。
    trigger: Arc<Notify>,
    /// 下一次唤醒是否来自手动同步，用于日志标注触发来源。
    manual: Arc<AtomicBool>,
}

/// 内存中的一个任务。
struct Entry {
    /// 配置。
    record: TaskRecord,
    /// 运行时状态。
    status: TaskStatus,
    /// 循环句柄，未启用时为 `None`。
    running: Option<Running>,
    /// 配置版本号。每次修改递增，旧循环写回状态前会比对，避免把旧配置的结果写到新配置上。
    revision: u64,
    /// 同步日志（内存）。
    logs: SyncLogBook,
    /// 执行锁：同一任务同一时间只允许一轮执行，避免定时与手动同时调用服务商接口。
    exec_lock: Arc<tokio::sync::Mutex<()>>,
    /// 配置校验错误，与 `TaskView::config_error` 含义相同。有错误时任务不会启动或执行。
    config_error: Option<String>,
}

impl Entry {
    /// 为一个任务创建条目，初始未运行、无状态与日志，配置校验结果由调用方随后设置。
    fn new(record: TaskRecord) -> Self {
        Self {
            record,
            status: TaskStatus::default(),
            running: None,
            revision: 0,
            logs: SyncLogBook::default(),
            exec_lock: Arc::new(tokio::sync::Mutex::new(())),
            config_error: None,
        }
    }

    /// 按当前配置重新计算校验结果。配置被修改后调用，使错误状态与配置保持一致。
    fn refresh_config_error(&mut self) {
        self.config_error = self.record.spec.validate().err();
    }
}

/// 修改前的快照，用于写文件失败时回滚。
struct Snapshot {
    /// 配置。
    record: TaskRecord,
    /// 运行状态。
    status: TaskStatus,
    /// 配置校验结果。
    config_error: Option<String>,
}

/// 一轮执行的来源，决定是否只跑单个域名以及日志的触发标注。
#[derive(Debug, Clone, PartialEq, Eq)]
enum RunKind {
    /// 定时检测。
    Auto,
    /// 任务级手动同步。
    Manual,
    /// 域名级手动执行。
    Domain(DomainTarget),
}

impl RunKind {
    /// 对应的单域名目标，全量执行时为 None。
    fn target(&self) -> Option<DomainTarget> {
        match self {
            Self::Domain(target) => Some(target.clone()),
            Self::Auto | Self::Manual => None,
        }
    }

    /// 写入日志时使用的触发来源。
    fn log_trigger(&self) -> LogTrigger {
        match self {
            Self::Auto => LogTrigger::Auto,
            Self::Manual => LogTrigger::Manual,
            Self::Domain(_) => LogTrigger::Domain,
        }
    }
}

/// 管理器的共享状态。定时循环需要持有它来写回状态，因此放在 `Arc` 中。
struct Inner {
    /// 全局设置。
    settings: DdnsSettings,
    /// 全部任务，顺序与创建顺序一致。
    entries: Vec<Entry>,
    /// 日志根目录，每个任务的日志文件位于其下的 `ddns/` 子目录。
    log_dir: PathBuf,
    /// 加载配置时发现的问题（无法解析的任务、设置段错误），供界面提示；服务运行期间不变。
    warnings: Vec<String>,
}

/// DDNS 管理器。接口层只调用它的公开方法，不接触定时循环。
pub struct DdnsManager {
    /// 配置存储，用于读写 `ddns.toml`。
    store: ConfigStore,
    /// 共享状态。
    inner: Arc<Mutex<Inner>>,
}

impl DdnsManager {
    /// 从配置文件加载全部任务与全局设置。
    ///
    /// 配置问题不会导致加载失败，而是记录下来供界面提示，服务照常启动：
    /// - 任务的配置校验失败（如旧格式、缺少域名）：任务保留在列表中但不会启动，错误记在该任务上；
    /// - 任务条目无法解析、`settings` 段错误：跳过该项并记入 [`DdnsManager::warnings`]，原始内容保留在文件中；
    /// - `ddns.toml` 本身不是合法 TOML 时仍然整体失败，因为无法安全地保留文件内容。
    ///
    /// 加载后不会自动启动循环，需要调用 [`DdnsManager::start_enabled`]。
    pub fn load(store: ConfigStore, log_dir: PathBuf) -> Result<Self, DdnsError> {
        let loaded_settings = store::load_settings(&store)?;
        let loaded_tasks = store::load_tasks(&store)?;
        let mut warnings = loaded_settings.warnings;
        warnings.extend(loaded_tasks.warnings);
        warnings.iter().for_each(|warning| tracing::warn!(%warning, "动态域名配置存在问题"));
        let entries = loaded_tasks
            .valid
            .into_iter()
            .map(|record| {
                let mut entry = Entry::new(record);
                entry.logs = SyncLogBook::open(log_path(&log_dir, &entry.record.id));
                if let Some(path) = status_file::status_path(&log_dir, &entry.record.id) {
                    entry.status = status_file::load(&path);
                }
                entry.refresh_config_error();
                if let Some(err) = &entry.config_error {
                    tracing::warn!(task = %entry.record.spec.name, error = %err, "动态域名任务配置无效，已跳过启动");
                }
                entry
            })
            .collect();
        Ok(Self {
            store,
            inner: Arc::new(Mutex::new(Inner {
                settings: loaded_settings.settings,
                entries,
                log_dir,
                warnings,
            })),
        })
    }

    /// 启动所有已启用且配置有效的任务的定时循环。应在服务启动时调用一次。
    /// 配置无效的任务被跳过，错误已记录在其视图中，不影响其他任务。
    pub fn start_enabled(&self) {
        let mut inner = self.lock();
        let shared = Arc::clone(&self.inner);
        let mut started = 0usize;
        for entry in inner.entries.iter_mut() {
            if entry.record.spec.enabled && entry.config_error.is_none() {
                tracing::info!(task = %entry.record.spec.name, "动态域名任务已启动");
                start_loop(&shared, entry);
                started += 1;
            }
        }
        tracing::info!(tasks = inner.entries.len(), started, "动态域名配置已加载");
    }

    /// 读取全局设置。
    pub fn settings(&self) -> DdnsSettings {
        self.lock().settings.clone()
    }

    /// 保存全局设置。Webhook 开关在每次执行时读取，无需重启循环。
    pub fn update_settings(&self, settings: DdnsSettings) -> Result<DdnsSettings, DdnsError> {
        store::save_settings(&self.store, &settings)?;
        self.lock().settings = settings.clone();
        Ok(settings)
    }

    /// 全部任务的视图，顺序与创建顺序一致。
    pub fn list(&self) -> Vec<TaskView> {
        self.lock().entries.iter().map(view_of).collect()
    }

    /// 返回加载配置时发现的问题，供界面提示用户修正 `ddns.toml`（修正后需重启服务）。
    pub fn warnings(&self) -> Vec<String> {
        self.lock().warnings.clone()
    }

    /// 查询单个任务。
    pub fn get(&self, id: &str) -> Result<TaskView, DdnsError> {
        let inner = self.lock();
        find(&inner.entries, id).map(view_of)
    }

    /// 某个任务的同步日志，最新的在前。
    pub fn logs(&self, id: &str) -> Result<Vec<SyncLog>, DdnsError> {
        let inner = self.lock();
        find(&inner.entries, id).map(|entry| entry.logs.newest_first())
    }

    /// 新增任务，返回新任务的视图。
    ///
    /// 先启动循环（若已启用），再写配置；写入失败则停止循环并返回错误，不留下未保存的任务。
    pub fn create(&self, spec: TaskSpec) -> Result<TaskView, DdnsError> {
        spec.validate().map_err(DdnsError::Invalid)?;
        let mut inner = self.lock();
        let record = TaskRecord {
            id: new_id(),
            spec,
        };
        let shared = Arc::clone(&self.inner);
        let mut entry = Entry::new(record.clone());
        entry.logs = SyncLogBook::open(log_path(&inner.log_dir, &record.id));
        entry.refresh_config_error();
        if entry.record.spec.enabled {
            start_loop(&shared, &mut entry);
        }

        let mut records = to_records(&inner.entries);
        records.push(record);
        if let Err(err) = store::save_tasks(&self.store, &records) {
            stop_loop(&mut entry);
            return Err(err);
        }
        let view = view_of(&entry);
        inner.entries.push(entry);
        Ok(view)
    }

    /// 修改任务。配置变化后运行状态被重置，循环以新配置重新启动。
    ///
    /// 先按新配置启动循环，写文件失败时恢复修改前的配置、状态与循环。
    pub fn update(&self, id: &str, spec: TaskSpec) -> Result<TaskView, DdnsError> {
        spec.validate().map_err(DdnsError::Invalid)?;
        let mut inner = self.lock();
        let index = position(&inner.entries, id)?;
        let shared = Arc::clone(&self.inner);
        let log_dir = inner.log_dir.clone();
        let mut records = to_records(&inner.entries);
        records[index] = TaskRecord {
            id: id.to_string(),
            spec,
        };

        let entry = &mut inner.entries[index];
        let snapshot = Snapshot {
            record: entry.record.clone(),
            status: entry.status.clone(),
            config_error: entry.config_error.clone(),
        };
        stop_loop(entry);
        entry.record = records[index].clone();
        entry.status = TaskStatus::default();
        entry.revision += 1;
        // 新配置已通过校验，因此错误自然清除（修正无效配置的途径之一）。
        entry.refresh_config_error();
        if entry.record.spec.enabled {
            start_loop(&shared, entry);
        }

        if let Err(err) = store::save_tasks(&self.store, &records) {
            restore(&shared, entry, snapshot);
            return Err(err);
        }
        // 配置变化后状态已重置，同步写盘，避免重启后又显示旧的记录值。
        persist_status(&log_dir, entry);
        Ok(view_of(entry))
    }

    /// 删除任务，并停止其循环。先停止循环，写文件失败时按原配置恢复循环。
    pub fn remove(&self, id: &str) -> Result<(), DdnsError> {
        let mut inner = self.lock();
        let index = position(&inner.entries, id)?;
        let shared = Arc::clone(&self.inner);
        let mut records = to_records(&inner.entries);
        records.remove(index);

        let entry = &mut inner.entries[index];
        stop_loop(entry);
        if let Err(err) = store::save_tasks(&self.store, &records) {
            if entry.record.spec.enabled {
                start_loop(&shared, entry);
            }
            return Err(err);
        }
        let removed = inner.entries.remove(index);
        removed.logs.discard();
        if let Some(path) = status_file::status_path(&inner.log_dir, &removed.record.id) {
            status_file::remove(&path);
        }
        Ok(())
    }

    /// 启用或停用任务。停用时停止循环，但保留配置与状态。
    ///
    /// 先启停循环，写文件失败时回滚到原来的启停状态。
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<TaskView, DdnsError> {
        let mut inner = self.lock();
        let index = position(&inner.entries, id)?;
        if enabled {
            ensure_valid(&inner.entries[index])?;
        }
        let shared = Arc::clone(&self.inner);
        let mut records = to_records(&inner.entries);
        records[index].spec.enabled = enabled;

        let entry = &mut inner.entries[index];
        let was_enabled = entry.record.spec.enabled;
        stop_loop(entry);
        entry.record.spec.enabled = enabled;
        if enabled {
            start_loop(&shared, entry);
        }
        if let Err(err) = store::save_tasks(&self.store, &records) {
            stop_loop(entry);
            entry.record.spec.enabled = was_enabled;
            if was_enabled {
                start_loop(&shared, entry);
            }
            return Err(err);
        }
        Ok(view_of(entry))
    }

    /// 设置某个域名的同步开关并保存。只改配置，不重启循环：循环每次执行都读取最新配置。
    pub fn set_domain_enabled(&self, id: &str, target: &DomainTarget, enabled: bool) -> Result<TaskView, DdnsError> {
        let mut inner = self.lock();
        let index = position(&inner.entries, id)?;
        let mut records = to_records(&inner.entries);
        records[index].spec.set_domain_enabled(target, enabled).map_err(DdnsError::Invalid)?;
        store::save_tasks(&self.store, &records)?;
        let entry = &mut inner.entries[index];
        entry.record = records[index].clone();
        entry.refresh_config_error();
        Ok(view_of(entry))
    }

    /// 从任务中删除某个域名并保存。该域名的运行状态一并移除；记录删空时记录也被删除。
    pub fn remove_domain(&self, id: &str, target: &DomainTarget) -> Result<TaskView, DdnsError> {
        let mut inner = self.lock();
        let index = position(&inner.entries, id)?;
        let mut records = to_records(&inner.entries);
        records[index].spec.remove_domain(target).map_err(DdnsError::Invalid)?;
        // 删除后任务必须仍然有效（例如至少还有一条记录），否则不保存，避免下次启动时配置损坏。
        records[index].spec.validate().map_err(DdnsError::Invalid)?;
        store::save_tasks(&self.store, &records)?;

        let log_dir = inner.log_dir.clone();
        let entry = &mut inner.entries[index];
        entry.record = records[index].clone();
        entry.refresh_config_error();
        let keys = entry.record.spec.domain_keys();
        entry
            .status
            .records
            .retain(|status| keys.iter().any(|(fqdn, record_type)| *fqdn == status.fqdn && *record_type == status.record_type));
        persist_status(&log_dir, entry);
        Ok(view_of(entry))
    }

    /// 手动触发一次同步。任务运行中则唤醒其循环；未启用则直接执行一次。
    ///
    /// 与上一次执行间隔不足 [`MANUAL_SYNC_MIN_GAP`] 秒时拒绝，避免重复调用服务商接口。
    /// 执行在后台进行，调用方通过查询接口观察结果。
    pub fn trigger(&self, id: &str) -> Result<(), DdnsError> {
        let inner = self.lock();
        let entry = find(&inner.entries, id)?;
        ensure_valid(entry)?;
        check_manual_gap(entry)?;
        match &entry.running {
            Some(running) => {
                running.manual.store(true, Ordering::SeqCst);
                running.trigger.notify_one();
            }
            None => spawn_execute(&self.inner, entry, RunKind::Manual),
        }
        Ok(())
    }

    /// 立即执行单个域名的同步，与任务是否启用无关，开关关闭的域名也会执行一次。
    pub fn trigger_domain(&self, id: &str, target: &DomainTarget) -> Result<(), DdnsError> {
        let inner = self.lock();
        let entry = find(&inner.entries, id)?;
        ensure_valid(entry)?;
        check_manual_gap(entry)?;
        let exists = entry
            .record
            .spec
            .records
            .get(target.record)
            .is_some_and(|record| record.domains.iter().any(|domain| domain.name == target.name));
        if !exists {
            return Err(DdnsError::Invalid("域名不存在，可能已被修改，请刷新后重试".to_string()));
        }
        spawn_execute(&self.inner, entry, RunKind::Domain(target.clone()));
        Ok(())
    }

    /// 加锁。锁中毒（持锁线程 panic）时仍取回内部数据继续，状态只是运行时数据，不会因此损坏。
    fn lock(&self) -> MutexGuard<'_, Inner> {
        lock_inner(&self.inner)
    }
}

/// 加锁，锁中毒时取回内部数据（见 [`DdnsManager::lock`] 的说明）。
fn lock_inner(shared: &Arc<Mutex<Inner>>) -> MutexGuard<'_, Inner> {
    shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 配置无效的任务不能启用或执行，返回其校验错误，提示用户先修正配置。
fn ensure_valid(entry: &Entry) -> Result<(), DdnsError> {
    match &entry.config_error {
        Some(err) => Err(DdnsError::Invalid(format!("配置无效，请先修正后再操作: {err}"))),
        None => Ok(()),
    }
}

/// 手动同步的频率限制：距上一次执行不足 [`MANUAL_SYNC_MIN_GAP`] 秒时拒绝。
fn check_manual_gap(entry: &Entry) -> Result<(), DdnsError> {
    let now = Utc::now().timestamp();
    if entry.status.last_work_time > 0 && now - entry.status.last_work_time < MANUAL_SYNC_MIN_GAP {
        return Err(DdnsError::Invalid(format!("刚刚执行过，请 {MANUAL_SYNC_MIN_GAP} 秒后再试")));
    }
    Ok(())
}

/// 在后台执行一轮（不经过定时循环）。版本号取当前值，配置随后被修改时结果会被丢弃。
fn spawn_execute(shared: &Arc<Mutex<Inner>>, entry: &Entry, kind: RunKind) {
    let shared = Arc::clone(shared);
    let task_id = entry.record.id.clone();
    let revision = entry.revision;
    tokio::spawn(async move {
        execute(&shared, &task_id, revision, kind).await;
    });
}

/// 启动一个任务的定时循环，并把控制句柄存入条目。
fn start_loop(shared: &Arc<Mutex<Inner>>, entry: &mut Entry) {
    let (stop_tx, stop_rx) = watch::channel(false);
    let trigger = Arc::new(Notify::new());
    let manual = Arc::new(AtomicBool::new(false));
    let task_id = entry.record.id.clone();
    let timing = (entry.record.spec.first_delay_secs, entry.record.spec.check_interval_secs);
    let revision = entry.revision;
    tokio::spawn(run_loop(
        Arc::clone(shared),
        task_id,
        revision,
        timing,
        stop_rx,
        Arc::clone(&trigger),
        Arc::clone(&manual),
    ));
    entry.running = Some(Running {
        stop: stop_tx,
        trigger,
        manual,
    });
}

/// 停止条目的定时循环（若在运行）。
fn stop_loop(entry: &mut Entry) {
    if let Some(running) = entry.running.take() {
        // 接收端已经退出时发送会失败，这属于正常情况，忽略即可。
        let _ = running.stop.send(true);
    }
}

/// 把任务当前的运行状态写入磁盘。写入失败只记录警告：状态仍在内存中，不影响同步本身。
fn persist_status(log_dir: &Path, entry: &Entry) {
    let Some(path) = status_file::status_path(log_dir, &entry.record.id) else {
        return;
    };
    if let Err(err) = status_file::save(&path, &entry.status) {
        tracing::warn!(file = %path.display(), error = %err, "保存动态域名状态失败");
    }
}

/// 回滚到修改前的快照：停止当前循环，恢复配置与状态，按旧配置重新启动。
///
/// 版本号仍然递增，使回滚前仍在执行的那一轮结果被丢弃，不会写到恢复后的状态上。
fn restore(shared: &Arc<Mutex<Inner>>, entry: &mut Entry, snapshot: Snapshot) {
    stop_loop(entry);
    entry.record = snapshot.record;
    entry.status = snapshot.status;
    entry.config_error = snapshot.config_error;
    entry.revision += 1;
    if entry.record.spec.enabled {
        start_loop(shared, entry);
    }
}

/// 定时循环：首次延迟后反复执行，直到收到停止信号。
///
/// 启动时读取的首次延迟与检测周期只用于时序；每轮执行时的域名与开关取自最新配置。
async fn run_loop(
    shared: Arc<Mutex<Inner>>,
    task_id: String,
    revision: u64,
    timing: (u64, u64),
    mut stop: watch::Receiver<bool>,
    trigger: Arc<Notify>,
    manual: Arc<AtomicBool>,
) {
    let (first_delay_secs, check_interval_secs) = timing;
    // 首次延迟期间也响应手动同步：用户点击“手动同步”时无需等待延迟结束。
    if first_delay_secs > 0 {
        tokio::select! {
            _ = stop.changed() => return,
            _ = trigger.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(first_delay_secs)) => {}
        }
    }
    loop {
        let kind = if manual.swap(false, Ordering::SeqCst) {
            RunKind::Manual
        } else {
            RunKind::Auto
        };
        execute(&shared, &task_id, revision, kind).await;
        tokio::select! {
            _ = stop.changed() => break,
            _ = trigger.notified() => continue,
            _ = tokio::time::sleep(Duration::from_secs(check_interval_secs)) => {}
        }
    }
}

/// 执行一轮：取得执行锁，读取最新配置与上一轮状态，运行后写回状态并记录日志。
///
/// 若任务已被修改或删除（版本号不一致或条目不存在），结果被丢弃，不写回。
async fn execute(shared: &Arc<Mutex<Inner>>, task_id: &str, revision: u64, kind: RunKind) {
    let exec_lock = {
        let inner = lock_inner(shared);
        match find(&inner.entries, task_id) {
            Ok(entry) if entry.revision == revision => Arc::clone(&entry.exec_lock),
            _ => return,
        }
    };
    let _guard = exec_lock.lock().await;

    // 拿到执行锁后再读取配置与状态：等待期间配置可能已被修改，必须用最新的。
    let (spec, previous, force_due, webhook_global) = {
        let inner = lock_inner(shared);
        let Ok(entry) = find(&inner.entries, task_id) else {
            return;
        };
        if entry.revision != revision || entry.config_error.is_some() {
            return;
        }
        let now = Utc::now().timestamp();
        let last = entry.status.last_sync_time;
        let force_due = last == 0 || now - last >= entry.record.spec.force_sync_secs as i64 - 1;
        (
            entry.record.spec.clone(),
            entry.status.clone(),
            force_due,
            inner.settings.webhook_enabled,
        )
    };

    let options = RunOptions {
        webhook_global,
        only: kind.target(),
    };
    let outcome = run_once(&spec, &previous, force_due, &options).await;

    let mut inner = lock_inner(shared);
    let log_dir = inner.log_dir.clone();
    if let Ok(entry) = find_mut(&mut inner.entries, task_id)
        && entry.revision == revision
    {
        if should_log(&kind, &outcome) {
            entry.logs.record(build_log(&kind, &outcome));
        }
        entry.status = outcome.status;
        persist_status(&log_dir, entry);
    }
}

/// 是否写入日志：手动执行总是记录；定时检测只在有更新或出错时记录，避免刷屏。
fn should_log(kind: &RunKind, outcome: &RunOutcome) -> bool {
    *kind != RunKind::Auto || !outcome.changed.is_empty() || !outcome.status.last_error.is_empty()
}

/// 由一轮执行结果生成日志条目。没有发生更新时，Webhook 结果不属于本次执行，留空。
fn build_log(kind: &RunKind, outcome: &RunOutcome) -> SyncLog {
    let status = &outcome.status;
    let has_changes = !outcome.changed.is_empty();
    SyncLog {
        time: status.last_work_time,
        trigger: kind.log_trigger(),
        ipv4: status.ipv4.clone(),
        ipv6: status.ipv6.clone(),
        records: outcome.changed.clone(),
        error: status.last_error.clone(),
        webhook_state: if has_changes { status.webhook_state } else { WebhookState::None },
        webhook_message: if has_changes { status.webhook_message.clone() } else { String::new() },
    }
}

/// 把条目转换为对外视图。
fn view_of(entry: &Entry) -> TaskView {
    TaskView {
        record: entry.record.clone(),
        running: entry.running.is_some(),
        status: entry.status.clone(),
        config_error: entry.config_error.clone(),
    }
}

/// 复制出全部配置记录，用于整体写回文件。
fn to_records(entries: &[Entry]) -> Vec<TaskRecord> {
    entries.iter().map(|entry| entry.record.clone()).collect()
}

/// 按 id 查找条目。
fn find<'a>(entries: &'a [Entry], id: &str) -> Result<&'a Entry, DdnsError> {
    entries
        .iter()
        .find(|entry| entry.record.id == id)
        .ok_or_else(|| DdnsError::NotFound(id.to_string()))
}

/// 按 id 查找可变条目。
fn find_mut<'a>(entries: &'a mut [Entry], id: &str) -> Result<&'a mut Entry, DdnsError> {
    entries
        .iter_mut()
        .find(|entry| entry.record.id == id)
        .ok_or_else(|| DdnsError::NotFound(id.to_string()))
}

/// 按 id 查找条目的下标。
fn position(entries: &[Entry], id: &str) -> Result<usize, DdnsError> {
    entries
        .iter()
        .position(|entry| entry.record.id == id)
        .ok_or_else(|| DdnsError::NotFound(id.to_string()))
}

/// 生成任务 id：纳秒时间加自增计数的十六进制，同一进程内唯一。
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
    use crate::ddns::model::{DomainSpec, RecordSpec, TaskMode};
    use std::path::PathBuf;

    /// 测试用临时配置目录，结束时删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-ddns-{tag}-{}-{}", std::process::id(), new_id()));
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 构造一个通过校验的任务配置。测试中不启用任务，因此不会发起外部请求。
    fn spec(name: &str) -> TaskSpec {
        TaskSpec {
            name: name.to_string(),
            enabled: false,
            mode: TaskMode::Simple,
            zone: "draw-x.com".to_string(),
            access_key_id: "ak".to_string(),
            access_key_secret: "sk".to_string(),
            records: vec![RecordSpec {
                domains: vec![DomainSpec {
                    name: "web".to_string(),
                    ..DomainSpec::default()
                }],
                ..RecordSpec::default()
            }],
            ..TaskSpec::default()
        }
    }

    #[test]
    fn 增删改查与持久化往返() {
        let dir = TempDir::new("crud");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载");
        assert!(manager.list().is_empty());

        let created = manager.create(spec("首个任务")).expect("创建");
        assert_eq!(created.record.spec.name, "首个任务");
        assert!(!created.running);

        let updated = manager.update(&created.record.id, spec("改名")).expect("修改");
        assert_eq!(updated.record.spec.name, "改名");

        // 重新加载后任务仍在，说明配置确实写入了 ddns.toml。
        let reloaded = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("重新加载");
        let list = reloaded.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].record.spec.name, "改名");
        assert!(dir.0.join("ddns.toml").exists());

        reloaded.remove(&created.record.id).expect("删除");
        assert!(reloaded.list().is_empty());
        assert!(matches!(reloaded.get(&created.record.id), Err(DdnsError::NotFound(_))));
    }

    #[test]
    fn 非法配置被拒绝且不写入() {
        let dir = TempDir::new("invalid");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载");
        let mut bad = spec("坏配置");
        bad.zone.clear();
        assert!(matches!(manager.create(bad), Err(DdnsError::Invalid(_))));
        assert!(manager.list().is_empty());
    }

    #[test]
    fn 全局设置持久化() {
        let dir = TempDir::new("settings");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载");
        manager
            .update_settings(DdnsSettings { webhook_enabled: true })
            .expect("保存设置");
        let reloaded = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("重新加载");
        assert!(reloaded.settings().webhook_enabled);
    }

    #[test]
    fn 域名开关与删除只改配置并持久化() {
        let dir = TempDir::new("domain");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载");
        let mut two = spec("域名");
        two.records[0].domains.push(DomainSpec {
            name: "api".to_string(),
            ..DomainSpec::default()
        });
        let created = manager.create(two).expect("创建");
        let id = created.record.id.clone();

        let target = DomainTarget {
            record: 0,
            name: "web".to_string(),
        };
        let toggled = manager.set_domain_enabled(&id, &target, false).expect("关闭域名");
        assert!(!toggled.record.spec.records[0].domains[0].sync_enabled);

        let removed = manager
            .remove_domain(&id, &DomainTarget { record: 0, name: "api".to_string() })
            .expect("删除域名");
        assert_eq!(removed.record.spec.records[0].domains.len(), 1);

        let reloaded = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("重新加载");
        let view = reloaded.get(&id).expect("查询");
        assert!(!view.record.spec.records[0].domains[0].sync_enabled);
        assert_eq!(view.record.spec.records[0].domains.len(), 1);
    }

    #[test]
    fn 删除最后一个域名被拒绝且不写入() {
        let dir = TempDir::new("last-domain");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载");
        let created = manager.create(spec("唯一")).expect("创建");
        let target = DomainTarget {
            record: 0,
            name: "web".to_string(),
        };
        assert!(matches!(
            manager.remove_domain(&created.record.id, &target),
            Err(DdnsError::Invalid(_))
        ));
        let reloaded = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("重新加载");
        assert_eq!(reloaded.get(&created.record.id).expect("查询").record.spec.records[0].domains.len(), 1);
    }

    #[test]
    fn 状态写盘后重启可恢复_删除任务时清理状态文件() {
        use crate::ddns::model::RecordType;
        use crate::ddns::status::{RecordState, RecordStatus};

        let dir = TempDir::new("status-persist");
        let log_dir = dir.0.join("log");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), log_dir.clone()).expect("加载管理器");
        let view = manager.create(spec("状态测试")).expect("新增任务");
        let id = view.record.id.clone();

        // 模拟一次执行后的状态，并按执行时的方式写盘。
        {
            let mut inner = manager.lock();
            let log_dir = inner.log_dir.clone();
            let entry = &mut inner.entries[0];
            entry.status.ipv4 = "203.0.113.7".to_string();
            entry.status.put_record(RecordStatus {
                fqdn: "web.draw-x.com".to_string(),
                record_type: RecordType::A,
                value: "203.0.113.7".to_string(),
                state: RecordState::Synced,
                message: "已更新记录".to_string(),
                updated_at: 1,
            });
            persist_status(&log_dir, entry);
        }

        // 模拟重启：重新加载后状态应当恢复。
        let reloaded = DdnsManager::load(ConfigStore::new(&dir.0), log_dir.clone()).expect("重新加载");
        let restored = reloaded.get(&id).expect("任务应保留").status;
        assert_eq!(restored.ipv4, "203.0.113.7", "IP 应从磁盘恢复");
        assert_eq!(restored.records.len(), 1, "记录值应从磁盘恢复");
        assert_eq!(restored.records[0].value, "203.0.113.7");

        let path = status_file::status_path(&log_dir, &id).expect("合法 id");
        assert!(path.exists(), "状态应已写入文件");
        reloaded.remove(&id).expect("删除任务");
        assert!(!path.exists(), "删除任务时应清理状态文件");
    }

    #[test]
    fn 无效配置不阻止加载_不能启用_修正后恢复() {
        let dir = TempDir::new("invalid-load");
        // 旧格式：记录没有 domains 字段，校验会失败。
        std::fs::write(
            dir.0.join("ddns.toml"),
            r#"[[tasks.list]]
id = "bad1"
name = "旧格式"
enabled = true
zone = "draw-x.com"
access_key_id = "ak"
access_key_secret = "sk"

[[tasks.list.records]]
content = "{ipv6Addr}"
record_type = "AAAA"
"#,
        )
        .expect("写入测试配置");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("无效配置不应阻止加载");
        let view = manager.get("bad1").expect("任务应保留在列表中");
        assert!(view.config_error.is_some(), "应记录校验错误");
        assert!(!view.running);

        manager.start_enabled();
        assert!(!manager.get("bad1").expect("查询").running, "无效配置不应启动");
        assert!(matches!(manager.set_enabled("bad1", true), Err(DdnsError::Invalid(_))));

        let fixed = manager.update("bad1", spec("已修正")).expect("修正后可以保存");
        assert!(fixed.config_error.is_none(), "修正后错误应清除");
    }

    #[test]
    fn 无法解析的条目不阻止加载_提示且保存时原样保留() {
        let dir = TempDir::new("unparsable");
        // 第一条缺少 id 等必填字段，无法解析为任务；第二条是另一个无法解析的条目。
        std::fs::write(
            dir.0.join("ddns.toml"),
            r#"[[tasks.list]]
name = "没有 id 的任务"
enabled = true

[[tasks.list]]
id = 123
name = "id 类型错误"
"#,
        )
        .expect("写入测试配置");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("无法解析的条目不应阻止加载");
        assert!(manager.list().is_empty(), "无法解析的条目不应进入列表");
        let warnings = manager.warnings();
        assert_eq!(warnings.len(), 2, "两条无法解析的条目都应有提示: {warnings:?}");
        assert!(warnings[0].contains("第 1 个任务"));

        // 新增任务会触发保存，此时无法解析的原始条目必须保留在文件中。
        manager.create(spec("新任务")).expect("新增任务");
        let text = std::fs::read_to_string(dir.0.join("ddns.toml")).expect("读取文件");
        assert!(text.contains("没有 id 的任务"), "原始条目应保留: {text}");
        assert!(text.contains("id 类型错误"), "原始条目应保留: {text}");
        assert!(text.contains("新任务"));
    }

    #[tokio::test]
    async fn 停用任务保留配置() {
        let dir = TempDir::new("toggle");
        let manager = DdnsManager::load(ConfigStore::new(&dir.0), dir.0.join("log")).expect("加载");
        let created = manager
            .create(TaskSpec {
                enabled: true,
                ..spec("开关")
            })
            .expect("创建");
        // 启用时会启动循环，因此测试需要异步运行时；首次延迟较长，测试结束时循环随运行时一起退出。
        let disabled = manager.set_enabled(&created.record.id, false).expect("停用");
        assert!(!disabled.record.spec.enabled);
        assert!(!disabled.running);
        assert_eq!(disabled.record.spec.name, "开关");
    }
}
