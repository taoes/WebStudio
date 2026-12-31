//! 运行统计与访问日志（仅保存在内存中，不持久化）。
//!
//! - [`RuleStats`]：流量字节数、请求数与处理中请求数，全部为原子计数，数据面可无锁更新。
//! - [`AccessLog`] 与 [`LogBuffer`]：每条规则保留最近若干条访问记录的环形缓冲。
//! - [`ActiveGuard`]：处理中计数的 RAII 守卫，随响应体一起释放，保证长下载期间计数准确。
//!
//! 本模块不依赖任何业务模块，只依赖标准库与 serde。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;

/// 每条规则保留的访问日志条数上限。超出后丢弃最旧的记录。
pub const LOG_CAPACITY: usize = 200;

/// 单条规则的累计统计。
#[derive(Debug, Default)]
pub struct RuleStats {
    /// 累计上行字节数（客户端 → 后端，即请求体）。
    upload: AtomicU64,
    /// 累计下行字节数（后端 → 客户端，即响应体）。
    download: AtomicU64,
    /// 累计请求数。
    requests: AtomicU64,
    /// 当前处理中的请求数（响应体发送完毕后才减少）。
    active: AtomicU64,
}

/// 统计快照，用于接口响应。
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
pub struct StatsView {
    /// 累计上行字节数。
    pub upload_bytes: u64,
    /// 累计下行字节数。
    pub download_bytes: u64,
    /// 累计请求数。
    pub requests: u64,
    /// 当前处理中的请求数。
    pub active: u64,
}

impl RuleStats {
    /// 记录一次上行数据。
    pub fn add_upload(&self, bytes: u64) {
        self.upload.fetch_add(bytes, Ordering::Relaxed);
    }

    /// 记录一次下行数据。
    pub fn add_download(&self, bytes: u64) {
        self.download.fetch_add(bytes, Ordering::Relaxed);
    }

    /// 记录一个新请求，并返回覆盖其生命周期的守卫。
    ///
    /// 守卫被丢弃时减少处理中计数，因此应当把守卫移入响应体流中，而不是在返回响应头时就丢弃。
    pub fn begin_request(self: &Arc<Self>) -> ActiveGuard {
        self.requests.fetch_add(1, Ordering::Relaxed);
        self.active.fetch_add(1, Ordering::Relaxed);
        ActiveGuard { stats: self.clone() }
    }

    /// 返回当前统计的快照。
    pub fn view(&self) -> StatsView {
        StatsView {
            upload_bytes: self.upload.load(Ordering::Relaxed),
            download_bytes: self.download.load(Ordering::Relaxed),
            requests: self.requests.load(Ordering::Relaxed),
            active: self.active.load(Ordering::Relaxed),
        }
    }
}

/// 处理中请求计数的守卫。丢弃时把 `active` 减一。
pub struct ActiveGuard {
    /// 对应规则的统计，守卫持有引用以便丢弃时递减。
    stats: Arc<RuleStats>,
}

impl Drop for ActiveGuard {
    /// 请求结束（响应体发完或连接中断）时递减处理中计数。
    fn drop(&mut self) {
        self.stats.active.fetch_sub(1, Ordering::Relaxed);
    }
}

/// 一条访问日志。时间为 Unix 秒。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AccessLog {
    /// 请求到达时间（Unix 秒）。
    pub time: i64,
    /// 客户端 IP。
    pub client_ip: String,
    /// 请求方法。
    pub method: String,
    /// 请求的 Host（访问的前端域名）。
    pub host: String,
    /// 请求路径与查询串。
    pub path: String,
    /// 返回给客户端的状态码。
    pub status: u16,
    /// 转发到的后端地址；未转发（如 403、404）时为空串。
    pub backend: String,
    /// 处理耗时（毫秒，到响应头为止）。
    pub duration_ms: u64,
    /// 所属规则 id。
    pub rule_id: String,
    /// 命中的子规则 id；默认规则或未命中时为空串。
    pub sub_rule_id: String,
    /// 命中的子规则名称，便于界面展示。
    pub sub_rule_name: String,
}

/// 单条规则的访问日志环形缓冲，最新的记录在前。
#[derive(Debug, Default)]
pub struct LogBuffer {
    /// 日志队列，队首为最新记录。
    entries: Mutex<VecDeque<AccessLog>>,
}

impl LogBuffer {
    /// 追加一条日志，超过容量时丢弃最旧的一条。
    pub fn push(&self, entry: AccessLog) {
        let mut entries = self.lock();
        entries.push_front(entry);
        entries.truncate(LOG_CAPACITY);
    }

    /// 返回全部日志的副本，最新的在前。
    pub fn list(&self) -> Vec<AccessLog> {
        self.lock().iter().cloned().collect()
    }

    /// 获取内部队列的锁。锁中毒时仍然使用内部数据，避免一次 panic 之后日志永远不可读。
    fn lock(&self) -> MutexGuard<'_, VecDeque<AccessLog>> {
        self.entries.lock().unwrap_or_else(|err| err.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一条测试用日志，时间戳用于区分先后。
    fn entry(time: i64) -> AccessLog {
        AccessLog {
            time,
            client_ip: "127.0.0.1".to_string(),
            method: "GET".to_string(),
            host: "a.example.com".to_string(),
            path: "/".to_string(),
            status: 200,
            backend: String::new(),
            duration_ms: 1,
            rule_id: "r".to_string(),
            sub_rule_id: String::new(),
            sub_rule_name: String::new(),
        }
    }

    #[test]
    fn 守卫丢弃后处理中计数归零_请求数保留() {
        let stats = Arc::new(RuleStats::default());
        let guard = stats.begin_request();
        assert_eq!(stats.view().active, 1);
        drop(guard);
        let view = stats.view();
        assert_eq!(view.active, 0);
        assert_eq!(view.requests, 1);
    }

    #[test]
    fn 日志环形缓冲最新在前且有上限() {
        let buffer = LogBuffer::default();
        for time in 0..(LOG_CAPACITY as i64 + 5) {
            buffer.push(entry(time));
        }
        let list = buffer.list();
        assert_eq!(list.len(), LOG_CAPACITY);
        assert_eq!(list[0].time, LOG_CAPACITY as i64 + 4, "最新记录应在最前");
    }
}
