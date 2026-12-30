//! DLNA 媒体服务：通过 SSDP 被发现，通过 UPnP ContentDirectory 浏览，通过 HTTP 输出媒体文件。
//!
//! 只共享设置中选定的共享目录，全部只读。DLNA 协议没有认证，因此只应在可信局域网中开启。
//!
//! 子模块：
//! - [`ssdp`]：组播发现与应答；
//! - [`content`]：对象 id、媒体类型与目录浏览；
//! - [`xml`]：设备描述、服务描述、SOAP 与 DIDL-Lite 报文；
//! - [`http`]：HTTP 路由与媒体输出。

pub mod content;
pub mod http;
pub mod ssdp;
pub mod xml;

use std::sync::Arc;

use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::oneshot;

use super::manager::FileServiceManager;
use ssdp::Identity;

/// 运行 DLNA 服务直到收到停止信号或监听出错。
///
/// 停止前先发送 `ssdp:byebye`，让客户端尽快移除设备；HTTP 连接直接丢弃，与 WebDAV 的策略一致。
pub async fn serve(
    listener: TcpListener,
    socket: UdpSocket,
    manager: Arc<FileServiceManager>,
    identity: Identity,
    stop: oneshot::Receiver<()>,
) {
    let app = http::router(manager);
    tokio::select! {
        result = axum::serve(listener, app) => {
            if let Err(err) = result {
                tracing::error!(error = %err, "DLNA HTTP 服务异常退出");
            }
        }
        _ = ssdp::run(&socket, &identity) => {}
        _ = stop => {}
    }
    ssdp::goodbye(&socket, &identity).await;
}
