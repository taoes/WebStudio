//! 采样器：后台每隔 [`SAMPLE_INTERVAL`] 采集一次系统与本进程指标，写入 [`History`]。
//!
//! sysinfo 的刷新是阻塞调用，因此采样放在 `spawn_blocking` 中执行，不占用异步工作线程。
//! 对外只暴露 [`SysMonitor::snapshot`] 读取结果，采样与读取通过同一把互斥锁串行化。

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{Networks, Pid, ProcessesToUpdate, System};
use tokio::task::JoinHandle;

use super::history::{History, Sample, unix_millis_now};

/// 采样间隔。前端自动刷新也使用同样的间隔。
pub const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);

/// 历史保留的样本数：2 秒一条，共 900 条，约 30 分钟。
pub const HISTORY_CAPACITY: usize = 900;

/// 回环网卡名前缀。回环流量不代表真实网络，统计速率与总量时忽略。
const LOOPBACK_PREFIX: &str = "lo";

/// 本进程的运行信息，每次采样时刷新。
#[derive(Debug, Clone, Default, Serialize)]
pub struct ProcessInfo {
    /// 进程 ID。
    pub pid: u32,
    /// 进程启动时间，Unix 秒。无法读取时为 0。
    pub start_time_secs: u64,
    /// 已打开的文件句柄数（近似值，读取 `/dev/fd` 得到，包含 sockets）。
    pub open_handles: usize,
    /// Tokio 运行时中存活的异步任务数，即前端所称的“协程数”。
    pub runtime_tasks: usize,
    /// Tokio 运行时的工作线程数。
    pub runtime_workers: usize,
    /// 常驻内存（RSS），字节。
    pub memory: u64,
    /// 虚拟内存，字节。
    pub virtual_memory: u64,
    /// CPU 核心数，用于把进程 CPU 归一化到 0~100%。
    pub cpu_count: usize,
    /// 运行环境：`host` 为真实宿主机，`docker` 为容器内运行。
    /// 容器内读取到的 CPU、内存、网卡数据口径与宿主机不同，前端需要提示。
    pub runtime_env: RuntimeEnv,
}

/// 服务运行环境。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeEnv {
    /// 真实宿主机（或虚拟机），系统指标即整机数据。
    #[default]
    Host,
    /// 运行在容器（Docker、Podman、containerd / Kubernetes）内。
    Docker,
}

/// 一次读取的结果：最新样本、增量样本与进程信息。
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    /// 最新样本，尚未采样时为 None。
    pub latest: Option<Sample>,
    /// 序号大于请求 `since` 的样本，按时间从旧到新。
    pub samples: Vec<Sample>,
    /// 进程信息。
    pub process: ProcessInfo,
}

/// Tokio 运行时指标，由异步侧读取后传给采样器，避免在阻塞线程里访问运行时。
#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimeCounts {
    /// 存活任务数。
    pub tasks: usize,
    /// 工作线程数。
    pub workers: usize,
}

/// 上一次网络计数器读数，用于计算速率。
#[derive(Debug, Clone, Copy)]
struct NetCounters {
    /// 读取时刻。
    at: Instant,
    /// 累计接收字节数。
    rx: u64,
    /// 累计发送字节数。
    tx: u64,
}

/// 采样器的可变状态，全部由互斥锁保护。
struct Inner {
    /// sysinfo 系统对象，保存 CPU、内存与进程的刷新基线。
    system: System,
    /// 网卡列表与计数器。
    networks: Networks,
    /// 本进程 ID。
    pid: Pid,
    /// 上一次的网络读数，首次采样前为 None，此时速率按 0 计算。
    last_net: Option<NetCounters>,
    /// 采样历史。
    history: History,
    /// 最近一次刷新的进程信息。
    process: ProcessInfo,
}

/// 系统监控采样器。通过 [`SysMonitor::spawn`] 启动后台采样，通过 [`SysMonitor::snapshot`] 读取。
pub struct SysMonitor {
    /// 可变状态。
    inner: Mutex<Inner>,
}

impl SysMonitor {
    /// 创建采样器。
    ///
    /// CPU 使用率需要两次刷新之间的时间差才有意义，因此这里先做一次基线刷新，
    /// 启动后第一次正式采样在 [`SAMPLE_INTERVAL`] 之后进行。
    pub fn new() -> Self {
        let mut system = System::new();
        system.refresh_cpu_usage();
        system.refresh_memory();
        let pid = Pid::from_u32(std::process::id());
        let cpu_count = system.cpus().len();
        let process = ProcessInfo {
            pid: pid.as_u32(),
            cpu_count,
            runtime_env: detect_runtime_env(),
            ..ProcessInfo::default()
        };
        Self {
            inner: Mutex::new(Inner {
                system,
                networks: Networks::new_with_refreshed_list(),
                pid,
                last_net: None,
                history: History::new(HISTORY_CAPACITY),
                process,
            }),
        }
    }

    /// 启动后台采样循环，返回任务句柄。采样按 [`SAMPLE_INTERVAL`] 周期执行，首次在一个间隔之后。
    pub fn spawn(monitor: Arc<Self>) -> JoinHandle<()> {
        tracing::info!(interval = ?SAMPLE_INTERVAL, "系统监控采样已启动");
        tokio::spawn(async move {
            let start = tokio::time::Instant::now() + SAMPLE_INTERVAL;
            let mut ticker = tokio::time::interval_at(start, SAMPLE_INTERVAL);
            loop {
                ticker.tick().await;
                let runtime = current_runtime_counts();
                let target = monitor.clone();
                if let Err(err) = tokio::task::spawn_blocking(move || target.sample(runtime)).await {
                    tracing::warn!(error = %err, "系统监控采样失败");
                }
            }
        })
    }

    /// 执行一次采样并写入历史。外部通常通过 [`SysMonitor::spawn`] 周期调用。
    pub fn sample(&self, runtime: RuntimeCounts) {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let pid = inner.pid;

        inner.system.refresh_cpu_usage();
        inner.system.refresh_memory();
        inner.system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        inner.networks.refresh(true);

        let cpu_count = inner.system.cpus().len();
        let cpu_system = inner.system.global_cpu_usage();
        let mem_used = inner.system.used_memory();
        let mem_total = inner.system.total_memory();
        // sysinfo 的进程 CPU 以“单核为 100%”计，除以核心数得到占整机的比例。
        let cpu_process = inner
            .system
            .process(pid)
            .map(|process| process.cpu_usage())
            .unwrap_or(0.0)
            / cpu_count.max(1) as f32;

        let (rx, tx) = inner
            .networks
            .iter()
            .filter(|(name, _)| !name.starts_with(LOOPBACK_PREFIX))
            .fold((0u64, 0u64), |(rx, tx), (_, data)| {
                (rx + data.total_received(), tx + data.total_transmitted())
            });
        let now = Instant::now();
        let (net_down_bps, net_up_bps) = match inner.last_net {
            Some(prev) => {
                let elapsed = now.saturating_duration_since(prev.at);
                (rate_per_sec(prev.rx, rx, elapsed), rate_per_sec(prev.tx, tx, elapsed))
            }
            None => (0, 0),
        };
        inner.last_net = Some(NetCounters { at: now, rx, tx });

        let (memory, virtual_memory, start_time_secs) = inner
            .system
            .process(pid)
            .map(|process| (process.memory(), process.virtual_memory(), process.start_time()))
            .unwrap_or((0, 0, 0));
        inner.process = ProcessInfo {
            pid: pid.as_u32(),
            start_time_secs,
            open_handles: count_open_handles(),
            runtime_tasks: runtime.tasks,
            runtime_workers: runtime.workers,
            memory,
            virtual_memory,
            cpu_count,
            runtime_env: detect_runtime_env(),
        };

        inner.history.push(Sample {
            seq: 0,
            time_ms: unix_millis_now(),
            cpu_system,
            cpu_process,
            mem_used,
            mem_total,
            net_down_bps,
            net_up_bps,
            net_rx_total: rx,
            net_tx_total: tx,
        });
    }

    /// 读取最新样本、序号大于 `since` 的增量样本与进程信息。
    pub fn snapshot(&self, since: Option<u64>) -> Snapshot {
        let inner = self.lock();
        Snapshot {
            latest: inner.history.latest(),
            samples: inner.history.since(since),
            process: inner.process.clone(),
        }
    }

    /// 获取互斥锁。锁被毒化时（采样线程 panic）仍取出内部数据，避免整个监控不可用。
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Default for SysMonitor {
    fn default() -> Self {
        Self::new()
    }
}

/// 读取当前 Tokio 运行时的任务数与工作线程数。必须在运行时上下文中调用。
fn current_runtime_counts() -> RuntimeCounts {
    let metrics = tokio::runtime::Handle::current().metrics();
    RuntimeCounts {
        tasks: metrics.num_alive_tasks(),
        workers: metrics.num_workers(),
    }
}

/// 根据两次累计计数计算每秒速率。计数回退（如网卡被移除）按 0 处理，不会下溢。
/// 间隔为零时返回 0，避免除零。
pub fn rate_per_sec(prev: u64, now: u64, elapsed: Duration) -> u64 {
    let secs = elapsed.as_secs_f64();
    if secs <= 0.0 {
        return 0;
    }
    (now.saturating_sub(prev) as f64 / secs) as u64
}

/// 判断服务是否运行在容器内。
///
/// 依据：根目录下的 `/.dockerenv`（Docker）或 `/run/.containerenv`（Podman），
/// 以及 `/proc/1/cgroup` 中出现的 docker / containerd / kubepods 标记。
/// 判断失败按宿主机处理。
pub fn detect_runtime_env() -> RuntimeEnv {
    if std::path::Path::new("/.dockerenv").exists() || std::path::Path::new("/run/.containerenv").exists() {
        return RuntimeEnv::Docker;
    }
    let cgroup = std::fs::read_to_string("/proc/1/cgroup").unwrap_or_default();
    if ["docker", "containerd", "kubepods"].iter().any(|marker| cgroup.contains(marker)) {
        return RuntimeEnv::Docker;
    }
    RuntimeEnv::Host
}

/// 统计本进程已打开的文件描述符数量：读取 `/dev/fd`（macOS 与 Linux 均存在）。
/// 读取目录本身也会占用一个描述符，因此结果减一。读取失败返回 0。
pub fn count_open_handles() -> usize {
    std::fs::read_dir("/dev/fd")
        .map(|entries| entries.count().saturating_sub(1))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 速率按时间间隔换算() {
        assert_eq!(rate_per_sec(1_000, 5_000, Duration::from_secs(2)), 2_000);
    }

    #[test]
    fn 计数回退不下溢() {
        assert_eq!(rate_per_sec(5_000, 1_000, Duration::from_secs(2)), 0);
    }

    #[test]
    fn 间隔为零时速率为零() {
        assert_eq!(rate_per_sec(0, 1_000, Duration::ZERO), 0);
    }

    #[test]
    fn 能统计到文件句柄() {
        // 测试进程至少有标准输入输出三个描述符，统计结果应当大于 0。
        assert!(count_open_handles() > 0);
    }

    #[test]
    fn 运行环境检测不会失败() {
        // 结果取决于测试机器本身，这里只验证调用可以正常返回一个取值。
        let env = detect_runtime_env();
        assert!(matches!(env, RuntimeEnv::Host | RuntimeEnv::Docker));
    }

    #[tokio::test]
    async fn 采样后能读到样本和进程信息() {
        let monitor = SysMonitor::new();
        monitor.sample(RuntimeCounts { tasks: 3, workers: 2 });
        let snapshot = monitor.snapshot(None);
        let latest = snapshot.latest.expect("采样后应有最新样本");
        assert_eq!(latest.seq, 1);
        assert!(latest.mem_total > 0);
        assert!(latest.mem_used <= latest.mem_total);
        assert_eq!(snapshot.process.runtime_tasks, 3);
        assert_eq!(snapshot.process.runtime_workers, 2);
        assert!(snapshot.process.cpu_count > 0);
        assert_eq!(snapshot.process.pid, std::process::id());
    }

    #[tokio::test]
    async fn 增量读取只返回新样本() {
        let monitor = SysMonitor::new();
        let runtime = RuntimeCounts::default();
        monitor.sample(runtime);
        monitor.sample(runtime);
        monitor.sample(runtime);
        let seqs: Vec<u64> = monitor.snapshot(Some(1)).samples.iter().map(|s| s.seq).collect();
        assert_eq!(seqs, vec![2, 3]);
    }
}
