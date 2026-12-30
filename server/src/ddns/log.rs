//! 同步日志：记录每次执行中真正调用了服务商接口（含失败）的结果，供界面按任务查看。
//!
//! 持久化方式：每个任务一个 JSONL 文件（每行一条日志），位于 `<日志目录>/ddns/<任务id>.jsonl`。
//!
//! - 写入：每条日志追加一行，写入后立即落盘到操作系统；
//! - 读取：服务启动时读回文件，只保留最近 [`LOG_CAPACITY`] 条在内存中；
//! - 截断：文件行数超过 [`COMPACT_LINES`] 时，只保留最近 [`LOG_CAPACITY`] 条并原子替换文件，
//!   避免文件无限增长；
//! - 删除：删除任务时同时删除其日志文件；
//! - 损坏的行会被跳过并记录警告，不影响其余日志与服务启动。
//!
//! 未发生任何更新、也没有错误的定时检测不写日志，否则每次检测都会挤占有用的记录。

use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::status::{RecordStatus, WebhookState};

/// 每个任务保留的日志条数上限（内存与截断后的文件都按此保留）。
pub const LOG_CAPACITY: usize = 200;

/// 文件行数达到该值时执行截断，即最多保留两倍容量的历史行，摊销重写成本。
pub const COMPACT_LINES: usize = LOG_CAPACITY * 2;

/// 日志文件所在的子目录名（位于日志根目录下）。
const SUBDIR: &str = "ddns";

/// 触发本次执行的来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogTrigger {
    /// 定时检测触发。
    Auto,
    /// 任务级“手动同步”触发。
    Manual,
    /// 域名级“手动执行”触发。
    Domain,
}

/// 一条同步日志。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncLog {
    /// 执行时间（Unix 秒）。
    pub time: i64,
    /// 触发来源。
    pub trigger: LogTrigger,
    /// 本次获取到的 IPv4，未获取或未使用时为空。
    pub ipv4: String,
    /// 本次获取到的 IPv6，未获取或未使用时为空。
    pub ipv6: String,
    /// 本次调用了服务商接口的域名结果（成功与失败都包含）。
    pub records: Vec<RecordStatus>,
    /// 本次执行的错误说明，成功时为空。
    pub error: String,
    /// Webhook 结果。
    pub webhook_state: WebhookState,
    /// Webhook 结果说明。
    pub webhook_message: String,
}

/// 单个任务的日志：内存中的最近若干条，以及对应的日志文件。
#[derive(Debug, Default)]
pub struct SyncLogBook {
    /// 内存中的日志，按写入顺序排列，队首最早。
    items: VecDeque<SyncLog>,
    /// 日志文件路径；为 None 时只保存在内存中（任务 id 不能安全地用作文件名时）。
    path: Option<PathBuf>,
    /// 文件当前的行数，达到 [`COMPACT_LINES`] 时截断。
    disk_lines: usize,
}

impl SyncLogBook {
    /// 打开某个任务的日志：读取文件中的历史记录，只保留最近 [`LOG_CAPACITY`] 条在内存中。
    ///
    /// 文件不存在视为没有历史；读取失败或个别行损坏时记录警告并继续，不让服务启动失败。
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut book = Self {
            path,
            ..Self::default()
        };
        let Some(path) = book.path.clone() else {
            return book;
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                for line in text.lines().filter(|line| !line.trim().is_empty()) {
                    match serde_json::from_str::<SyncLog>(line) {
                        Ok(log) => {
                            book.disk_lines += 1;
                            book.push_memory(log);
                        }
                        Err(err) => {
                            tracing::warn!(file = %path.display(), error = %err, "跳过无法解析的同步日志行");
                        }
                    }
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => {
                tracing::warn!(file = %path.display(), error = %err, "读取同步日志失败，本任务从空日志开始");
            }
        }
        book
    }

    /// 记录一条新日志：写入内存，并追加到文件；文件行数达到上限时截断。
    ///
    /// 写文件失败只记录警告，日志仍保留在内存中，不影响同步本身。
    pub fn record(&mut self, log: SyncLog) {
        self.push_memory(log.clone());
        let Some(path) = self.path.clone() else {
            return;
        };
        if self.disk_lines >= COMPACT_LINES {
            // 重写文件时内存中已包含本条日志，因此重写后的行数即为内存中的条数。
            match rewrite(&path, self.items.iter()) {
                Ok(()) => self.disk_lines = self.items.len(),
                Err(err) => tracing::warn!(file = %path.display(), error = %err, "截断同步日志失败"),
            }
        } else {
            match append(&path, &log) {
                Ok(()) => self.disk_lines += 1,
                Err(err) => tracing::warn!(file = %path.display(), error = %err, "写入同步日志失败"),
            }
        }
    }

    /// 按时间从新到旧返回内存中的全部日志。
    pub fn newest_first(&self) -> Vec<SyncLog> {
        self.items.iter().rev().cloned().collect()
    }

    /// 删除日志文件，用于删除任务时。文件不存在视为已删除。
    pub fn discard(&self) {
        let Some(path) = &self.path else {
            return;
        };
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => tracing::warn!(file = %path.display(), error = %err, "删除同步日志文件失败"),
        }
    }

    /// 只写入内存，超出容量时丢弃最早的日志。
    fn push_memory(&mut self, log: SyncLog) {
        if self.items.len() >= LOG_CAPACITY {
            self.items.pop_front();
        }
        self.items.push_back(log);
    }
}

/// 计算某个任务的日志文件路径：`<日志目录>/ddns/<任务id>.jsonl`。
///
/// 任务 id 由服务端生成，但配置文件可以手工编辑，因此只接受字母、数字、`-` 与 `_`，
/// 其余情况返回 None，日志退化为仅内存保存，避免路径穿越。
pub fn log_path(log_dir: &Path, task_id: &str) -> Option<PathBuf> {
    task_file(log_dir, task_id, "jsonl")
}

/// 计算任务在 `ddns/` 子目录下的文件路径：`<日志目录>/ddns/<任务id>.<扩展名>`。
///
/// 任务 id 只接受字母、数字、`-` 与 `_`，其余情况返回 None，避免路径穿越。
/// 日志与运行状态共用此规则，保证两类文件的命名一致。
pub fn task_file(log_dir: &Path, task_id: &str, extension: &str) -> Option<PathBuf> {
    let safe = !task_id.is_empty()
        && task_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    safe.then(|| log_dir.join(SUBDIR).join(format!("{task_id}.{extension}")))
}

/// 追加一行日志。目录不存在时先创建。
fn append(path: &Path, log: &SyncLog) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let line = serde_json::to_string(log).map_err(std::io::Error::other)?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{line}")
}

/// 用给定的日志整体替换文件内容：先写临时文件，再原子重命名，避免写到一半时丢失历史。
fn rewrite<'a>(path: &Path, logs: impl Iterator<Item = &'a SyncLog>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("jsonl.tmp");
    {
        let mut file = std::fs::File::create(&tmp)?;
        for log in logs {
            let line = serde_json::to_string(log).map_err(std::io::Error::other)?;
            writeln!(file, "{line}")?;
        }
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddns::model::RecordType;
    use crate::ddns::status::RecordState;

    /// 测试用临时目录，结束时删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-log-{tag}-{}", std::process::id()));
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

    /// 构造一条带时间的日志，测试顺序、容量与持久化。
    fn log_at(time: i64) -> SyncLog {
        SyncLog {
            time,
            trigger: LogTrigger::Manual,
            ipv4: String::new(),
            ipv6: "2408::1".to_string(),
            records: vec![RecordStatus {
                fqdn: "web.draw-x.com".to_string(),
                record_type: RecordType::Aaaa,
                value: "2408::1".to_string(),
                state: RecordState::Synced,
                message: String::new(),
                updated_at: time,
            }],
            error: String::new(),
            webhook_state: WebhookState::None,
            webhook_message: String::new(),
        }
    }

    #[test]
    fn 新日志在前_超出容量丢弃最早() {
        let mut book = SyncLogBook::default();
        for time in 0..(LOG_CAPACITY as i64 + 5) {
            book.record(log_at(time));
        }
        let logs = book.newest_first();
        assert_eq!(logs.len(), LOG_CAPACITY);
        assert_eq!(logs[0].time, LOG_CAPACITY as i64 + 4);
        assert_eq!(logs[LOG_CAPACITY - 1].time, 5);
    }

    #[test]
    fn 重启后从文件恢复_内容一致() {
        let dir = TempDir::new("restore");
        let path = log_path(&dir.0, "task1").expect("合法 id");
        let mut book = SyncLogBook::open(Some(path.clone()));
        for time in 0..3 {
            book.record(log_at(time));
        }
        let before = book.newest_first();

        // 模拟重启：重新打开同一个文件。
        let reopened = SyncLogBook::open(Some(path));
        assert_eq!(reopened.newest_first(), before);
    }

    #[test]
    fn 超过上限时截断文件并保留最近的记录() {
        let dir = TempDir::new("compact");
        let path = log_path(&dir.0, "task2").expect("合法 id");
        let mut book = SyncLogBook::open(Some(path.clone()));
        let total = COMPACT_LINES as i64 + 10;
        for time in 0..total {
            book.record(log_at(time));
        }
        let text = std::fs::read_to_string(&path).expect("读取文件");
        assert!(text.lines().count() <= COMPACT_LINES, "文件行数应被截断");

        let reopened = SyncLogBook::open(Some(path));
        let logs = reopened.newest_first();
        assert_eq!(logs.len(), LOG_CAPACITY);
        assert_eq!(logs[0].time, total - 1, "最新的一条必须保留");
    }

    #[test]
    fn 损坏的行被跳过() {
        let dir = TempDir::new("corrupt");
        let path = log_path(&dir.0, "task3").expect("合法 id");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let good = serde_json::to_string(&log_at(7)).unwrap();
        std::fs::write(&path, format!("not json\n{good}\n")).unwrap();

        let book = SyncLogBook::open(Some(path));
        let logs = book.newest_first();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].time, 7);
    }

    #[test]
    fn 删除文件() {
        let dir = TempDir::new("discard");
        let path = log_path(&dir.0, "task4").expect("合法 id");
        let mut book = SyncLogBook::open(Some(path.clone()));
        book.record(log_at(1));
        assert!(path.exists());
        book.discard();
        assert!(!path.exists());
    }

    #[test]
    fn 不安全的任务id不落盘() {
        let dir = TempDir::new("unsafe");
        assert!(log_path(&dir.0, "../etc").is_none());
        assert!(log_path(&dir.0, "").is_none());
        assert!(log_path(&dir.0, "abc-123_x").is_some());
    }
}
