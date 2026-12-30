//! IP 过滤：黑名单与白名单。端口转发规则的「IP 过滤模式」与「IP 过滤列表」，以及 Web 服务的 IP 访问管理共用本模块。
//!
//! 列表条目可以是单个 IP（如 `192.168.1.10`、`240e::1`）或 CIDR 网段（如 `10.0.0.0/8`）。
//! 本模块只依赖标准库与 serde，不依赖其他业务模块，因此可被模型校验与运行时共同使用。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};

/// IP 过滤模式，决定列表命中后是放行还是拒绝。
///
/// 放在本模块而不是 `model` 中，是为了让 `model` 依赖 `filter`，而不是两者互相依赖。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IpFilterMode {
    /// 黑名单：列表内的来源被拒绝，其余放行。列表为空时等同于全部放行。
    #[default]
    Blacklist,
    /// 白名单：只放行列表内的来源。列表为空时全部拒绝，与 lucky 的安全默认一致。
    Whitelist,
}

/// 一个已解析的 CIDR 条目。单个 IP 视为前缀长度最大（IPv4 为 32，IPv6 为 128）的网段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cidr {
    /// 网段中的任意一个地址（通常是书写的地址，不要求是网络地址）。
    network: IpAddr,
    /// 前缀长度，决定参与比较的高位比特数。
    prefix: u8,
}

impl Cidr {
    /// 解析单个条目，支持 `IP` 与 `IP/前缀长度` 两种写法。
    ///
    /// 返回的错误信息面向用户，直接展示即可。
    fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (addr_part, prefix_part) = match text.split_once('/') {
            Some((addr, prefix)) => (addr, Some(prefix)),
            None => (text, None),
        };
        let network: IpAddr = addr_part
            .trim()
            .parse()
            .map_err(|_| format!("无效的 IP 或网段: {text}"))?;
        let max_prefix = if network.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix_part {
            // 前缀必须是 0..=max 之间的整数，超出范围说明书写错误。
            Some(raw) => raw
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|value| *value <= max_prefix)
                .ok_or_else(|| format!("无效的网段前缀长度: {text}"))?,
            None => max_prefix,
        };
        Ok(Self { network, prefix })
    }

    /// 判断地址是否落在该网段内。IPv4 与 IPv6 不互相匹配。
    fn contains(&self, ip: IpAddr) -> bool {
        match (self.network, ip) {
            (IpAddr::V4(net), IpAddr::V4(addr)) => {
                prefix_eq(u128::from(u32::from(net)), u128::from(u32::from(addr)), 32, self.prefix)
            }
            (IpAddr::V6(net), IpAddr::V6(addr)) => {
                prefix_eq(u128::from(net), u128::from(addr), 128, self.prefix)
            }
            _ => false,
        }
    }
}

/// 比较两个地址的高 `prefix` 位是否相同。
///
/// `bits` 为地址总位数（32 或 128），`a`、`b` 都是右对齐的整数。
/// 前缀为 0 时表示匹配所有地址，单独处理以避免移位溢出。
fn prefix_eq(a: u128, b: u128, bits: u32, prefix: u8) -> bool {
    if prefix == 0 {
        return true;
    }
    let shift = bits - u32::from(prefix);
    (a >> shift) == (b >> shift)
}

/// 已解析的 IP 过滤器，运行时对每个来源地址调用 [`IpFilter::allows`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpFilter {
    /// 过滤模式。
    mode: IpFilterMode,
    /// 已解析的条目，空白行已被忽略。
    entries: Vec<Cidr>,
}

impl IpFilter {
    /// 按模式与文本列表构造过滤器。列表中的空白条目会被忽略；任一条目非法则整体失败。
    pub fn new(mode: IpFilterMode, list: &[String]) -> Result<Self, String> {
        let entries = list
            .iter()
            .map(|item| item.trim())
            .filter(|item| !item.is_empty())
            .map(Cidr::parse)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { mode, entries })
    }

    /// 判断来源地址是否允许连接。
    ///
    /// IPv4 映射的 IPv6 地址（如 `::ffff:1.2.3.4`）会先规范化为 IPv4，保证与 IPv4 条目匹配。
    pub fn allows(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        let hit = self.entries.iter().any(|entry| entry.contains(ip));
        match self.mode {
            IpFilterMode::Blacklist => !hit,
            IpFilterMode::Whitelist => hit,
        }
    }
}

/// 把用户输入的单个 IP 或网段规范化为统一文本，供保存与去重使用。
///
/// - 去掉首尾空白；网段的主机位清零，例如 `10.1.2.3/8` 规范为 `10.0.0.0/8`；
/// - 前缀长度为最大值（单个地址）时不带前缀，例如 `192.168.1.5/32` 规范为 `192.168.1.5`。
///
/// 非法输入返回面向用户的错误信息。
pub fn normalize_entry(text: &str) -> Result<String, String> {
    let cidr = Cidr::parse(text)?;
    let max_prefix = if cidr.network.is_ipv4() { 32 } else { 128 };
    let network = match cidr.network {
        IpAddr::V4(addr) => IpAddr::V4(Ipv4Addr::from(mask_bits(u128::from(u32::from(addr)), 32, cidr.prefix) as u32)),
        IpAddr::V6(addr) => IpAddr::V6(Ipv6Addr::from(mask_bits(u128::from(addr), 128, cidr.prefix))),
    };
    if cidr.prefix == max_prefix {
        Ok(network.to_string())
    } else {
        Ok(format!("{network}/{}", cidr.prefix))
    }
}

/// 把地址的低 `bits - prefix` 位清零，只保留高 `prefix` 位（网络地址）。
fn mask_bits(value: u128, bits: u32, prefix: u8) -> u128 {
    if prefix == 0 {
        return 0;
    }
    let host_bits = bits - u32::from(prefix);
    (value >> host_bits) << host_bits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn 黑名单命中则拒绝_未命中则放行() {
        let filter = IpFilter::new(IpFilterMode::Blacklist, &list(&["10.0.0.0/8", "192.168.1.5"])).unwrap();
        assert!(!filter.allows("10.20.30.40".parse().unwrap()));
        assert!(!filter.allows("192.168.1.5".parse().unwrap()));
        assert!(filter.allows("192.168.1.6".parse().unwrap()));
    }

    #[test]
    fn 白名单命中才放行_空列表全部拒绝() {
        let filter = IpFilter::new(IpFilterMode::Whitelist, &list(&["172.16.0.0/12"])).unwrap();
        assert!(filter.allows("172.20.1.1".parse().unwrap()));
        assert!(!filter.allows("8.8.8.8".parse().unwrap()));

        let empty = IpFilter::new(IpFilterMode::Whitelist, &[]).unwrap();
        assert!(!empty.allows("127.0.0.1".parse().unwrap()));
    }

    #[test]
    fn 空列表的黑名单全部放行() {
        let filter = IpFilter::new(IpFilterMode::Blacklist, &[]).unwrap();
        assert!(filter.allows("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn ipv6网段与ipv4映射地址() {
        // 240e::/16 覆盖所有以 240e 开头的地址
        let filter = IpFilter::new(IpFilterMode::Whitelist, &list(&["240e::/16", "10.0.0.1"])).unwrap();
        assert!(filter.allows("240e:1234::1".parse().unwrap()));
        assert!(!filter.allows("2001:db8::1".parse().unwrap()));
        // 映射地址应按 IPv4 匹配
        assert!(filter.allows("::ffff:10.0.0.1".parse().unwrap()));
    }

    #[test]
    fn 非法条目整体报错() {
        assert!(IpFilter::new(IpFilterMode::Blacklist, &list(&["not-an-ip"])).is_err());
        assert!(IpFilter::new(IpFilterMode::Blacklist, &list(&["10.0.0.0/33"])).is_err());
        assert!(IpFilter::new(IpFilterMode::Blacklist, &list(&["::1/129"])).is_err());
    }

    #[test]
    fn 规范化统一文本并清零主机位() {
        assert_eq!(normalize_entry(" 10.1.2.3/8 ").unwrap(), "10.0.0.0/8");
        assert_eq!(normalize_entry("192.168.1.5/32").unwrap(), "192.168.1.5");
        assert_eq!(normalize_entry("192.168.1.5").unwrap(), "192.168.1.5");
        assert_eq!(normalize_entry("240E:1234::1/16").unwrap(), "240e::/16");
        assert!(normalize_entry("bad").is_err());
        assert!(normalize_entry("10.0.0.0/40").is_err());
    }

    #[test]
    fn 空白条目被忽略() {
        let filter = IpFilter::new(IpFilterMode::Blacklist, &list(&["", "  ", "1.2.3.4"])).unwrap();
        assert!(!filter.allows("1.2.3.4".parse().unwrap()));
    }
}
