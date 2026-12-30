//! UDP 转发：按客户端地址维护会话，每个会话对应一个指向目标的已连接 socket。
//!
//! UDP 没有连接，因此由监听任务自己维护「客户端地址 → 会话」的映射：
//! - 新地址的第一个数据包创建会话，并派生一个读取任务，负责把目标的回包送回客户端；
//! - 会话超过 [`SESSION_IDLE`] 没有流量时被回收，读取任务随之退出。
//!
//! 本模块只依赖 `runtime`、`net`、`limit`、`stats`，不接触配置文件或管理器。

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use socket2::{Protocol, Type};
use tokio::net::{UdpSocket, lookup_host};

use super::limit::{Slot, try_claim};
use super::net::bind_socket;
use super::runtime::{RuleContext, wait_stop};
use super::stats::{AccessLog, LogResult, now_unix};

/// 会话空闲超时时间，与 lucky 的默认值一致。
const SESSION_IDLE: Duration = Duration::from_secs(30);
/// 扫描空闲会话的间隔。
const SWEEP_INTERVAL: Duration = Duration::from_secs(5);
/// 读取任务每次等待数据的最长时间，超时后检查会话是否已被回收。
const READ_POLL: Duration = Duration::from_secs(1);
/// UDP 数据报的最大长度（IPv4 的理论上限）。
const MAX_DATAGRAM: usize = 65_507;
/// `recv_from` 失败后的退避时间。
const RECV_BACKOFF: Duration = Duration::from_millis(100);

/// 在指定地址上创建并绑定 UDP socket。
pub fn bind_udp(addr: SocketAddr) -> io::Result<UdpSocket> {
    let socket = bind_socket(addr, Type::DGRAM, Protocol::UDP)?;
    UdpSocket::from_std(std::net::UdpSocket::from(socket))
}

/// 单个客户端地址对应的转发会话。
struct Session {
    /// 客户端地址，回包时使用。
    client: SocketAddr,
    /// 目标的展示名（主机加端口），写入访问日志。
    target_label: String,
    /// 指向目标的已连接 socket，发送上行数据、接收下行数据。
    target: UdpSocket,
    /// 会话创建时间，用于计算相对时间戳与日志耗时。
    started: Instant,
    /// 最近一次收发数据相对 `started` 的毫秒数，用于判断空闲。
    last_active_ms: AtomicU64,
    /// 上行累计字节数。
    upload: AtomicU64,
    /// 下行累计字节数。
    download: AtomicU64,
    /// 会话是否已被扫描器标记回收。读取任务在超时轮询时检查该标记。
    closed: AtomicBool,
    /// 全局 UDP 会话名额，会话结束（所有引用释放）时归还。
    _slot: Slot,
}

impl Session {
    /// 刷新最近活跃时间。
    fn touch(&self) {
        let elapsed = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_active_ms.store(elapsed, Ordering::Relaxed);
    }

    /// 距离上次收发数据已经过去的时长。
    fn idle_for(&self) -> Duration {
        let now = self.started.elapsed();
        let last = Duration::from_millis(self.last_active_ms.load(Ordering::Relaxed));
        now.saturating_sub(last)
    }
}

/// UDP 监听主循环，直到收到停止信号。
///
/// 循环同时处理三件事：接收客户端数据并转发、定时回收空闲会话、响应停止信号。
/// 返回时会话表随之释放，各读取任务在下一次轮询时发现停止信号后退出。
pub async fn run_udp_listener(ctx: Arc<RuleContext>, socket: Arc<UdpSocket>, target_port: u16) {
    let mut stop = ctx.stop.clone();
    let mut sessions: HashMap<SocketAddr, Arc<Session>> = HashMap::new();
    let mut sweep = tokio::time::interval(SWEEP_INTERVAL);
    let mut buffer = vec![0u8; MAX_DATAGRAM];

    loop {
        tokio::select! {
            _ = wait_stop(&mut stop) => break,
            _ = sweep.tick() => sweep_idle(&mut sessions),
            received = socket.recv_from(&mut buffer) => {
                let (read, peer) = match received {
                    Ok(value) => value,
                    Err(err) => {
                        tracing::warn!(rule = %ctx.rule_id, error = %err, "接收 UDP 数据失败，稍后重试");
                        tokio::time::sleep(RECV_BACKOFF).await;
                        continue;
                    }
                };

                let session = match sessions.get(&peer) {
                    Some(existing) => Arc::clone(existing),
                    None => match create_session(&ctx, peer, target_port).await {
                        Some(created) => {
                            tokio::spawn(run_session_reader(Arc::clone(&ctx), Arc::clone(&socket), Arc::clone(&created)));
                            sessions.insert(peer, Arc::clone(&created));
                            created
                        }
                        // 来源被拒绝或会话数已满：丢弃本包，不记录日志，避免大量来源时日志刷屏。
                        None => continue,
                    },
                };

                session.touch();
                session.upload.fetch_add(read as u64, Ordering::Relaxed);
                ctx.stats.upload.fetch_add(read as u64, Ordering::Relaxed);
                if let Err(err) = session.target.send(&buffer[..read]).await {
                    tracing::debug!(rule = %ctx.rule_id, error = %err, "向目标发送 UDP 数据失败");
                }
            }
        }
    }
    tracing::info!(rule = %ctx.rule_id, target_port, "UDP 监听已停止");
}

/// 为新的客户端地址创建会话。
///
/// 依次检查：来源 IP 过滤、全局 UDP 会话上限、目标域名解析与连接。任一失败返回 None。
async fn create_session(ctx: &RuleContext, peer: SocketAddr, target_port: u16) -> Option<Arc<Session>> {
    if !ctx.filter.allows(peer.ip().to_canonical()) {
        return None;
    }
    let settings = ctx.global.settings();
    let slot = try_claim(&ctx.global.udp_active, settings.max_udp_sessions as usize)?;

    // 目标地址按规则配置解析；取第一个地址，并据此选择本地 socket 的地址族。
    let target_addr = lookup_host((ctx.plan.target_host.as_str(), target_port)).await.ok()?.next()?;
    let bind_addr = if target_addr.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let target = UdpSocket::bind(bind_addr).await.ok()?;
    target.connect(target_addr).await.ok()?;

    let session = Session {
        client: peer,
        target_label: format!("{}:{}", ctx.plan.target_host, target_port),
        target,
        started: Instant::now(),
        last_active_ms: AtomicU64::new(0),
        upload: AtomicU64::new(0),
        download: AtomicU64::new(0),
        closed: AtomicBool::new(false),
        _slot: slot,
    };
    session.touch();
    ctx.stats.udp_sessions.fetch_add(1, Ordering::Relaxed);
    Some(Arc::new(session))
}

/// 回收空闲会话：从表中移除，并标记为已关闭，让读取任务尽快退出。
fn sweep_idle(sessions: &mut HashMap<SocketAddr, Arc<Session>>) {
    sessions.retain(|_, session| {
        if session.idle_for() > SESSION_IDLE {
            session.closed.store(true, Ordering::Relaxed);
            false
        } else {
            true
        }
    });
}

/// 读取某个会话的回包，经由监听 socket 发回客户端。会话结束时写入一条访问日志。
///
/// 退出条件：收到停止信号、会话被回收，或读取目标时遇到不可恢复的错误。
async fn run_session_reader(ctx: Arc<RuleContext>, listener: Arc<UdpSocket>, session: Arc<Session>) {
    let mut stop = ctx.stop.clone();
    let mut buffer = vec![0u8; MAX_DATAGRAM];
    loop {
        tokio::select! {
            _ = wait_stop(&mut stop) => break,
            received = tokio::time::timeout(READ_POLL, session.target.recv(&mut buffer)) => match received {
                Ok(Ok(read)) => {
                    session.touch();
                    session.download.fetch_add(read as u64, Ordering::Relaxed);
                    ctx.stats.download.fetch_add(read as u64, Ordering::Relaxed);
                    if let Err(err) = listener.send_to(&buffer[..read], session.client).await {
                        tracing::debug!(rule = %ctx.rule_id, error = %err, "向客户端回送 UDP 数据失败");
                    }
                }
                // 已连接的 UDP socket 可能因 ICMP 不可达而返回错误，属于正常波动，继续读取即可。
                Ok(Err(_)) => continue,
                // 轮询超时：只有会话已被回收时才退出，否则继续等待。
                Err(_) => {
                    if session.closed.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
        }
    }

    session.closed.store(true, Ordering::Relaxed);
    ctx.stats.udp_sessions.fetch_sub(1, Ordering::Relaxed);
    ctx.record(AccessLog {
        time: now_unix(),
        protocol: "udp",
        client: session.client.to_string(),
        target: session.target_label.clone(),
        upload: session.upload.load(Ordering::Relaxed),
        download: session.download.load(Ordering::Relaxed),
        duration_ms: u64::try_from(session.started.elapsed().as_millis()).unwrap_or(u64::MAX),
        result: LogResult::Ok,
    });
}
