//! 单条规则的运行期上下文与监听。
//!
//! - [`RuleContext`]：规则设置的快照与运行期共享状态（统计、日志、IP 过滤、404 封禁、HTTP 客户端），
//!   由 axum 作为 state 注入到每个请求处理函数中。
//! - [`start`]：按规则的监听类型为 IPv4 / IPv6 各绑定一个 socket，并启动 axum 服务。
//!   返回的 [`Running`] 被丢弃时会通知所有监听任务优雅退出，释放端口。
//!
//! 规则修改时管理器会先丢弃旧的 [`Running`]，再以新设置重新启动，因此这里的上下文不可变。

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::response::Response;
use reqwest::redirect::Policy;
use socket2::{Protocol, Type};
use tokio::sync::oneshot;

use super::model::{IpFilterSetting, RuleRecord, RuleSpec};
use super::proxy;
use super::stats::{LogBuffer, RuleStats};
use crate::netutil::ip_filter::{IpFilter, IpFilterMode};
use crate::portforward::net::{LISTEN_BACKLOG, bind_socket};

/// 绑定端口时遇到“地址已被占用”的最大重试次数。
///
/// 修改运行中的规则时，旧监听的 socket 要等优雅退出任务真正执行后才释放，
/// 立即重绑会失败；有限次数的重试与端口转发的做法一致。
const BIND_RETRIES: u32 = 10;
/// 两次绑定重试之间的间隔。
const BIND_RETRY_INTERVAL: Duration = Duration::from_millis(200);
/// 连接后端的超时时间。读写不设整体超时，以免打断大文件下载。
const BACKEND_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// 单条规则的运行期上下文，所有请求共享同一份。
pub struct RuleContext {
    /// 规则 id，写入访问日志。
    pub rule_id: String,
    /// 规则设置快照（已规范化）。
    pub spec: RuleSpec,
    /// 累计统计，与管理器共享，修改规则时保持不变。
    pub stats: Arc<RuleStats>,
    /// 访问日志，与管理器共享，修改规则时保持不变。
    pub logs: Arc<LogBuffer>,
    /// 规则级 IP 过滤。禁用时为 `None`。
    filter: Option<IpFilter>,
    /// 因连续 404 被拉入黑名单的地址。
    banned: Mutex<HashSet<IpAddr>>,
    /// 各地址累计的 404 次数，用于判断是否超过 `max_404_per_ip`。
    not_found: Mutex<HashMap<IpAddr, u32>>,
    /// 转发用 HTTP 客户端：`verify` 校验后端证书，`insecure` 忽略校验。
    pub clients: ProxyClients,
    /// 后端轮询计数器，多个后端地址时依次分发。
    pub round_robin: AtomicUsize,
}

/// 两套转发客户端。按子规则的“忽略后端 TLS 证书校验”选择其一，避免每个请求重新建立连接池。
pub struct ProxyClients {
    /// 正常校验证书。
    pub verify: reqwest::Client,
    /// 忽略证书校验（内网自签名后端）。
    pub insecure: reqwest::Client,
}

impl RuleContext {
    /// 根据规则记录构造运行上下文。`stats` 与 `logs` 由调用方传入，以便修改规则时延续统计。
    ///
    /// 只在规则已通过校验时调用；IP 过滤列表若仍有问题则返回错误，不会启动监听。
    pub fn new(record: &RuleRecord, stats: Arc<RuleStats>, logs: Arc<LogBuffer>) -> Result<Self, String> {
        let spec = record.spec.clone();
        let filter = match spec.ip_filter_mode {
            IpFilterSetting::Disabled => None,
            IpFilterSetting::Whitelist => Some(IpFilter::new(IpFilterMode::Whitelist, &spec.ip_filter_list)?),
            IpFilterSetting::Blacklist => Some(IpFilter::new(IpFilterMode::Blacklist, &spec.ip_filter_list)?),
        };
        Ok(Self {
            rule_id: record.id.clone(),
            spec,
            stats,
            logs,
            filter,
            banned: Mutex::new(HashSet::new()),
            not_found: Mutex::new(HashMap::new()),
            clients: ProxyClients::new()?,
            round_robin: AtomicUsize::new(0),
        })
    }

    /// 判断客户端地址是否允许访问本规则：先看 IP 过滤，再看是否已被 404 封禁。
    pub fn allows(&self, ip: IpAddr) -> bool {
        if self.lock_banned().contains(&ip) {
            return false;
        }
        self.filter.as_ref().is_none_or(|filter| filter.allows(ip))
    }

    /// 记录一次 404。累计次数超过 `max_404_per_ip` 时把该地址拉入黑名单（仅内存，重启后清空）。
    ///
    /// 上限为 0 表示不限制，直接返回。
    pub fn record_not_found(&self, ip: IpAddr) {
        let limit = self.spec.max_404_per_ip;
        if limit == 0 {
            return;
        }
        let mut counts = self.lock_not_found();
        let count = counts.entry(ip).or_insert(0);
        *count = count.saturating_add(1);
        if *count > limit {
            self.lock_banned().insert(ip);
            tracing::warn!(%ip, rule = %self.rule_id, "连续 404 超过上限，已拉入内存黑名单");
        }
    }

    /// 获取黑名单的锁。锁中毒时仍使用内部数据，避免一次 panic 之后整条规则都不可用。
    fn lock_banned(&self) -> MutexGuard<'_, HashSet<IpAddr>> {
        self.banned.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// 获取 404 计数的锁，锁中毒处理同上。
    fn lock_not_found(&self) -> MutexGuard<'_, HashMap<IpAddr, u32>> {
        self.not_found.lock().unwrap_or_else(|err| err.into_inner())
    }
}

impl ProxyClients {
    /// 构造两套客户端。不跟随重定向（由客户端决定，网关只负责改写 Location），
    /// 连接超时单独设置，读写不设整体超时。
    fn new() -> Result<Self, String> {
        let build = |insecure: bool| {
            reqwest::Client::builder()
                .redirect(Policy::none())
                .connect_timeout(BACKEND_CONNECT_TIMEOUT)
                .danger_accept_invalid_certs(insecure)
                .build()
                .map_err(|err| format!("创建转发客户端失败: {err}"))
        };
        Ok(Self {
            verify: build(false)?,
            insecure: build(true)?,
        })
    }
}

/// 一条规则正在运行的监听。丢弃时通知所有监听任务退出，端口随之释放。
pub struct Running {
    /// 每个协议族一个关闭信号。发送端被丢弃即视为关闭。
    _shutdown: Vec<oneshot::Sender<()>>,
}

/// 按规则设置启动监听。
///
/// 每个勾选的协议族各绑定一个 socket。非空的监听地址只作用于与其协议族相同的一侧，
/// 另一侧仍监听全部地址。任何一侧绑定失败都会整体失败，已绑定的 socket 随之释放。
///
/// 必须在 tokio 运行时上下文中调用（例如 `spawn_blocking` 内或异步任务内）。
pub fn start(ctx: Arc<RuleContext>) -> Result<Running, String> {
    let port = ctx.spec.listen_port;
    let mut targets = Vec::new();
    if ctx.spec.listen_ipv4 {
        targets.push(listen_addr(&ctx.spec.listen_addr, IpAddr::V4(Ipv4Addr::UNSPECIFIED), port));
    }
    if ctx.spec.listen_ipv6 {
        targets.push(listen_addr(&ctx.spec.listen_addr, IpAddr::V6(Ipv6Addr::UNSPECIFIED), port));
    }

    let mut shutdowns = Vec::with_capacity(targets.len());
    for addr in targets {
        let std_listener = bind_with_retry(addr)?;
        let listener = tokio::net::TcpListener::from_std(std_listener)
            .map_err(|err| format!("注册监听 {addr} 失败: {err}"))?;
        let router: Router = Router::new().fallback(handle).with_state(ctx.clone());
        let (tx, rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let serve = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>())
                .with_graceful_shutdown(async move {
                    // 发送端被丢弃（规则停用或删除）时 rx 返回 Err，同样触发关闭。
                    let _ = rx.await;
                });
            if let Err(err) = serve.await {
                tracing::error!(error = %err, "Web 服务监听异常退出");
            }
        });
        shutdowns.push(tx);
    }
    Ok(Running { _shutdown: shutdowns })
}

/// 计算某协议族实际绑定的地址：与监听地址同族时使用监听地址，否则使用该族的全部地址。
fn listen_addr(configured: &str, wildcard: IpAddr, port: u16) -> SocketAddr {
    let ip = configured
        .parse::<IpAddr>()
        .ok()
        .filter(|ip| ip.is_ipv4() == wildcard.is_ipv4())
        .unwrap_or(wildcard);
    SocketAddr::new(ip, port)
}

/// 绑定一个 TCP 监听 socket，遇到地址占用时短暂重试。返回 std 监听器，由调用方转换为 tokio 类型。
fn bind_with_retry(addr: SocketAddr) -> Result<std::net::TcpListener, String> {
    let mut attempt = 0;
    loop {
        let result = bind_socket(addr, Type::STREAM, Protocol::TCP).and_then(|socket| {
            socket.listen(LISTEN_BACKLOG)?;
            Ok(std::net::TcpListener::from(socket))
        });
        match result {
            Ok(listener) => return Ok(listener),
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse && attempt < BIND_RETRIES => {
                attempt += 1;
                std::thread::sleep(BIND_RETRY_INTERVAL);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                return Err(format!("端口 {} 已被占用（{addr}）", addr.port()));
            }
            Err(err) => return Err(format!("绑定 {addr} 失败: {err}")),
        }
    }
}

/// axum 的统一入口：把请求交给转发逻辑处理。
async fn handle(State(ctx): State<Arc<RuleContext>>, ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request) -> Response {
    proxy::forward(&ctx, peer.ip(), req).await
}
