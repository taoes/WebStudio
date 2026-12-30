//! 发送网络唤醒魔术包。
//!
//! 魔术包格式：6 个字节的 `0xFF`，后接目标 MAC 重复 16 次，共 102 字节，通过 UDP 广播发送。
//! 目标地址的选择与 lucky 一致：设备指定了广播地址时，只向与本机网段匹配的那些发送，
//! 没有匹配时报错；未指定时向本机所有 IPv4 广播地址发送。

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use if_addrs::IfAddr;
use tokio::net::UdpSocket;

use super::error::WolError;
use super::model::{Device, mac_bytes};

/// 魔术包头部：6 个 0xFF。
const MAGIC_HEADER: [u8; 6] = [0xFF; 6];
/// 魔术包中 MAC 地址重复的次数。
const MAC_REPEAT_IN_PACKET: usize = 16;
/// 同一设备相邻两轮发送之间的间隔，给网卡留出唤醒时间，避免包被丢弃。
const ROUND_INTERVAL: Duration = Duration::from_millis(100);

/// 一次唤醒的结果：实际发送到的广播地址。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeReport {
    /// 实际使用的广播地址。
    pub targets: Vec<String>,
}

/// 构造一个 MAC 地址对应的魔术包（102 字节）。
pub fn magic_packet(mac: [u8; 6]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(MAGIC_HEADER.len() + mac.len() * MAC_REPEAT_IN_PACKET);
    packet.extend_from_slice(&MAGIC_HEADER);
    for _ in 0..MAC_REPEAT_IN_PACKET {
        packet.extend_from_slice(&mac);
    }
    packet
}

/// 读取本机所有 IPv4 广播地址（去掉回环接口，去重）。
pub fn local_broadcasts() -> Result<Vec<Ipv4Addr>, WolError> {
    let interfaces =
        if_addrs::get_if_addrs().map_err(|err| WolError::Internal(format!("读取网卡信息失败: {err}")))?;
    let mut broadcasts: Vec<Ipv4Addr> = Vec::new();
    for iface in interfaces {
        if let IfAddr::V4(v4) = iface.addr
            && !v4.ip.is_loopback()
            && let Some(broadcast) = v4.broadcast
            && !broadcasts.contains(&broadcast)
        {
            broadcasts.push(broadcast);
        }
    }
    Ok(broadcasts)
}

/// 决定发送的目标地址。
///
/// - `configured` 为空：使用全部本机广播地址；
/// - `configured` 非空：只保留其中存在于本机广播地址列表里的项，可能为空。
pub fn select_targets(configured: &[String], local: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    if configured.is_empty() {
        return local.to_vec();
    }
    configured
        .iter()
        .filter_map(|text| text.parse::<Ipv4Addr>().ok())
        .filter(|ip| local.contains(ip))
        .collect()
}

/// 向设备的所有 MAC 发送魔术包。每个 MAC 发送 `repeat` 轮，每轮向每个目标广播地址发送一次。
///
/// 没有可用的广播地址时返回 [`WolError::Invalid`]，不发送任何数据。
pub async fn wake(device: &Device) -> Result<WakeReport, WolError> {
    let local = local_broadcasts()?;
    let targets = select_targets(&device.broadcast_ips, &local);
    if targets.is_empty() {
        return Err(WolError::Invalid(
            "找不到匹配的局域网广播地址，未能发送唤醒包".to_string(),
        ));
    }

    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .await
        .map_err(|err| WolError::Send(format!("创建发送套接字失败: {err}")))?;
    socket
        .set_broadcast(true)
        .map_err(|err| WolError::Send(format!("开启广播发送失败: {err}")))?;

    for mac in &device.macs {
        let bytes = mac_bytes(mac)
            .ok_or_else(|| WolError::Internal(format!("设备 MAC 数据不合法: {mac}")))?;
        let packet = magic_packet(bytes);
        for round in 0..device.repeat {
            if round > 0 {
                tokio::time::sleep(ROUND_INTERVAL).await;
            }
            for target in &targets {
                let addr = SocketAddr::new(IpAddr::V4(*target), device.port);
                socket
                    .send_to(&packet, addr)
                    .await
                    .map_err(|err| WolError::Send(format!("发送唤醒包到 {addr} 失败: {err}")))?;
            }
        }
    }

    Ok(WakeReport {
        targets: targets.iter().map(Ipv4Addr::to_string).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 魔术包为_102_字节且_mac_重复_16_次() {
        let mac = [0xea, 0x75, 0x7a, 0x03, 0x5b, 0xc3];
        let packet = magic_packet(mac);
        assert_eq!(packet.len(), 102);
        assert!(packet[..6].iter().all(|byte| *byte == 0xFF));
        for chunk in packet[6..].chunks(6) {
            assert_eq!(chunk, mac);
        }
    }

    #[test]
    fn 未指定广播地址时使用全部本机广播地址() {
        let local = vec![Ipv4Addr::new(192, 168, 1, 255), Ipv4Addr::new(10, 0, 0, 255)];
        assert_eq!(select_targets(&[], &local), local);
    }

    #[test]
    fn 指定的广播地址只保留本机存在的() {
        let local = vec![Ipv4Addr::new(192, 168, 1, 255)];
        let configured = vec!["192.168.1.255".to_string(), "203.0.113.255".to_string()];
        assert_eq!(select_targets(&configured, &local), vec![Ipv4Addr::new(192, 168, 1, 255)]);
        assert!(select_targets(&["203.0.113.255".to_string()], &local).is_empty());
    }
}
