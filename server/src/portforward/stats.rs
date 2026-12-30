//! 规则运行统计：流量累计、当前连接数与访问日志（内存环形缓冲，并同步追加到磁盘）。
//!
//! 统计对象按规则 id 由管理器持有，规则重启时保留累计流量与最近的访问日志，便于页面连续展示。
//! 访问日志的磁盘格式见 [`super::access_file`]。

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::access_file;
use super::stats_file::Totals;

/// 访问日志中一条记录的处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogResult {
    /// 连接正常建立并结束（或 UDP 会话正常回收）。
    Ok,
    /// 来源 IP 被黑白名单拒绝。
    RejectedIp,
    /// 命中连接数上限（全局、规则或单 IP）而被拒绝。
    RejectedLimit,
    /// 连接目标失败（超时或被拒绝）。
    ConnectFailed,
}

/// 一条访问日志。磁盘上以 JSON 行保存，协议字段在读取时映射回 `tcp` / `udp`。
#[derive(Debug, Clone, Serialize)]
pub struct AccessLog {
    /// 记录产生的时间，Unix 秒。
    pub time: u64,
    /// 协议，`tcp` 或 `udp`。
    pub protocol: &'static str,
    /// 客户端地址，形如 `1.2.3.4:5678`。
    pub client: String,
    /// 目标地址，形如 `example.com:8080`。
    pub target: String,
    /// 上行字节数（客户端到目标）。
    pub upload: u64,
    /// 下行字节数（目标到客户端）。
    pub download: u64,
    /// 持续时间，毫秒。被拒绝的连接为 0。
    pub duration_ms: u64,
    /// 处理结果。
    pub result: LogResult,
}

impl AccessLog {
    /// 构造一条被拒绝或连接失败的记录，流量与耗时均为 0。
    pub fn rejected(protocol: &'static str, client: String, target: String, result: LogResult) -> Self {
        Self {
            time: now_unix(),
            protocol,
            client,
            target,
            upload: 0,
            download: 0,
            duration_ms: 0,
            result,
        }
    }
}

/// 当前 Unix 时间（秒）。系统时钟早于 1970 年时返回 0。
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// 单条规则的运行统计。所有字段都可以跨线程并发更新。
pub struct RuleStats {
    /// 上行累计字节数（客户端到目标）。
    pub upload: AtomicU64,
    /// 下行累计字节数（目标到客户端）。
    pub download: AtomicU64,
    /// 当前活跃 TCP 连接数，同时作为规则级连接上限的计数器。
    pub tcp_connections: Arc<AtomicUsize>,
    /// 当前活跃 UDP 会话数，仅用于展示。
    pub udp_sessions: Arc<AtomicUsize>,
    /// 访问日志：内存缓冲与磁盘文件，二者在同一把锁内更新。
    journal: Mutex<Journal>,
}

/// 访问日志的内存缓冲与磁盘文件。
#[derive(Default)]
struct Journal {
    /// 内存中的最近记录，新记录在队尾，超出保留条数时从队首丢弃。
    logs: VecDeque<AccessLog>,
    /// 磁盘文件路径；None 表示只保存在内存中（规则 id 不合法时）。
    file: Option<PathBuf>,
    /// 文件当前的行数（含损坏行），超过保留条数的两倍时整体截断。
    lines: usize,
}

impl Default for RuleStats {
    /// 所有计数为 0，日志为空。
    fn default() -> Self {
        Self {
            upload: AtomicU64::new(0),
            download: AtomicU64::new(0),
            tcp_connections: Arc::new(AtomicUsize::new(0)),
            udp_sessions: Arc::new(AtomicUsize::new(0)),
            journal: Mutex::new(Journal::default()),
        }
    }
}

impl RuleStats {
    /// 绑定访问日志文件并读回最近 `max` 条，仅在创建或加载规则时调用一次。
    ///
    /// `path` 为 None 时只使用内存。文件不存在或损坏时从空开始，不影响规则运行。
    pub fn attach_logs(&self, path: Option<PathBuf>, max: usize) {
        let (logs, lines) = match &path {
            Some(file) => access_file::load(file, max),
            None => (VecDeque::new(), 0),
        };
        let mut journal = self.journal();
        journal.logs = logs;
        journal.file = path;
        journal.lines = lines;
    }

    /// 追加一条访问日志，内存最多保留 `max` 条，同时追加到磁盘文件。
    ///
    /// 文件行数超过 `max` 的两倍时，用内存中的最近记录整体重写，避免文件无限增长。
    /// `max` 为 0 时不保存任何日志。写盘失败只记录警告，内存中的记录仍然保留。
    pub fn push_log(&self, entry: AccessLog, max: usize) {
        if max == 0 {
            return;
        }
        let mut journal = self.journal();
        let Journal { logs, file, lines } = &mut *journal;
        while logs.len() >= max {
            logs.pop_front();
        }
        if let Some(path) = file.as_deref() {
            match access_file::append(path, &entry) {
                Ok(()) => *lines += 1,
                Err(err) => tracing::warn!(file = %path.display(), error = %err, "写入端口转发访问日志失败"),
            }
        }
        logs.push_back(entry);
        if let Some(path) = file.as_deref()
            && *lines > max * 2
        {
            match access_file::rewrite(path, logs.iter()) {
                Ok(()) => *lines = logs.len(),
                Err(err) => tracing::warn!(file = %path.display(), error = %err, "截断端口转发访问日志失败"),
            }
        }
    }

    /// 返回当前保存的全部访问日志，最新的在前。
    pub fn logs(&self) -> Vec<AccessLog> {
        let journal = self.journal();
        journal.logs.iter().rev().cloned().collect()
    }

    /// 获取日志锁。中毒时仍继续使用内部数据：日志只是展示用途，不应因某个线程 panic 而不可用。
    fn journal(&self) -> std::sync::MutexGuard<'_, Journal> {
        self.journal.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 恢复持久化的累计流量，仅在规则加载时调用一次。
    pub fn restore(&self, totals: Totals) {
        self.upload.store(totals.upload, Ordering::Relaxed);
        self.download.store(totals.download, Ordering::Relaxed);
    }

    /// 返回当前累计流量的快照，用于判断是否需要写盘。
    pub fn totals(&self) -> Totals {
        Totals {
            upload: self.upload_total(),
            download: self.download_total(),
        }
    }

    /// 读取上行累计字节数。
    pub fn upload_total(&self) -> u64 {
        self.upload.load(Ordering::Relaxed)
    }

    /// 读取下行累计字节数。
    pub fn download_total(&self) -> u64 {
        self.download.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(client: &str) -> AccessLog {
        AccessLog::rejected("tcp", client.to_string(), "t:1".to_string(), LogResult::RejectedIp)
    }

    #[test]
    fn 日志只保留最近的若干条_最新在前() {
        let stats = RuleStats::default();
        stats.push_log(entry("a"), 2);
        stats.push_log(entry("b"), 2);
        stats.push_log(entry("c"), 2);
        let clients: Vec<String> = stats.logs().into_iter().map(|log| log.client).collect();
        assert_eq!(clients, vec!["c", "b"]);
    }

    #[test]
    fn 保留条数为零时不保存日志() {
        let stats = RuleStats::default();
        stats.push_log(entry("a"), 0);
        assert!(stats.logs().is_empty());
    }

    /// 测试用临时目录，结束时删除。
    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn 访问日志写盘后重启可恢复_超过两倍时截断文件() {
        let dir = TempDir(std::env::temp_dir().join(format!("webstudio-journal-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&dir.0);
        let path = access_file::access_path(&dir.0, "rule-j").expect("合法 id");

        let stats = RuleStats::default();
        stats.attach_logs(Some(path.clone()), 2);
        for name in ["a", "b", "c", "d", "e"] {
            stats.push_log(entry(name), 2);
        }
        // 内存只保留最近两条，最新的在前。
        let names: Vec<String> = stats.logs().into_iter().map(|log| log.client).collect();
        assert_eq!(names, ["e", "d"]);
        // 五次追加超过 2*2=4 行，应已截断为内存中的两条。
        let lines = std::fs::read_to_string(&path).expect("读取").lines().count();
        assert!(lines <= 4, "文件行数应被截断，实际 {lines}");

        // 模拟重启：重新绑定同一文件，应恢复最近的两条。
        let reloaded = RuleStats::default();
        reloaded.attach_logs(Some(path.clone()), 2);
        let names: Vec<String> = reloaded.logs().into_iter().map(|log| log.client).collect();
        assert_eq!(names, ["e", "d"], "重启后应恢复最近的日志");
    }

    #[test]
    fn 未绑定文件时只保存在内存() {
        let stats = RuleStats::default();
        stats.attach_logs(None, 3);
        stats.push_log(entry("a"), 3);
        assert_eq!(stats.logs().len(), 1);
    }
}
