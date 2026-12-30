//! 公网 IP 获取。
//!
//! 两种来源：
//!
//! - [`IpSource::Nic`]：读取本机网卡地址。适用于主机直接拥有公网地址的场景。
//!   网卡上可能有多个地址，由 `selector` 决定取哪一个：留空取第一个可用地址；
//!   填正整数 `n` 取第 n 个（从 1 开始）；其他内容按正则匹配地址文本。
//! - [`IpSource::Url`]：请求外部“查询本机公网 IP”的接口，从返回文本中提取地址。
//!   按顺序尝试多个接口，第一个成功返回符合协议族地址的接口即为结果。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use regex::Regex;

use super::{IpFamily, NetError, http};

/// 未配置接口时使用的默认 IPv4 查询地址。
pub const DEFAULT_V4_URLS: &[&str] = &["https://4.ipw.cn", "https://v4.ident.me"];
/// 未配置接口时使用的默认 IPv6 查询地址。
pub const DEFAULT_V6_URLS: &[&str] = &["https://6.ipw.cn", "https://v6.ident.me"];

/// 公网 IP 的来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpSource {
    /// 从本机网卡读取。
    Nic {
        /// 网卡名，如 `eth0`。
        name: String,
        /// 地址选择规则：空表示第一个可用地址；正整数表示第 n 个；其他为正则。
        selector: String,
    },
    /// 请求外部查询接口。`urls` 为空时使用内置默认接口。
    Url {
        /// 查询接口列表，按顺序尝试。
        urls: Vec<String>,
    },
}

/// 获取指定协议族的公网 IP。
///
/// `timeout` 作用于每一次接口请求；网卡来源不产生网络请求，忽略该参数。
/// 网卡读取是阻塞系统调用，但耗时极短，直接在调用线程执行。
pub async fn fetch_ip(family: IpFamily, source: &IpSource, timeout: Duration) -> Result<IpAddr, NetError> {
    match source {
        IpSource::Nic { name, selector } => nic_address(family, name, selector),
        IpSource::Url { urls } => {
            let defaults: &[&str] = match family {
                IpFamily::V4 => DEFAULT_V4_URLS,
                IpFamily::V6 => DEFAULT_V6_URLS,
            };
            let custom: Vec<&str> = urls.iter().map(|url| url.trim()).filter(|url| !url.is_empty()).collect();
            let list: Vec<&str> = if custom.is_empty() { defaults.to_vec() } else { custom };
            fetch_from_urls(family, &list, timeout).await
        }
    }
}

/// 从网卡中选出符合协议族与选择规则的地址。
pub fn nic_address(family: IpFamily, name: &str, selector: &str) -> Result<IpAddr, NetError> {
    let interfaces = if_addrs::get_if_addrs().map_err(|err| NetError::Interface(err.to_string()))?;
    let candidates: Vec<IpAddr> = interfaces
        .iter()
        .filter(|iface| iface.name == name)
        .filter_map(|iface| match (family, iface.ip()) {
            (IpFamily::V4, IpAddr::V4(ip)) => Some(IpAddr::V4(ip)),
            (IpFamily::V6, IpAddr::V6(ip)) => Some(IpAddr::V6(ip)),
            _ => None,
        })
        .filter(|ip| is_usable(*ip))
        .collect();
    pick_candidate(&candidates, selector)
        .map_err(|_| NetError::NoLocalAddress { nic: name.to_string(), family })
}

/// 按选择规则从候选地址中取一个。
///
/// - `selector` 为空：返回第一个候选。
/// - `selector` 为正整数 `n`：返回第 n 个（从 1 开始），越界时返回 `Err`。
/// - 其他内容：作为正则匹配地址文本，返回第一个匹配项；正则非法时返回 `Err`。
///
/// 返回 `Err(())` 表示没有可用地址；调用方负责把它转换为带上下文的错误。
pub fn pick_candidate(candidates: &[IpAddr], selector: &str) -> Result<IpAddr, ()> {
    let selector = selector.trim();
    if selector.is_empty() {
        return candidates.first().copied().ok_or(());
    }
    if let Ok(index) = selector.parse::<usize>() {
        return match index {
            0 => Err(()),
            n => candidates.get(n - 1).copied().ok_or(()),
        };
    }
    let pattern = Regex::new(selector).map_err(|_| ())?;
    candidates
        .iter()
        .copied()
        .find(|ip| pattern.is_match(&ip.to_string()))
        .ok_or(())
}

/// 地址是否可用于公网 DDNS：排除未指定、回环、链路本地与 IPv6 唯一本地地址。
pub fn is_usable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => !ip.is_unspecified() && !ip.is_loopback() && !is_v4_link_local(ip),
        IpAddr::V6(ip) => !ip.is_unspecified() && !ip.is_loopback() && !is_v6_link_local(ip) && !is_v6_unique_local(ip),
    }
}

/// 是否为 IPv4 链路本地地址（169.254.0.0/16）。
fn is_v4_link_local(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 169 && octets[1] == 254
}

/// 是否为 IPv6 链路本地地址（fe80::/10）。
fn is_v6_link_local(ip: Ipv6Addr) -> bool {
    ip.segments()[0] & 0xffc0 == 0xfe80
}

/// 是否为 IPv6 唯一本地地址（fc00::/7），这类地址不能被公网访问。
fn is_v6_unique_local(ip: Ipv6Addr) -> bool {
    ip.segments()[0] & 0xfe00 == 0xfc00
}

/// 依次请求查询接口，返回第一个有效结果。
async fn fetch_from_urls(family: IpFamily, urls: &[&str], timeout: Duration) -> Result<IpAddr, NetError> {
    let client = http::client(timeout, Some(family), "")?;
    let mut failures: Vec<String> = Vec::new();
    for url in urls {
        match client.get(*url).send().await {
            Ok(response) => {
                let status = response.status();
                if !status.is_success() {
                    failures.push(format!("{url} 返回状态 {status}"));
                    continue;
                }
                let body = match response.text().await {
                    Ok(body) => body,
                    Err(err) => {
                        failures.push(format!("{url} 读取内容失败: {err}"));
                        continue;
                    }
                };
                if let Some(ip) = extract_ip(&body, family) {
                    return Ok(ip);
                }
                failures.push(format!("{url} 的返回内容中没有 {family} 地址"));
            }
            Err(err) => failures.push(format!("{url} 请求失败: {err}")),
        }
    }
    Err(NetError::Http(format!("所有 {family} 查询接口均失败: {}", failures.join("；"))))
}

/// 从文本中提取第一个符合协议族的地址。
///
/// 外部接口的返回内容可能带有其他文字，因此用正则找出候选串，再逐个解析校验。
pub fn extract_ip(text: &str, family: IpFamily) -> Option<IpAddr> {
    match family {
        IpFamily::V4 => {
            let pattern = Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").ok()?;
            pattern
                .find_iter(text)
                .filter_map(|m| m.as_str().parse::<Ipv4Addr>().ok())
                .map(IpAddr::V4)
                .find(|ip| is_usable(*ip))
        }
        IpFamily::V6 => {
            let pattern = Regex::new(r"[0-9A-Fa-f:]{2,39}").ok()?;
            pattern
                .find_iter(text)
                .filter_map(|m| m.as_str().parse::<Ipv6Addr>().ok())
                .map(IpAddr::V6)
                .find(|ip| is_usable(*ip))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 解析测试用的地址字面量。
    fn ip(text: &str) -> IpAddr {
        text.parse().expect("测试地址应合法")
    }

    #[test]
    fn 提取ipv4_忽略其他文字() {
        let body = "<html>您的 IP 是 203.0.113.7，请求时间 2026</html>";
        assert_eq!(extract_ip(body, IpFamily::V4), Some(ip("203.0.113.7")));
    }

    #[test]
    fn 提取ipv4_跳过非法数字() {
        assert_eq!(extract_ip("999.1.1.1 然后 8.8.4.4", IpFamily::V4), Some(ip("8.8.4.4")));
    }

    #[test]
    fn 提取ipv6_返回全局地址() {
        let body = "ip: 2408:820c:5b2e:aa50:218:29ff:fea0:75c";
        assert_eq!(extract_ip(body, IpFamily::V6), Some(ip("2408:820c:5b2e:aa50:218:29ff:fea0:75c")));
    }

    #[test]
    fn 提取_协议族不符时返回空() {
        assert_eq!(extract_ip("只有 203.0.113.7", IpFamily::V6), None);
        assert_eq!(extract_ip("只有 2408:820c::1", IpFamily::V4), None);
    }

    #[test]
    fn 提取_链路本地地址被跳过() {
        assert_eq!(extract_ip("169.254.1.1", IpFamily::V4), None);
        assert_eq!(extract_ip("fe80::1", IpFamily::V6), None);
        assert_eq!(extract_ip("fd00::1", IpFamily::V6), None);
    }

    #[test]
    fn 选择_空规则取第一个() {
        let candidates = [ip("2408::1"), ip("2408::2")];
        assert_eq!(pick_candidate(&candidates, ""), Ok(ip("2408::1")));
    }

    #[test]
    fn 选择_数字取第n个() {
        let candidates = [ip("2408::1"), ip("2408::2")];
        assert_eq!(pick_candidate(&candidates, "2"), Ok(ip("2408::2")));
        assert_eq!(pick_candidate(&candidates, "3"), Err(()));
        assert_eq!(pick_candidate(&candidates, "0"), Err(()));
    }

    #[test]
    fn 选择_正则匹配文本() {
        let candidates = [ip("2408::1"), ip("2409::1")];
        assert_eq!(pick_candidate(&candidates, "^2409"), Ok(ip("2409::1")));
        assert_eq!(pick_candidate(&candidates, "("), Err(()));
    }

    #[test]
    fn 可用性_排除唯一本地与链路本地() {
        assert!(is_usable(ip("2408::1")));
        assert!(!is_usable(ip("fd12::1")));
        assert!(!is_usable(ip("fe80::1")));
        assert!(!is_usable(ip("::1")));
    }
}
