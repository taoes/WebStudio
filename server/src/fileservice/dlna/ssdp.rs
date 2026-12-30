//! SSDP 发现：客户端通过组播 `239.255.255.250:1900` 搜索媒体服务器，这里负责应答并定期广播存活通知。
//!
//! - 应答 `M-SEARCH`：单播回复到请求方，`LOCATION` 使用本机在请求方所在网卡上的地址；
//! - 定期发送 `ssdp:alive`，程序停止时发送 `ssdp:byebye`，让客户端及时移除设备。

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;

use super::xml::{CONNECTION_MANAGER, CONTENT_DIRECTORY, MEDIA_SERVER};

/// SSDP 组播地址。
pub const MULTICAST: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// SSDP 端口。
pub const SSDP_PORT: u16 = 1900;
/// 存活通知的周期。`CACHE-CONTROL: max-age` 为其 2 倍，客户端在过期前能收到下一次通知。
const ANNOUNCE_INTERVAL: Duration = Duration::from_secs(300);
/// 收包缓冲区大小，SSDP 报文远小于此值。
const BUFFER_SIZE: usize = 2048;
/// 服务器头，格式按 UPnP 设备架构的建议。
const SERVER_HEADER: &str = "WebStudio/1.0 UPnP/1.0 DLNADOC/1.50";
/// 通知与应答中的 max-age（秒）。
const MAX_AGE: u32 = 1800;

/// 设备标识：UUID 与对外 HTTP 端口，决定 USN 与 LOCATION。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// 设备 UUID（不含 `uuid:` 前缀）。
    pub uuid: String,
    /// HTTP 端口。
    pub port: u16,
}

impl Identity {
    /// 本设备会对外声明的全部搜索目标（NT/ST）。
    pub fn targets(&self) -> Vec<String> {
        vec![
            "upnp:rootdevice".to_string(),
            format!("uuid:{}", self.uuid),
            MEDIA_SERVER.to_string(),
            CONTENT_DIRECTORY.to_string(),
            CONNECTION_MANAGER.to_string(),
        ]
    }

    /// 某个搜索目标对应的 USN。根设备与 UUID 目标的 USN 形式与规范一致。
    pub fn usn(&self, target: &str) -> String {
        if target.starts_with("uuid:") {
            format!("uuid:{}", self.uuid)
        } else {
            format!("uuid:{}::{target}", self.uuid)
        }
    }

    /// `LOCATION` 地址：设备描述文件的完整 URL。
    pub fn location(&self, host: IpAddr) -> String {
        format!("http://{host}:{}/device.xml", self.port)
    }
}

/// 绑定 SSDP 套接字：加入组播，并允许与其他 UPnP 程序共用 1900 端口。
pub fn bind() -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(all(unix, not(any(target_os = "solaris", target_os = "illumos"))))]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, SSDP_PORT)).into())?;
    socket.join_multicast_v4(&MULTICAST, &Ipv4Addr::UNSPECIFIED)?;
    socket.set_multicast_loop_v4(true)?;
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

/// 解析 `M-SEARCH` 报文，返回搜索目标（ST）。非搜索报文或缺少 `MAN: ssdp:discover` 时返回 None。
pub fn parse_search(packet: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(packet).ok()?;
    let mut lines = text.lines();
    if !lines.next()?.starts_with("M-SEARCH") {
        return None;
    }
    let mut discover = false;
    let mut target = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_uppercase().as_str() {
            "MAN" => discover = value.trim_matches('"') == "ssdp:discover",
            "ST" => target = Some(value.to_string()),
            _ => {}
        }
    }
    if discover { target } else { None }
}

/// 生成对某个搜索目标的单播应答。`ssdp:all` 与根设备都回复根设备；不支持的目标返回 None。
pub fn search_response(identity: &Identity, target: &str, location: &str) -> Option<String> {
    let st = match target {
        "ssdp:all" | "upnp:rootdevice" => "upnp:rootdevice".to_string(),
        other if identity.targets().iter().any(|known| known == other) => other.to_string(),
        _ => return None,
    };
    Some(format!(
        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age={MAX_AGE}\r\nEXT:\r\nLOCATION: {location}\r\nSERVER: {SERVER_HEADER}\r\nST: {st}\r\nUSN: {usn}\r\n\r\n",
        usn = identity.usn(&st),
    ))
}

/// 生成一条通知报文。`nts` 为 `ssdp:alive` 或 `ssdp:byebye`；存活通知需要 `location`。
fn notify(identity: &Identity, target: &str, nts: &str, location: Option<&str>) -> String {
    let mut packet = format!(
        "NOTIFY * HTTP/1.1\r\nHOST: {MULTICAST}:{SSDP_PORT}\r\nNT: {target}\r\nNTS: {nts}\r\n"
    );
    if let Some(location) = location {
        packet.push_str(&format!(
            "CACHE-CONTROL: max-age={MAX_AGE}\r\nLOCATION: {location}\r\nSERVER: {SERVER_HEADER}\r\n"
        ));
    }
    packet.push_str(&format!("USN: {}\r\n\r\n", identity.usn(target)));
    packet
}

/// 取本机用于对外声明的 IPv4 地址：第一个非回环、可用的 IPv4 网卡地址。取不到时回退到回环地址。
pub fn local_host() -> IpAddr {
    if_addrs::get_if_addrs()
        .ok()
        .and_then(|interfaces| {
            interfaces
                .into_iter()
                .map(|iface| iface.ip())
                .find(|ip| matches!(ip, IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local()))
        })
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// 在本机与请求方之间选出用于 LOCATION 的地址：建立一个未发包的 UDP 连接即可得知出口地址。
fn host_for(src: SocketAddr) -> IpAddr {
    std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            socket.connect(src)?;
            socket.local_addr()
        })
        .map(|addr| addr.ip())
        .ok()
        .filter(|ip| !ip.is_unspecified())
        .unwrap_or_else(local_host)
}

/// 发送一轮存活或下线通知。
async fn announce(socket: &UdpSocket, identity: &Identity, nts: &str) {
    let host = local_host();
    let location = identity.location(host);
    let group = SocketAddr::from((MULTICAST, SSDP_PORT));
    for target in identity.targets() {
        let location = (nts == "ssdp:alive").then_some(location.as_str());
        let packet = notify(identity, &target, nts, location);
        if let Err(err) = socket.send_to(packet.as_bytes(), group).await {
            tracing::warn!(error = %err, target = %target, "SSDP 通知发送失败");
        }
    }
}

/// 处理一个收到的报文：若是可应答的搜索则返回要回复的内容。
fn handle_packet(packet: &[u8], src: SocketAddr, identity: &Identity) -> Option<String> {
    let target = parse_search(packet)?;
    let location = identity.location(host_for(src));
    search_response(identity, &target, &location)
}

/// 主循环：先发出存活通知，之后每个周期重发，同时应答搜索请求。此函数不会正常返回。
pub async fn run(socket: &UdpSocket, identity: &Identity) {
    let mut interval = tokio::time::interval(ANNOUNCE_INTERVAL);
    let mut buffer = vec![0u8; BUFFER_SIZE];
    loop {
        tokio::select! {
            _ = interval.tick() => announce(socket, identity, "ssdp:alive").await,
            received = socket.recv_from(&mut buffer) => match received {
                Ok((len, src)) => {
                    if let Some(reply) = handle_packet(&buffer[..len], src, identity)
                        && let Err(err) = socket.send_to(reply.as_bytes(), src).await
                    {
                        tracing::warn!(error = %err, peer = %src, "SSDP 应答发送失败");
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err, "SSDP 接收失败，稍后重试");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
        }
    }
}

/// 停止前发送下线通知，让客户端尽快移除本设备。
pub async fn goodbye(socket: &UdpSocket, identity: &Identity) {
    announce(socket, identity, "ssdp:byebye").await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Identity {
        Identity {
            uuid: "11111111-2222-4333-8444-555555555555".to_string(),
            port: 8200,
        }
    }

    #[test]
    fn 解析搜索报文的搜索目标() {
        let packet = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:device:MediaServer:1\r\n\r\n";
        assert_eq!(
            parse_search(packet).as_deref(),
            Some("urn:schemas-upnp-org:device:MediaServer:1")
        );
    }

    #[test]
    fn 缺少_man_头或非搜索报文被忽略() {
        let no_man = b"M-SEARCH * HTTP/1.1\r\nST: ssdp:all\r\n\r\n";
        assert_eq!(parse_search(no_man), None);
        let notify_packet = b"NOTIFY * HTTP/1.1\r\nNTS: ssdp:alive\r\n\r\n";
        assert_eq!(parse_search(notify_packet), None);
        assert_eq!(parse_search(&[0xff, 0xfe]), None);
    }

    #[test]
    fn 对_ssdp_all_应答根设备并带上正确的_usn() {
        let response =
            search_response(&identity(), "ssdp:all", "http://10.0.0.2:8200/device.xml").unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("ST: upnp:rootdevice\r\n"));
        assert!(
            response
                .contains("USN: uuid:11111111-2222-4333-8444-555555555555::upnp:rootdevice\r\n")
        );
        assert!(response.contains("LOCATION: http://10.0.0.2:8200/device.xml\r\n"));
    }

    #[test]
    fn 不支持的搜索目标不应答() {
        assert_eq!(
            search_response(&identity(), "urn:schemas-upnp-org:device:Printer:1", "x"),
            None
        );
    }

    #[test]
    fn 存活与下线通知的字段() {
        let alive = notify(
            &identity(),
            CONTENT_DIRECTORY,
            "ssdp:alive",
            Some("http://h/device.xml"),
        );
        assert!(alive.starts_with("NOTIFY * HTTP/1.1\r\n"));
        assert!(alive.contains("NTS: ssdp:alive\r\n"));
        assert!(alive.contains("LOCATION: http://h/device.xml\r\n"));
        let bye = notify(&identity(), CONTENT_DIRECTORY, "ssdp:byebye", None);
        assert!(bye.contains("NTS: ssdp:byebye\r\n"));
        assert!(!bye.contains("LOCATION:"));
    }
}
