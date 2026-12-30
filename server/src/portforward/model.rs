//! 端口转发的配置模型与校验。
//!
//! 本文件只包含数据结构与纯函数：不读写文件、不创建网络监听。
//! 因此可以脱离运行时单独测试，`store`、`manager` 与 `api` 层都依赖它，它只依赖 `netutil::ip_filter`。

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};

use crate::netutil::ip_filter::{IpFilter, IpFilterMode};

/// 规则名称允许的最大字符数（按 `char` 计数）。
pub const MAX_NAME_CHARS: usize = 64;
/// 单条规则允许的最大 TCP 并发连接数，与前端「TCP 单端口最大连接数」的范围一致。
pub const MAX_RULE_TCP_CONNECTIONS: u32 = 1024;
/// 访问日志保留条数的上限。
pub const MAX_ACCESS_LOG: u32 = 102_400;
/// 新建规则时默认保留的访问日志条数。
pub const DEFAULT_ACCESS_LOG: u32 = 128;
/// 默认的单规则 TCP 最大并发连接数。
pub const DEFAULT_RULE_TCP_CONNECTIONS: u32 = 256;
/// 目标主机名的最大长度（DNS 规定的上限为 253）。
const MAX_HOST_LEN: usize = 253;
/// 单个域名标签的最大长度（DNS 规定的上限为 63）。
const MAX_LABEL_LEN: usize = 63;

/// 端口转发的全局设置，对应 `portforward.toml` 的 `[settings]` 段。
///
/// 反序列化时缺失的字段使用 [`Default`] 中的值，便于后续新增字段时兼容旧文件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 全局开关。关闭后所有规则停止监听，但规则配置保留；重新打开后按各规则的启用状态恢复。
    pub enabled: bool,
    /// 全局监听数量上限。所有运行中规则的「转发类型数 × 端口对数」之和不得超过该值，用于防止耗尽端口。
    pub max_listeners: u32,
    /// 全局 TCP 最大并发连接数，所有规则共享。
    pub max_tcp_connections: u32,
    /// 全局 UDP 最大会话数，每个客户端地址占用一个会话，所有规则共享。
    pub max_udp_sessions: u32,
    /// 是否开启单 IP 的 TCP 并发连接限制。
    pub per_ip_limit_enabled: bool,
    /// 单个源 IP 允许的最大并发 TCP 连接数；仅在 `per_ip_limit_enabled` 为真时生效。
    pub per_ip_max_connections: u32,
}

impl Default for Settings {
    /// 默认值与 lucky 的初始配置接近：开启转发，并对连接数做保守限制。
    fn default() -> Self {
        Self {
            enabled: true,
            max_listeners: 128,
            max_tcp_connections: 1024,
            max_udp_sessions: 1024,
            per_ip_limit_enabled: true,
            per_ip_max_connections: 50,
        }
    }
}

impl Settings {
    /// 校验各项取值是否在允许范围内。越界时返回面向用户的错误信息。
    pub fn validate(&self) -> Result<(), String> {
        check_range("全局端口转发数量限制", self.max_listeners, 1, 1024)?;
        check_range("全局 TCP 最大并发连接数", self.max_tcp_connections, 1, 4096)?;
        check_range("全局 UDP 最大会话数", self.max_udp_sessions, 1, 1024)?;
        check_range("单 IP 最大并发连接数", self.per_ip_max_connections, 1, 512)
    }
}

/// 转发类型：协议加地址族。每种类型对应一组独立的监听 socket。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    /// TCP over IPv4。
    Tcp4,
    /// TCP over IPv6，只监听 IPv6，不与 IPv4 监听冲突。
    Tcp6,
    /// UDP over IPv4。
    Udp4,
    /// UDP over IPv6，只监听 IPv6。
    Udp6,
}

impl Network {
    /// 是否为 TCP 类型。
    pub fn is_tcp(self) -> bool {
        matches!(self, Self::Tcp4 | Self::Tcp6)
    }

    /// 是否为 IPv6 地址族。
    pub fn is_ipv6(self) -> bool {
        matches!(self, Self::Tcp6 | Self::Udp6)
    }

    /// 未指定监听地址时使用的默认地址：IPv4 为 `0.0.0.0`，IPv6 为 `::`，即监听全部接口。
    pub fn default_listen_ip(self) -> IpAddr {
        if self.is_ipv6() {
            IpAddr::V6(Ipv6Addr::UNSPECIFIED)
        } else {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        }
    }
}

/// 规则的编辑模式。只影响前端展示（简易模式隐藏高级选项），后端对两种模式一视同仁。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// 简易模式：只配置名称、转发类型、端口与目标。
    #[default]
    Simple,
    /// 定制模式：可配置 IP 过滤、连接数、限速等高级选项。
    Custom,
}

/// 规则的可编辑内容，不含 id。新增与修改接口的请求体即为该结构。
///
/// 所有字段都有默认值，缺失字段按默认值处理。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleSpec {
    /// 规则名称，可留空，最多 [`MAX_NAME_CHARS`] 个字符。
    pub name: String,
    /// 规则是否启用。停用的规则保留配置但不监听。
    pub enabled: bool,
    /// 编辑模式，仅供前端使用。
    pub mode: Mode,
    /// 转发类型，至少选择一个。
    pub networks: Vec<Network>,
    /// 监听地址，为空表示监听全部地址；填写时地址族必须与转发类型一致。
    pub listen_addr: String,
    /// 监听端口文本，支持单端口与区间，例如 `80,22,20000-20010`。
    pub listen_ports: String,
    /// 目标主机，可以是 IP 或域名，域名在连接时解析。
    pub target_host: String,
    /// 目标端口文本。为单个端口时所有监听端口都转发到它；否则数量必须与监听端口一致，按顺序一一对应。
    pub target_port: String,
    /// IP 过滤模式。
    pub ip_filter_mode: IpFilterMode,
    /// IP 过滤列表，每项为 IP 或 CIDR。
    pub ip_filter_list: Vec<String>,
    /// 本规则允许的最大 TCP 并发连接数，取值 1..=[`MAX_RULE_TCP_CONNECTIONS`]。
    pub max_tcp_connections: u32,
    /// 规则级限速（KB/s），本规则所有 TCP 连接共享，上行与下行各自计算。0 表示不限速。
    pub rate_limit_rule_kbps: u32,
    /// 单连接限速（KB/s），上行与下行各自计算。0 表示不限速。
    pub rate_limit_conn_kbps: u32,
    /// 是否禁用自身转发检测。关闭检测时，即使目标指向本机监听端口也允许保存。
    pub disable_self_check: bool,
    /// 访问日志保留条数，0 表示不保存日志。
    pub access_log_max: u32,
}

impl Default for RuleSpec {
    /// 默认值与前端新增弹窗的初始状态一致。
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: true,
            mode: Mode::Simple,
            networks: Vec::new(),
            listen_addr: String::new(),
            listen_ports: String::new(),
            target_host: String::new(),
            target_port: String::new(),
            ip_filter_mode: IpFilterMode::Blacklist,
            ip_filter_list: Vec::new(),
            max_tcp_connections: DEFAULT_RULE_TCP_CONNECTIONS,
            rate_limit_rule_kbps: 0,
            rate_limit_conn_kbps: 0,
            disable_self_check: false,
            access_log_max: DEFAULT_ACCESS_LOG,
        }
    }
}

/// 持久化的规则：服务端分配的 id 加上可编辑内容。
///
/// 使用 `flatten` 后，TOML 中 id 与其他字段位于同一张表内，便于手工查看。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRecord {
    /// 规则唯一 id，由服务端生成，十六进制字符串，用于接口路径参数。
    pub id: String,
    /// 规则的可编辑内容。
    #[serde(flatten)]
    pub spec: RuleSpec,
}

/// 通过校验后的转发计划，运行时据此创建监听 socket。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// 去重并排序后的转发类型。
    pub networks: Vec<Network>,
    /// 指定的监听 IP；为 None 时各转发类型使用默认地址。
    pub listen_ip: Option<IpAddr>,
    /// 监听端口与目标端口的对应关系，元素为 `(监听端口, 目标端口)`，已去重并按监听端口升序。
    pub port_pairs: Vec<(u16, u16)>,
    /// 目标主机，原样保存，连接时再解析。
    pub target_host: String,
}

impl Plan {
    /// 需要创建的监听 socket 总数，即「转发类型数 × 端口对数」。
    pub fn listener_count(&self) -> usize {
        self.networks.len() * self.port_pairs.len()
    }
}

/// 校验规则内容并生成转发计划。
///
/// 依次检查：名称长度、转发类型、监听地址与地址族、端口文本、目标地址、IP 过滤条目、
/// 连接数与限速范围、访问日志条数、单规则监听数量上限，以及（未关闭时）自身转发检测。
/// 任一项不通过都返回面向用户的错误信息。
pub fn plan(spec: &RuleSpec, settings: &Settings) -> Result<Plan, String> {
    if spec.name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("规则名称不能超过 {MAX_NAME_CHARS} 个字符"));
    }

    // 转发类型去重排序；至少要有一个类型才会创建监听。
    let mut networks: Vec<Network> = spec.networks.clone();
    networks.sort();
    networks.dedup();
    if networks.is_empty() {
        return Err("请至少选择一种转发类型".to_string());
    }

    // 监听地址可选；填写后地址族必须与所有转发类型一致，否则某些监听必然绑定失败。
    let listen_ip = parse_listen_ip(&spec.listen_addr)?;
    if let Some(ip) = listen_ip.filter(|ip| networks.iter().any(|network| network.is_ipv6() != ip.is_ipv6())) {
        return Err(format!("监听地址 {ip} 与所选转发类型的地址族不一致"));
    }

    let listen_ports = parse_ports(&spec.listen_ports).map_err(|err| format!("监听端口：{err}"))?;
    let target_ports = parse_ports(&spec.target_port).map_err(|err| format!("目标端口：{err}"))?;
    let port_pairs = map_ports(&listen_ports, &target_ports)?;

    let target_host = spec.target_host.trim().to_string();
    validate_host(&target_host)?;

    IpFilter::new(spec.ip_filter_mode, &spec.ip_filter_list)?;

    check_range("单规则 TCP 最大连接数", spec.max_tcp_connections, 1, MAX_RULE_TCP_CONNECTIONS)?;
    check_range("访问日志保留条数", spec.access_log_max, 0, MAX_ACCESS_LOG)?;

    let plan = Plan {
        networks,
        listen_ip,
        port_pairs,
        target_host,
    };

    if plan.listener_count() > settings.max_listeners as usize {
        return Err(format!(
            "该规则需要 {} 个监听，超过全局端口转发数量限制 {}",
            plan.listener_count(),
            settings.max_listeners
        ));
    }

    // 自身转发检测：目标指向本机且端口是本规则的监听端口时，转发会循环到自己。
    if !spec.disable_self_check && points_to_self(&plan) {
        return Err("目标地址指向本机的监听端口，可能形成自身转发；如确需保存，请开启「禁用自身转发检测」".to_string());
    }

    Ok(plan)
}

/// 解析端口文本，支持逗号分隔的单端口与区间，例如 `80,22,20000-20010`。
///
/// 空白项被忽略；结果去重并升序排列。端口必须在 1..=65535，区间起点不能大于终点。
pub fn parse_ports(text: &str) -> Result<Vec<u16>, String> {
    let mut ports = BTreeSet::new();
    for token in text.split(',').map(str::trim).filter(|token| !token.is_empty()) {
        let (start, end) = match token.split_once('-') {
            Some((from, to)) => (parse_port(from.trim())?, parse_port(to.trim())?),
            None => {
                let port = parse_port(token)?;
                (port, port)
            }
        };
        if start > end {
            return Err(format!("区间 {token} 的起点大于终点"));
        }
        ports.extend(start..=end);
    }
    if ports.is_empty() {
        return Err("端口不能为空".to_string());
    }
    Ok(ports.into_iter().collect())
}

/// 解析单个端口，要求是 1..=65535 之间的整数。
fn parse_port(text: &str) -> Result<u16, String> {
    text.parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| format!("无效的端口: {text}"))
}

/// 把监听端口与目标端口配对。
///
/// - 目标只有一个端口：所有监听端口都转发到它。
/// - 目标端口数量与监听端口相同：按升序一一对应。
/// - 其他情况视为配置错误，避免出现无法确定的映射关系。
fn map_ports(listen: &[u16], target: &[u16]) -> Result<Vec<(u16, u16)>, String> {
    match target {
        [single] => Ok(listen.iter().map(|port| (*port, *single)).collect()),
        _ if target.len() == listen.len() => Ok(listen.iter().copied().zip(target.iter().copied()).collect()),
        _ => Err(format!(
            "目标端口数量（{}）必须为 1 或与监听端口数量（{}）一致",
            target.len(),
            listen.len()
        )),
    }
}

/// 解析监听地址；空白表示未指定。
fn parse_listen_ip(text: &str) -> Result<Option<IpAddr>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<IpAddr>()
        .map(Some)
        .map_err(|_| format!("无效的监听地址: {text}"))
}

/// 校验目标主机：可以是 IP，或符合 DNS 标签规则的域名。
fn validate_host(host: &str) -> Result<(), String> {
    if host.is_empty() {
        return Err("目标地址不能为空".to_string());
    }
    if host.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    let valid_length = host.len() <= MAX_HOST_LEN;
    let valid_labels = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= MAX_LABEL_LEN
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    });
    if valid_length && valid_labels {
        Ok(())
    } else {
        Err(format!("无效的目标地址: {host}"))
    }
}

/// 判断转发计划是否会指向自身：目标是回环、未指定或与监听地址相同的主机，且目标端口是本规则的某个监听端口。
///
/// 这是基础版检测，不会解析域名，也不检测本机其他网卡地址，因此只能覆盖最常见的误配置。
fn points_to_self(plan: &Plan) -> bool {
    let host_is_local = if plan.target_host.eq_ignore_ascii_case("localhost") {
        true
    } else {
        plan.target_host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback() || ip.is_unspecified() || Some(ip) == plan.listen_ip)
            .unwrap_or(false)
    };
    if !host_is_local {
        return false;
    }
    plan.port_pairs
        .iter()
        .any(|(_, target)| plan.port_pairs.iter().any(|(listen, _)| listen == target))
}

/// 检查整数是否落在闭区间 `[min, max]` 内，越界时返回带字段名的错误信息。
fn check_range(name: &str, value: u32, min: u32, max: u32) -> Result<(), String> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(format!("{name} 必须在 {min} 到 {max} 之间"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一个可通过校验的基础规则，测试用例在此基础上修改字段。
    fn base_spec() -> RuleSpec {
        RuleSpec {
            networks: vec![Network::Tcp4, Network::Udp4],
            listen_ports: "18888".to_string(),
            target_host: "192.168.6.236".to_string(),
            target_port: "8080".to_string(),
            ..RuleSpec::default()
        }
    }

    #[test]
    fn 解析端口_支持单端口与区间并去重排序() {
        assert_eq!(parse_ports("80,22,20000-20002").unwrap(), vec![22, 80, 20000, 20001, 20002]);
        assert_eq!(parse_ports(" 443 , 443 ,").unwrap(), vec![443]);
    }

    #[test]
    fn 解析端口_非法输入报错() {
        assert!(parse_ports("").is_err());
        assert!(parse_ports("0").is_err());
        assert!(parse_ports("70000").is_err());
        assert!(parse_ports("20010-20000").is_err());
        assert!(parse_ports("abc").is_err());
    }

    #[test]
    fn 端口映射_单目标端口与一一对应() {
        assert_eq!(map_ports(&[1, 2], &[9]).unwrap(), vec![(1, 9), (2, 9)]);
        assert_eq!(map_ports(&[1, 2], &[9, 10]).unwrap(), vec![(1, 9), (2, 10)]);
        assert!(map_ports(&[1, 2, 3], &[9, 10]).is_err());
    }

    #[test]
    fn 合法规则生成计划() {
        let plan = plan(&base_spec(), &Settings::default()).unwrap();
        assert_eq!(plan.networks, vec![Network::Tcp4, Network::Udp4]);
        assert_eq!(plan.port_pairs, vec![(18888, 8080)]);
        assert_eq!(plan.listener_count(), 2);
    }

    #[test]
    fn 转发类型为空或地址族不一致时报错() {
        let mut spec = base_spec();
        spec.networks.clear();
        assert!(plan(&spec, &Settings::default()).is_err());

        let mut spec = base_spec();
        spec.listen_addr = "::1".to_string();
        assert!(plan(&spec, &Settings::default()).is_err());
    }

    #[test]
    fn 监听数量超过全局上限时报错() {
        let settings = Settings {
            max_listeners: 1,
            ..Settings::default()
        };
        assert!(plan(&base_spec(), &settings).is_err());
    }

    #[test]
    fn 自身转发检测默认开启_可通过开关关闭() {
        let mut spec = base_spec();
        spec.target_host = "127.0.0.1".to_string();
        spec.target_port = "18888".to_string();
        assert!(plan(&spec, &Settings::default()).is_err());

        spec.disable_self_check = true;
        assert!(plan(&spec, &Settings::default()).is_ok());
    }

    #[test]
    fn 目标主机校验() {
        assert!(validate_host("example.com").is_ok());
        assert!(validate_host("10.0.0.1").is_ok());
        assert!(validate_host("fe80::1").is_ok());
        assert!(validate_host("").is_err());
        assert!(validate_host("bad host").is_err());
        assert!(validate_host("a..b").is_err());
    }

    #[test]
    fn 全局设置范围校验() {
        assert!(Settings::default().validate().is_ok());
        let settings = Settings {
            per_ip_max_connections: 0,
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
    }
}
