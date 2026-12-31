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
    let candidates = nic_candidates(family, name)?;
    pick_candidate(&candidates, selector).map_err(|_| selection_error(family, name, selector, candidates.len()))
}

/// 选择失败时给出具体原因，而不是笼统的“没有符合条件的地址”。
///
/// - 候选为空：网卡不存在或没有该协议族的可用地址，返回 [`NetError::NoLocalAddress`]；
/// - 规则是数字：序号超出 `count`，返回 [`NetError::SelectorOutOfRange`]，文本中写明实际数量；
/// - 其他情况：正则没有命中任何地址，返回 [`NetError::RuleNoMatch`]。
pub fn selection_error(family: IpFamily, name: &str, selector: &str, count: usize) -> NetError {
    let selector = selector.trim();
    if count == 0 {
        return NetError::NoLocalAddress { nic: name.to_string(), family };
    }
    match selector.parse::<usize>() {
        Ok(index) => NetError::SelectorOutOfRange { nic: name.to_string(), family, index, count },
        Err(_) => NetError::RuleNoMatch { nic: name.to_string(), family, rule: selector.to_string(), count },
    }
}

/// 列出网卡上可用于公网 DDNS 的候选地址，顺序与序号一一对应（第 1 个为下标 0）。
///
/// 网卡不存在时返回空列表而不是错误：界面据此显示“没有可选地址”，而不是报系统错误。
pub fn nic_candidates(family: IpFamily, name: &str) -> Result<Vec<IpAddr>, NetError> {
    let interfaces = if_addrs::get_if_addrs().map_err(|err| NetError::Interface(err.to_string()))?;
    let ips: Vec<IpAddr> = interfaces
        .iter()
        .filter(|iface| iface.name == name)
        .map(|iface| iface.ip())
        .collect();
    Ok(filter_candidates(family, &ips))
}

/// 列出本机所有网卡名（去重、按名称排序），供界面下拉框选择网卡，避免手动输入。
///
/// 不过滤回环与无地址的网卡：界面要让用户看到本机全部网卡，由用户自行决定选哪一个。
pub fn nic_names() -> Result<Vec<String>, NetError> {
    let interfaces = if_addrs::get_if_addrs().map_err(|err| NetError::Interface(err.to_string()))?;
    Ok(sorted_unique_names(interfaces.iter().map(|iface| iface.name.as_str())))
}

/// 网卡名去重并排序，去掉首尾空白，跳过空名称。
fn sorted_unique_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut list: Vec<String> = names
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    list.sort();
    list.dedup();
    list
}

/// 从原始地址中筛出协议族匹配且可用的地址，保持原有顺序。
///
/// 序号只计算筛选后的地址：链路本地、唯一本地、回环等地址不会占用序号，
/// 因此“第 2 个”指的是界面列表中的第 2 个可用地址，而不是网卡上的第 2 个原始地址。
pub fn filter_candidates(family: IpFamily, ips: &[IpAddr]) -> Vec<IpAddr> {
    ips.iter()
        .copied()
        .filter(|ip| matches!((family, ip), (IpFamily::V4, IpAddr::V4(_)) | (IpFamily::V6, IpAddr::V6(_))))
        .filter(|ip| is_usable(*ip))
        .collect()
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
    // 压缩形式与展开形式都参与匹配：IPv6 的 `2408::1` 与 `2408:0:0:0:0:0:0:1` 是同一地址，
    // 按网段前缀生成的规则（见 [`prefix_patterns`]）使用展开形式，两种写法都要命中。
    candidates
        .iter()
        .copied()
        .find(|ip| pattern.is_match(&ip.to_string()) || pattern.is_match(&expanded_text(*ip)))
        .ok_or(())
}

/// 地址的展开文本：IPv4 与点分文本相同；IPv6 每段写出，段内去掉前导零（如 `2408:0:0:0:0:0:0:1`）。
pub fn expanded_text(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => ip.segments().iter().map(|seg| format!("{seg:x}")).collect::<Vec<_>>().join(":"),
    }
}

/// 为一组候选地址生成“按网段前缀”的正则：IPv4 取前三段，IPv6 取前四段（即 /64 网段）。
///
/// 返回的正则可直接作为选择规则保存，界面下拉框用它提供“正则”选项，用户无需手写正则。
/// 结果去重，保持候选的原有顺序。
pub fn prefix_patterns(candidates: &[IpAddr]) -> Vec<String> {
    let mut patterns: Vec<String> = Vec::new();
    for ip in candidates {
        let pattern = match ip {
            IpAddr::V4(ip) => {
                let octets = ip.octets();
                format!(r"^{}\.{}\.{}\.", octets[0], octets[1], octets[2])
            }
            IpAddr::V6(ip) => {
                let seg = ip.segments();
                format!("^{:x}:{:x}:{:x}:{:x}:", seg[0], seg[1], seg[2], seg[3])
            }
        };
        if !patterns.contains(&pattern) {
            patterns.push(pattern);
        }
    }
    patterns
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

    #[test]
    fn 选择_空列表任何规则都失败() {
        let candidates: [IpAddr; 0] = [];
        assert_eq!(pick_candidate(&candidates, ""), Err(()));
        assert_eq!(pick_candidate(&candidates, "1"), Err(()));
        assert_eq!(pick_candidate(&candidates, "^24"), Err(()));
    }

    #[test]
    fn 选择_序号越界返回失败() {
        let candidates = [ip("2408::1")];
        assert_eq!(pick_candidate(&candidates, "1"), Ok(ip("2408::1")));
        assert_eq!(pick_candidate(&candidates, "2"), Err(()));
        assert_eq!(pick_candidate(&candidates, "99"), Err(()));
    }

    #[test]
    fn 选择_序号优先于同形正则() {
        // “2” 作为正则会匹配第一个地址（含字符 2），但它是序号，必须取第 2 个。
        let candidates = [ip("2408::2"), ip("2409::1")];
        assert_eq!(pick_candidate(&candidates, "2"), Ok(ip("2409::1")));
    }

    #[test]
    fn 选择_忽略首尾空白() {
        let candidates = [ip("2408::1"), ip("2408::2")];
        assert_eq!(pick_candidate(&candidates, " 2 "), Ok(ip("2408::2")));
        assert_eq!(pick_candidate(&candidates, "   "), Ok(ip("2408::1")));
    }

    #[test]
    fn 选择_ipv4序号取第n个() {
        let candidates = [ip("203.0.113.5"), ip("203.0.113.6")];
        assert_eq!(pick_candidate(&candidates, "2"), Ok(ip("203.0.113.6")));
        assert_eq!(pick_candidate(&candidates, "3"), Err(()));
    }

    #[test]
    fn 候选_只保留协议族匹配且可用的地址() {
        let raw = [ip("fe80::1"), ip("2408::1"), ip("fd00::2"), ip("203.0.113.1"), ip("2408::2")];
        assert_eq!(filter_candidates(IpFamily::V6, &raw), vec![ip("2408::1"), ip("2408::2")]);
        assert_eq!(filter_candidates(IpFamily::V4, &raw), vec![ip("203.0.113.1")]);
    }

    #[test]
    fn 候选_序号只计可用地址() {
        // 网卡上第 1 个原始地址是链路本地地址，不计入序号，所以第 2 个应取到 2408::2。
        let raw = [ip("fe80::1"), ip("2408::1"), ip("2408::2")];
        let candidates = filter_candidates(IpFamily::V6, &raw);
        assert_eq!(pick_candidate(&candidates, "1"), Ok(ip("2408::1")));
        assert_eq!(pick_candidate(&candidates, "2"), Ok(ip("2408::2")));
    }

    #[test]
    fn 候选_空输入得到空列表() {
        assert!(filter_candidates(IpFamily::V6, &[]).is_empty());
        assert!(filter_candidates(IpFamily::V4, &[ip("2408::1")]).is_empty());
    }

    #[test]
    fn 正则_按展开前缀命中压缩写法的地址() {
        // `2408::1` 的展开形式是 `2408:0:0:0:0:0:0:1`，按前缀生成的规则必须能命中它。
        let candidates = [ip("2408::1"), ip("2409::1")];
        assert_eq!(pick_candidate(&candidates, "^2408:0:0:0:"), Ok(ip("2408::1")));
    }

    #[test]
    fn 前缀选项_ipv6取前四段并去重() {
        let list = [
            ip("2408:820c:5b2e:aa50:1c3f:2993:3cb:159f"),
            ip("2408:820c:5b2e:aa50:2c74:3e2d:db89:b8f5"),
            ip("2408:820c:5b2e:aa50::65f"),
            ip("2409::1"),
        ];
        assert_eq!(prefix_patterns(&list), vec!["^2408:820c:5b2e:aa50:".to_string(), "^2409:0:0:0:".to_string()]);
    }

    #[test]
    fn 前缀选项_ipv4取前三段() {
        let list = [ip("192.168.6.113"), ip("192.168.6.200")];
        assert_eq!(prefix_patterns(&list), vec![r"^192\.168\.6\.".to_string()]);
    }

    #[test]
    fn 前缀选项_生成的规则能选回所属地址() {
        let list = [ip("2408:820c:5b2e:aa50::65f"), ip("2409::1")];
        let patterns = prefix_patterns(&list);
        assert_eq!(pick_candidate(&list, &patterns[1]), Ok(ip("2409::1")));
    }

    #[test]
    fn 网卡名_去重排序并跳过空白() {
        let raw = ["eth1", "lo", "eth1", "", "  ", " eth0 "];
        assert_eq!(sorted_unique_names(raw.into_iter()), vec!["eth0", "eth1", "lo"]);
    }

    #[test]
    fn 网卡名_空输入得到空列表() {
        assert!(sorted_unique_names(std::iter::empty()).is_empty());
    }

    #[test]
    fn 选择失败_序号越界写明实际数量() {
        let err = selection_error(IpFamily::V4, "en0", "2", 1);
        assert_eq!(err.to_string(), "序号 2 超出范围：网卡 en0 上只有 1 个可用的 IPv4 地址");
    }

    #[test]
    fn 选择失败_规则未命中写明规则与数量() {
        let err = selection_error(IpFamily::V6, "en0", "^fd", 3);
        assert_eq!(err.to_string(), "匹配规则 ^fd 没有命中网卡 en0 上的任何可用 IPv6 地址（共 3 个）");
    }

    #[test]
    fn 选择失败_无候选地址时说明网卡无地址() {
        let err = selection_error(IpFamily::V4, "eth0", "2", 0);
        assert_eq!(err.to_string(), "网卡 eth0 上没有符合条件的 IPv4 地址");
    }
}
