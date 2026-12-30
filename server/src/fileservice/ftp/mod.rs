//! FTP 服务：基于 libunftp，共享目录与用户与 WebDAV 共用。
//!
//! - [`auth`]：独立用户名与密码认证；
//! - [`vfs`]：把共享目录映射为 FTP 顶层目录，并按授权控制读写；
//! - [`firewall`]：可选的 iptables 放行。

pub mod auth;
pub mod firewall;
pub mod vfs;

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use libunftp::options::{PassiveHost, Shutdown};
use libunftp::ServerBuilder;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use super::manager::FileServiceManager;
use super::model::FtpSettings;

/// 运行 FTP 服务直到收到停止信号或监听出错。
///
/// 停止信号到达后 libunftp 进入优雅关闭，给已有会话一个短暂的宽限期；
/// 宽限期结束仍未关闭的会话会被断开，监听 socket 随之释放。
pub async fn serve(
    listener: TcpListener,
    manager: Arc<FileServiceManager>,
    settings: FtpSettings,
    stop: oneshot::Receiver<()>,
) {
    let vfs_manager = manager.clone();
    let mut builder = ServerBuilder::with_user_detail_provider(
        Box::new(move || vfs::FtpVfs::new(vfs_manager.clone())),
        Arc::new(auth::FtpUserProvider),
    )
    .authenticator(Arc::new(auth::FtpAuthenticator::new(manager)))
    .greeting("WebStudio FTP 服务")
    .passive_ports(settings.passive_start..=settings.passive_end)
    .shutdown_indicator(async move {
        let _ = stop.await;
        Shutdown::new().grace_period(Duration::from_secs(2))
    });

    let passive_host = settings.passive_host.trim();
    if let Ok(ip) = passive_host.parse::<Ipv4Addr>() {
        builder = builder.passive_host(PassiveHost::Ip(ip));
    }

    let server = match builder.build() {
        Ok(server) => server,
        Err(err) => {
            tracing::error!(error = %err, "FTP 服务配置无效");
            return;
        }
    };
    if let Err(err) = server.listen_with_listener(listener).await {
        tracing::error!(error = %err, "FTP 服务异常退出");
    }
}
