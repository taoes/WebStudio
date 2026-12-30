//! 采样历史：固定容量的环形缓冲，每条样本带递增序号，前端可用序号做增量拉取。

use std::collections::VecDeque;

use serde::Serialize;

/// 当前 Unix 时间戳，毫秒。系统时间早于 1970 年时返回 0。
pub fn unix_millis_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 一次采样的结果。字段单位见各自注释。
#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    /// 序号，从 1 开始严格递增，由 [`History::push`] 分配。前端据此只拉取新样本。
    pub seq: u64,
    /// 采样时间，Unix 毫秒。
    pub time_ms: i64,
    /// 系统 CPU 使用率，百分比（0~100）。
    pub cpu_system: f32,
    /// 本进程 CPU 使用率，百分比（0~100），已按 CPU 核心数归一化。
    pub cpu_process: f32,
    /// 系统已用内存，字节。
    pub mem_used: u64,
    /// 系统总内存，字节。
    pub mem_total: u64,
    /// 下行速率，字节/秒，统计所有非回环网卡。
    pub net_down_bps: u64,
    /// 上行速率，字节/秒，统计所有非回环网卡。
    pub net_up_bps: u64,
    /// 累计接收字节数（自系统启动起），所有非回环网卡之和。
    pub net_rx_total: u64,
    /// 累计发送字节数（自系统启动起），所有非回环网卡之和。
    pub net_tx_total: u64,
}

/// 固定容量的采样历史。容量满后丢弃最旧的样本。
#[derive(Debug)]
pub struct History {
    /// 按时间从旧到新排列的样本。
    items: VecDeque<Sample>,
    /// 最多保留的样本数。
    capacity: usize,
    /// 下一个分配的序号。
    next_seq: u64,
}

impl History {
    /// 创建容量为 `capacity` 的历史；容量至少为 1。
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            items: VecDeque::with_capacity(capacity),
            capacity,
            next_seq: 1,
        }
    }

    /// 追加一条样本，分配序号并返回它。超出容量时丢弃最旧的样本。
    pub fn push(&mut self, mut sample: Sample) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        sample.seq = seq;
        if self.items.len() == self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(sample);
        seq
    }

    /// 返回序号大于 `after` 的样本（按时间从旧到新）；`after` 为 None 时返回全部。
    /// 若调用方持有的序号已被淘汰，则返回当前保留的全部样本，调用方自然衔接即可。
    pub fn since(&self, after: Option<u64>) -> Vec<Sample> {
        self.items
            .iter()
            .filter(|sample| after.is_none_or(|seq| sample.seq > seq))
            .cloned()
            .collect()
    }

    /// 最新一条样本，没有任何样本时为 None。
    pub fn latest(&self) -> Option<Sample> {
        self.items.back().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一条只关心序号以外字段为零的样本。
    fn blank() -> Sample {
        Sample {
            seq: 0,
            time_ms: 0,
            cpu_system: 0.0,
            cpu_process: 0.0,
            mem_used: 0,
            mem_total: 0,
            net_down_bps: 0,
            net_up_bps: 0,
            net_rx_total: 0,
            net_tx_total: 0,
        }
    }

    #[test]
    fn 序号从1递增() {
        let mut history = History::new(10);
        assert_eq!(history.push(blank()), 1);
        assert_eq!(history.push(blank()), 2);
        assert_eq!(history.latest().map(|s| s.seq), Some(2));
    }

    #[test]
    fn 超出容量时丢弃最旧样本() {
        let mut history = History::new(3);
        for _ in 0..5 {
            history.push(blank());
        }
        let seqs: Vec<u64> = history.since(None).iter().map(|s| s.seq).collect();
        assert_eq!(seqs, vec![3, 4, 5]);
    }

    #[test]
    fn 增量拉取只返回新样本() {
        let mut history = History::new(10);
        for _ in 0..4 {
            history.push(blank());
        }
        let seqs: Vec<u64> = history.since(Some(2)).iter().map(|s| s.seq).collect();
        assert_eq!(seqs, vec![3, 4]);
        assert!(history.since(Some(4)).is_empty());
    }

    #[test]
    fn 空历史没有最新样本() {
        let history = History::new(5);
        assert!(history.latest().is_none());
        assert!(history.since(None).is_empty());
    }
}
