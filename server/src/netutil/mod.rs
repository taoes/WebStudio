//! 通用网络能力：IP 地址获取与 HTTP 客户端构造。
//!
//! 本模块不依赖任何业务模块（DDNS、端口转发等），可被多方复用：
//!
//! - [`ip`]：按协议族（IPv4/IPv6）从本机网卡或外部接口获取公网 IP。
//! - [`http`]：构造限定协议族、超时与代理的 `reqwest` 客户端。
//! - [`ip_filter`]：IP 地址与网段的黑白名单判断，端口转发与 Web 访问管理共用。
//!
//! 业务模块只调用这里的函数，不反过来依赖业务模块，避免耦合。

pub mod http;
pub mod ip_filter;
pub mod ip;

use std::fmt;

/// IP 协议族。用于限定地址类型，也用于强制 HTTP 请求走 IPv4 或 IPv6 连接。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpFamily {
    /// IPv4 地址。
    V4,
    /// IPv6 地址。
    V6,
}

impl fmt::Display for IpFamily {
    /// 以 `IPv4` / `IPv6` 形式展示，用于错误信息。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V4 => write!(f, "IPv4"),
            Self::V6 => write!(f, "IPv6"),
        }
    }
}

/// 通用网络模块的错误类型。
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    /// 读取本机网卡信息失败。
    #[error("读取网卡信息失败: {0}")]
    Interface(String),
    /// 指定网卡上没有符合条件的地址（网卡不存在，或没有该协议族的可用地址）。
    #[error("网卡 {nic} 上没有符合条件的 {family} 地址")]
    NoLocalAddress {
        /// 网卡名。
        nic: String,
        /// 协议族。
        family: IpFamily,
    },
    /// 序号超出该网卡可用地址的数量。错误文本写明序号与实际数量，便于用户判断该改哪一项。
    #[error("序号 {index} 超出范围：网卡 {nic} 上只有 {count} 个可用的 {family} 地址")]
    SelectorOutOfRange {
        /// 网卡名。
        nic: String,
        /// 协议族。
        family: IpFamily,
        /// 用户填写的序号（从 1 开始）。
        index: usize,
        /// 该网卡上可用地址的数量。
        count: usize,
    },
    /// 匹配规则没有命中该网卡上的任何可用地址。
    #[error("匹配规则 {rule} 没有命中网卡 {nic} 上的任何可用 {family} 地址（共 {count} 个）")]
    RuleNoMatch {
        /// 网卡名。
        nic: String,
        /// 协议族。
        family: IpFamily,
        /// 规则原文。
        rule: String,
        /// 该网卡上可用地址的数量。
        count: usize,
    },
    /// 外部接口请求失败，内容为面向用户的说明。
    #[error("{0}")]
    Http(String),
    /// 外部接口返回内容中找不到符合协议族的地址。
    #[error("接口 {url} 的返回内容中没有 {family} 地址")]
    NoRemoteAddress {
        /// 接口地址。
        url: String,
        /// 协议族。
        family: IpFamily,
    },
    /// 调用方给出的参数不合法（如代理地址格式错误）。
    #[error("{0}")]
    InvalidArgument(String),
}
