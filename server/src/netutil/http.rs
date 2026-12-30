//! HTTP 客户端构造。
//!
//! 统一在这里设置超时、协议族与代理，调用方只描述“要哪种协议族、走不走代理”，
//! 不直接接触 `reqwest` 的构建细节。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use super::{IpFamily, NetError};

/// 构造 HTTP 客户端。
///
/// - `family`：为 `Some` 时强制使用该协议族建立连接（通过绑定未指定地址实现），
///   保证“取 IPv4 就一定走 IPv4”，避免双栈主机上结果不确定。为 `None` 时由系统选择。
/// - `timeout`：整次请求的超时时间。
/// - `proxy`：为空或仅空白时不使用代理；否则必须是 `http://`、`https://` 或 `socks5://` 地址。
pub fn client(timeout: Duration, family: Option<IpFamily>, proxy: &str) -> Result<reqwest::Client, NetError> {
    let mut builder = reqwest::Client::builder().timeout(timeout).connect_timeout(timeout);
    builder = match family {
        Some(IpFamily::V4) => builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
        Some(IpFamily::V6) => builder.local_address(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
        None => builder,
    };
    let proxy = proxy.trim();
    if !proxy.is_empty() {
        if !(proxy.starts_with("http://") || proxy.starts_with("https://") || proxy.starts_with("socks5://")) {
            return Err(NetError::InvalidArgument(format!(
                "代理地址必须以 http://、https:// 或 socks5:// 开头: {proxy}"
            )));
        }
        let proxy = reqwest::Proxy::all(proxy).map_err(|err| NetError::InvalidArgument(format!("代理地址无效: {err}")))?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|err| NetError::Http(format!("创建 HTTP 客户端失败: {err}")))
}
