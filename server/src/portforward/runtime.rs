//! 单条规则的运行期上下文。
//!
//! 管理器在启动规则时创建一个 [`RuleContext`]，并以 `Arc` 共享给该规则的所有监听与连接任务。
//! 它把运行所需的全部只读信息（计划、过滤器、限速器、统计、全局限制、停止信号）集中在一起，
//! 使 tcp / udp 模块只需依赖这一个类型，而不必认识管理器或配置文件。

use std::sync::Arc;

use tokio::sync::watch;

use crate::netutil::ip_filter::IpFilter;
use super::limit::{GlobalLimits, RateLimiter};
use super::model::Plan;
use super::stats::{AccessLog, RuleStats};

/// 单条规则的运行上下文。创建后只读，可变状态都在 `stats` 与 `global` 的原子计数中。
pub struct RuleContext {
    /// 规则 id，仅用于日志输出。
    pub rule_id: String,
    /// 转发计划：转发类型、监听地址、端口对应关系、目标主机。
    pub plan: Plan,
    /// 来源 IP 过滤器。
    pub filter: IpFilter,
    /// 规则级 TCP 最大并发连接数。
    pub max_tcp_connections: usize,
    /// 访问日志保留条数。
    pub access_log_max: usize,
    /// 单连接限速（KB/s），0 表示不限速。每个连接会按此值各自创建限速器。
    pub conn_limit_kbps: u32,
    /// 规则级上行限速器，所有连接共享；None 表示不限速。
    pub rule_upload_limit: Option<RateLimiter>,
    /// 规则级下行限速器，所有连接共享；None 表示不限速。
    pub rule_download_limit: Option<RateLimiter>,
    /// 规则的运行统计，与管理器共享。
    pub stats: Arc<RuleStats>,
    /// 全局限制状态（全局连接计数、单 IP 计数、设置快照），所有规则共享。
    pub global: Arc<GlobalLimits>,
    /// 停止信号接收端。值变为 true（或发送端被丢弃）时，所有监听与连接任务应尽快退出。
    pub stop: watch::Receiver<bool>,
}

impl RuleContext {
    /// 为一个新连接创建单连接限速器（上行、下行各一个）。限速为 0 时两者都为 None。
    pub fn new_conn_limiters(&self) -> (Option<RateLimiter>, Option<RateLimiter>) {
        (
            RateLimiter::from_kbps(self.conn_limit_kbps),
            RateLimiter::from_kbps(self.conn_limit_kbps),
        )
    }

    /// 追加访问日志，保留条数由规则配置决定。
    pub fn record(&self, entry: AccessLog) {
        self.stats.push_log(entry, self.access_log_max);
    }
}

/// 等待停止信号。信号为 true 或发送端已丢弃时返回。
///
/// 每个需要响应停止的任务都应持有自己的 `Receiver` 副本，并在 `select!` 中调用本函数。
pub async fn wait_stop(stop: &mut watch::Receiver<bool>) {
    loop {
        if *stop.borrow() {
            return;
        }
        if stop.changed().await.is_err() {
            return;
        }
    }
}
