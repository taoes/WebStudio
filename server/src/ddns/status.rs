//! 运行时状态：当前 IP、各域名的同步结果与时间、Webhook 结果。
//!
//! 状态只保存在内存中，与持久化的配置分开；服务重启后从“未执行”开始，
//! 第一次执行时所有记录都会同步一次。配置被修改后，状态会被重置。

use serde::{Deserialize, Serialize};

use super::model::RecordType;

/// 单个域名的同步状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordState {
    /// 本次已更新为最新值。
    Synced,
    /// 服务商上的值已经是最新，无需修改。
    Unchanged,
    /// 更新失败，下一轮检测会重试。
    Failed,
    /// 无法执行（如获取 IP 失败），等待条件恢复。
    Paused,
    /// 尚未执行过。
    Waiting,
}

/// 某个域名（按完整域名 + 类型唯一）的状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordStatus {
    /// 完整域名。
    pub fqdn: String,
    /// 记录类型。
    pub record_type: RecordType,
    /// 最近一次渲染出的记录值，用于判断值是否变化。
    pub value: String,
    /// 同步状态。
    pub state: RecordState,
    /// 面向用户的说明，如失败原因。
    pub message: String,
    /// 状态更新时间（Unix 秒）。
    pub updated_at: i64,
}

/// Webhook 的最近结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookState {
    /// 尚未触发过。
    #[default]
    None,
    /// 最近一次发送成功。
    Success,
    /// 最近一次发送失败。
    Failed,
    /// 最近一次因变量缺失而跳过。
    Skipped,
}

/// 任务的运行时状态。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskStatus {
    /// 最近获取到的 IPv4，获取失败或未使用时为空。
    pub ipv4: String,
    /// 最近获取到的 IPv6，获取失败或未使用时为空。
    pub ipv6: String,
    /// 最近一次真正调用服务商接口的时间（Unix 秒），0 表示从未同步。
    pub last_sync_time: i64,
    /// 最近一次执行的时间（Unix 秒），含未发生更新的检测。
    pub last_work_time: i64,
    /// 最近一次执行的错误说明，成功时为空。
    pub last_error: String,
    /// 各域名的状态。
    pub records: Vec<RecordStatus>,
    /// Webhook 最近结果。
    pub webhook_state: WebhookState,
    /// Webhook 最近结果的说明。
    pub webhook_message: String,
}

impl TaskStatus {
    /// 查找某个域名与类型的状态。
    pub fn record(&self, fqdn: &str, record_type: RecordType) -> Option<&RecordStatus> {
        self.records
            .iter()
            .find(|status| status.fqdn == fqdn && status.record_type == record_type)
    }

    /// 写入某个域名的状态：存在则替换，不存在则追加。
    pub fn put_record(&mut self, status: RecordStatus) {
        match self
            .records
            .iter_mut()
            .find(|known| known.fqdn == status.fqdn && known.record_type == status.record_type)
        {
            Some(known) => *known = status,
            None => self.records.push(status),
        }
    }
}
