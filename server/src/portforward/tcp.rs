//! TCP 转发：监听、接入检查（IP 过滤、连接数上限）、连接目标并双向中继。
//!
//! 每个 (转发类型, 监听端口) 对应一个 [`run_tcp_listener`] 任务；每个被接受的连接再派生一个
//! [`handle_connection`] 任务。本模块只依赖 `runtime`、`net`、`limit`、`stats`，不接触配置文件。

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use socket2::{Protocol, Type};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::limit::{PerIpLimiter, RateLimiter, try_claim};
use super::net::{LISTEN_BACKLOG, bind_socket};
use super::runtime::{RuleContext, wait_stop};
use super::stats::{AccessLog, LogResult, now_unix};

/// 连接目标的超时时间。超时视为连接失败并记入访问日志。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// 单次读取的缓冲区大小。
const COPY_BUFFER: usize = 16 * 1024;
/// `accept` 失败（例如文件句柄耗尽）后的退避时间，避免空转占满 CPU。
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// 在指定地址上创建并监听 TCP socket。
///
/// 绑定失败（端口被占用、地址不存在等）会返回 io 错误，由管理器转换为规则的错误信息。
pub fn bind_tcp(addr: SocketAddr) -> io::Result<TcpListener> {
    let socket = bind_socket(addr, Type::STREAM, Protocol::TCP)?;
    socket.listen(LISTEN_BACKLOG)?;
    TcpListener::from_std(std::net::TcpListener::from(socket))
}

/// 接受连接的主循环，直到收到停止信号。
///
/// 返回时 `listener` 被丢弃，监听端口随之释放；已派生的连接任务各自感知停止信号并退出。
pub async fn run_tcp_listener(ctx: Arc<RuleContext>, listener: TcpListener, target_port: u16) {
    let mut stop = ctx.stop.clone();
    loop {
        tokio::select! {
            _ = wait_stop(&mut stop) => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    // 接入检查与中继放在独立任务中，避免慢速目标阻塞后续 accept。
                    tokio::spawn(handle_connection(Arc::clone(&ctx), stream, peer, target_port));
                }
                Err(err) => {
                    tracing::warn!(rule = %ctx.rule_id, error = %err, "接受 TCP 连接失败，稍后重试");
                    tokio::time::sleep(ACCEPT_BACKOFF).await;
                }
            }
        }
    }
    tracing::info!(rule = %ctx.rule_id, target_port, "TCP 监听已停止");
}

/// 处理一个新接入的连接：依次做 IP 过滤、单 IP 与全局/规则连接数检查，然后连接目标并中继。
///
/// 任一检查不通过都会记录访问日志并直接关闭连接。检查顺序与 lucky 一致：先看来源，再看容量。
async fn handle_connection(ctx: Arc<RuleContext>, inbound: TcpStream, peer: SocketAddr, target_port: u16) {
    let started = Instant::now();
    let client = peer.to_string();
    let target = format!("{}:{}", ctx.plan.target_host, target_port);
    let ip = peer.ip().to_canonical();

    // 1. 来源 IP 黑白名单。
    if !ctx.filter.allows(ip) {
        ctx.record(AccessLog::rejected("tcp", client, target, LogResult::RejectedIp));
        return;
    }

    // 2. 全局设置快照：单 IP 上限与全局 TCP 上限。快照在本连接内保持一致。
    let settings = ctx.global.settings();
    let _ip_slot = if settings.per_ip_limit_enabled {
        match PerIpLimiter::claim(&ctx.global.per_ip, ip, settings.per_ip_max_connections as usize) {
            Some(slot) => Some(slot),
            None => {
                ctx.record(AccessLog::rejected("tcp", client, target, LogResult::RejectedLimit));
                return;
            }
        }
    } else {
        None
    };
    let Some(_global_slot) = try_claim(&ctx.global.tcp_active, settings.max_tcp_connections as usize) else {
        ctx.record(AccessLog::rejected("tcp", client, target, LogResult::RejectedLimit));
        return;
    };
    let Some(_rule_slot) = try_claim(&ctx.stats.tcp_connections, ctx.max_tcp_connections) else {
        ctx.record(AccessLog::rejected("tcp", client, target, LogResult::RejectedLimit));
        return;
    };

    // 3. 连接目标。域名在这里解析，因此 DNS 变化可以在下一次连接时生效。
    let outbound = match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((ctx.plan.target_host.as_str(), target_port))).await {
        Ok(Ok(stream)) => stream,
        _ => {
            ctx.record(AccessLog::rejected("tcp", client, target, LogResult::ConnectFailed));
            return;
        }
    };

    // 4. 双向中继。停止信号到达时直接放弃中继，两端 socket 随之关闭。
    let upload = AtomicU64::new(0);
    let download = AtomicU64::new(0);
    let (conn_up, conn_down) = ctx.new_conn_limiters();
    let mut stop = ctx.stop.clone();
    tokio::select! {
        _ = relay(&ctx, inbound, outbound, &upload, &download, [conn_up.as_ref(), conn_down.as_ref()]) => {}
        _ = wait_stop(&mut stop) => {}
    }

    ctx.record(AccessLog {
        time: now_unix(),
        protocol: "tcp",
        client,
        target,
        upload: upload.load(Ordering::Relaxed),
        download: download.load(Ordering::Relaxed),
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        result: LogResult::Ok,
    });
}

/// 双向中继：客户端到目标、目标到客户端两个方向并行复制，任一方向结束后关闭对应写端。
///
/// `conn_limits` 依次为单连接上行与下行限速器。规则级限速器取自 `ctx`，两者叠加生效。
async fn relay(
    ctx: &RuleContext,
    inbound: TcpStream,
    outbound: TcpStream,
    upload: &AtomicU64,
    download: &AtomicU64,
    conn_limits: [Option<&RateLimiter>; 2],
) {
    let (inbound_read, inbound_write) = inbound.into_split();
    let (outbound_read, outbound_write) = outbound.into_split();

    let up_limits = [ctx.rule_upload_limit.as_ref(), conn_limits[0]];
    let down_limits = [ctx.rule_download_limit.as_ref(), conn_limits[1]];

    tokio::join!(
        copy_one_way(inbound_read, outbound_write, up_limits, upload, &ctx.stats.upload),
        copy_one_way(outbound_read, inbound_write, down_limits, download, &ctx.stats.download),
    );
}

/// 单方向复制数据，并同时累计到连接级与规则级计数器。
///
/// 每读取一块数据，先依次经过各个限速器等待额度，再写入对端。读到 EOF 或出错后，
/// 对写端调用 `shutdown` 通知对端，使对端能正常收到 FIN。
async fn copy_one_way<R, W>(
    mut reader: R,
    mut writer: W,
    limiters: [Option<&RateLimiter>; 2],
    conn_total: &AtomicU64,
    rule_total: &AtomicU64,
) where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buffer = vec![0u8; COPY_BUFFER];
    loop {
        let read = match reader.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        for limiter in limiters.iter().flatten() {
            limiter.acquire(read).await;
        }
        if writer.write_all(&buffer[..read]).await.is_err() {
            break;
        }
        let bytes = read as u64;
        conn_total.fetch_add(bytes, Ordering::Relaxed);
        rule_total.fetch_add(bytes, Ordering::Relaxed);
    }
    let _ = writer.shutdown().await;
}
