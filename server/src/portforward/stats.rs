//! 规则运行统计：流量累计、当前连接数与访问日志环形缓冲。
//!
//! 只依赖标准库与 serde，不依赖其他业务模块。统计对象按规则 id 由管理器持有，
//! 规则重启时保留累计流量，便于页面连续展示。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// 访问日志中一条记录的处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

/// 一条访问日志。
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
    /// 访问日志，新记录在队尾，超出保留条数时从队首丢弃。
    logs: Mutex<VecDeque<AccessLog>>,
}

impl Default for RuleStats {
    /// 所有计数为 0，日志为空。
    fn default() -> Self {
        Self {
            upload: AtomicU64::new(0),
            download: AtomicU64::new(0),
            tcp_connections: Arc::new(AtomicUsize::new(0)),
            udp_sessions: Arc::new(AtomicUsize::new(0)),
            logs: Mutex::new(VecDeque::new()),
        }
    }
}

impl RuleStats {
    /// 追加一条访问日志，最多保留 `max` 条。`max` 为 0 时不保存任何日志。
    pub fn push_log(&self, entry: AccessLog, max: usize) {
        if max == 0 {
            return;
        }
        let mut logs = self.logs.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while logs.len() >= max {
            logs.pop_front();
        }
        logs.push_back(entry);
    }

    /// 返回当前保存的全部访问日志，最新的在前。
    pub fn logs(&self) -> Vec<AccessLog> {
        let logs = self.logs.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        logs.iter().rev().cloned().collect()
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
}
