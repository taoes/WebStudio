//! socket2 封装：创建监听或转发用的 socket，统一设置地址复用与 IPv6 仅限 IPv6。
//!
//! 只依赖 socket2 与标准库，不依赖端口转发的其他模块，tcp 与 udp 共用这里的创建逻辑。

use std::io;
use std::net::SocketAddr;

use socket2::{Domain, Protocol, Socket, Type};

/// `listen` 的队列长度，与常见系统默认值保持一致。
pub const LISTEN_BACKLOG: i32 = 1024;

/// 创建并绑定一个 socket，但不调用 `listen`（TCP 需要调用方自行 listen）。
///
/// - 设置 `SO_REUSEADDR`，便于服务重启后立即重新绑定同一端口。
/// - IPv6 socket 设置 `IPV6_V6ONLY`，使 `tcp6` 与 `tcp4` 可以同时监听同一端口而不冲突。
/// - socket 设为非阻塞，交给 tokio 使用。
pub fn bind_socket(addr: SocketAddr, ty: Type, protocol: Protocol) -> io::Result<Socket> {
    let socket = Socket::new(Domain::for_address(addr), ty, Some(protocol))?;
    socket.set_reuse_address(true)?;
    if addr.is_ipv6() {
        socket.set_only_v6(true)?;
    }
    socket.set_nonblocking(true)?;
    socket.bind(&addr.into())?;
    Ok(socket)
}
