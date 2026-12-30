//! 网络唤醒设备的数据模型与输入规范化。
//!
//! 一个设备保存名称、网卡 MAC（可多个）、广播地址（可多个，留空表示使用本机所有广播地址）、
//! 发送端口与重复次数。输入在进入存储前统一规范化：MAC 转为小写冒号格式，IP 去重，数值做范围检查，
//! 这样存储中的内容与发送时使用的内容保持一致。

use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use super::error::WolError;

/// 端口缺省值。魔术包的常用端口是 9，与 lucky 一致。
pub const DEFAULT_PORT: u16 = 9;
/// 重复次数缺省值。每次唤醒时整组魔术包发送的轮数。
pub const DEFAULT_REPEAT: u32 = 5;
/// 重复次数上限，避免误填过大造成大量广播。
pub const MAX_REPEAT: u32 = 10;
/// 设备名称最多字符数。
pub const MAX_NAME_CHARS: usize = 32;

/// 已保存的网络唤醒设备。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// 设备唯一标识，服务端生成。
    pub id: String,
    /// 设备名称。留空时使用第一个 MAC 地址作为名称。
    pub name: String,
    /// 网卡 MAC 地址列表，统一为小写冒号格式，如 `ea:75:7a:03:5b:c3`。至少一个。
    pub macs: Vec<String>,
    /// 广播地址列表（IPv4）。为空时向本机所有 IPv4 广播地址发送。
    /// 非空时只向其中与本机网段匹配的地址发送，与 lucky 的行为一致。
    pub broadcast_ips: Vec<String>,
    /// 发送魔术包的 UDP 端口，取值 1 到 65535，缺省 9。
    pub port: u16,
    /// 每个 MAC 的发送轮数，取值 1 到 [`MAX_REPEAT`]，缺省 [`DEFAULT_REPEAT`]。
    pub repeat: u32,
    /// 最后一次修改的 Unix 时间戳（秒）。
    pub updated_at: i64,
}

impl Device {
    /// 配置文件中的记录是否可用。不可用的记录在加载时被跳过，见 `store::load`。
    pub fn is_valid(&self) -> bool {
        !self.macs.is_empty()
            && self.macs.iter().all(|mac| mac_bytes(mac).is_some())
            && self.broadcast_ips.iter().all(|ip| ip.parse::<Ipv4Addr>().is_ok())
            && self.port >= 1
            && (1..=MAX_REPEAT).contains(&self.repeat)
    }
}

/// 经过规范化的设备输入，尚未分配 id 与修改时间。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDraft {
    /// 设备名称（已处理留空）。
    pub name: String,
    /// 规范化后的 MAC 列表。
    pub macs: Vec<String>,
    /// 规范化后的广播地址列表。
    pub broadcast_ips: Vec<String>,
    /// 端口。
    pub port: u16,
    /// 重复次数。
    pub repeat: u32,
}

impl DeviceDraft {
    /// 由表单原始文本构造草稿。
    ///
    /// - `macs` 与 `broadcast_ips` 可以用空格、逗号、分号或换行分隔，支持中文逗号与分号；
    /// - `port` 与 `repeat` 为空时使用缺省值，非空时必须在有效范围内。
    pub fn new(
        name: &str,
        macs: &str,
        broadcast_ips: &str,
        port: Option<i64>,
        repeat: Option<i64>,
    ) -> Result<Self, WolError> {
        let macs = parse_macs(macs)?;
        let name = normalize_name(name, &macs)?;
        Ok(Self {
            name,
            macs,
            broadcast_ips: parse_broadcast_ips(broadcast_ips)?,
            port: parse_port(port)?,
            repeat: parse_repeat(repeat)?,
        })
    }

    /// 补上标识与修改时间，得到可保存的设备。
    pub fn into_device(self, id: String, updated_at: i64) -> Device {
        Device {
            id,
            name: self.name,
            macs: self.macs,
            broadcast_ips: self.broadcast_ips,
            port: self.port,
            repeat: self.repeat,
            updated_at,
        }
    }
}

/// 设备名称：去掉首尾空白，超过长度上限报错；留空时使用第一个 MAC 地址。
fn normalize_name(name: &str, macs: &[String]) -> Result<String, WolError> {
    let trimmed = name.trim();
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(WolError::Invalid(format!("设备名称不能超过 {MAX_NAME_CHARS} 个字符")));
    }
    if trimmed.is_empty() {
        // 调用方已保证 macs 非空（见 parse_macs），这里取第一个作为默认名称。
        return Ok(macs.first().cloned().unwrap_or_default());
    }
    Ok(trimmed.to_string())
}

/// 把文本拆分为待解析的记录：按空白、英文或中文的逗号与分号切分，丢弃空段。
fn split_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '；'))
        .filter(|token| !token.is_empty())
}

/// 解析 MAC 列表。去重后保留输入顺序；为空时报错。
pub fn parse_macs(text: &str) -> Result<Vec<String>, WolError> {
    let mut macs: Vec<String> = Vec::new();
    for token in split_tokens(text) {
        let mac = normalize_mac(token)
            .ok_or_else(|| WolError::Invalid(format!("MAC 地址格式不正确: {token}")))?;
        if !macs.contains(&mac) {
            macs.push(mac);
        }
    }
    if macs.is_empty() {
        return Err(WolError::Invalid("请填写至少一个网卡 MAC 地址".to_string()));
    }
    Ok(macs)
}

/// 解析广播地址列表。只接受 IPv4，去重后保留输入顺序；允许为空。
pub fn parse_broadcast_ips(text: &str) -> Result<Vec<String>, WolError> {
    let mut ips: Vec<String> = Vec::new();
    for token in split_tokens(text) {
        let ip: Ipv4Addr = token
            .parse()
            .map_err(|_| WolError::Invalid(format!("广播地址不是合法的 IPv4 地址: {token}")))?;
        let canonical = ip.to_string();
        if !ips.contains(&canonical) {
            ips.push(canonical);
        }
    }
    Ok(ips)
}

/// 端口：空时使用缺省值，非空时必须在 1 到 65535 之间。
fn parse_port(port: Option<i64>) -> Result<u16, WolError> {
    match port {
        None => Ok(DEFAULT_PORT),
        Some(value) => u16::try_from(value)
            .ok()
            .filter(|port| *port >= 1)
            .ok_or_else(|| WolError::Invalid("端口必须在 1 到 65535 之间".to_string())),
    }
}

/// 重复次数：空时使用缺省值，非空时必须在 1 到 [`MAX_REPEAT`] 之间。
fn parse_repeat(repeat: Option<i64>) -> Result<u32, WolError> {
    match repeat {
        None => Ok(DEFAULT_REPEAT),
        Some(value) => u32::try_from(value)
            .ok()
            .filter(|repeat| (1..=MAX_REPEAT).contains(repeat))
            .ok_or_else(|| WolError::Invalid(format!("重复次数必须在 1 到 {MAX_REPEAT} 之间"))),
    }
}

/// 把一个 MAC 地址规范化为小写冒号格式。
///
/// 接受 `:` 或 `-` 作为分隔符，每段必须是两位十六进制数；不合法时返回 `None`。
pub fn normalize_mac(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.split([':', '-']).collect();
    if parts.len() != 6 {
        return None;
    }
    if parts
        .iter()
        .any(|part| part.len() != 2 || !part.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(
        parts
            .iter()
            .map(|part| part.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(":"),
    )
}

/// 把规范化后的 MAC 文本解析为 6 个字节，用于构造魔术包。
pub fn mac_bytes(mac: &str) -> Option<[u8; 6]> {
    let mut bytes = [0u8; 6];
    let parts: Vec<&str> = mac.split(':').collect();
    if parts.len() != 6 {
        return None;
    }
    for (slot, part) in bytes.iter_mut().zip(parts) {
        *slot = u8::from_str_radix(part, 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_统一为小写冒号格式() {
        assert_eq!(normalize_mac("EA-75-7A-03-5B-C3").as_deref(), Some("ea:75:7a:03:5b:c3"));
        assert_eq!(normalize_mac("ea:75:7a:03:5b"), None);
        assert_eq!(normalize_mac("ea:75:7a:03:5b:zz"), None);
        assert_eq!(normalize_mac("ea:75:7a:03:5b:c3:00"), None);
    }

    #[test]
    fn mac_列表支持多种分隔符_去重并保持顺序() {
        let macs = parse_macs("ea:75:7a:03:5b:c3，AA-BB-CC-DD-EE-FF;ea:75:7a:03:5b:c3\n11:22:33:44:55:66")
            .expect("应当解析成功");
        assert_eq!(
            macs,
            vec!["ea:75:7a:03:5b:c3", "aa:bb:cc:dd:ee:ff", "11:22:33:44:55:66"]
        );
    }

    #[test]
    fn mac_为空或含非法项时报错() {
        assert!(parse_macs("  \n ").is_err());
        assert!(parse_macs("ea:75:7a:03:5b:c3 not-a-mac").is_err());
    }

    #[test]
    fn 广播地址只接受_ipv4_并去重() {
        let ips = parse_broadcast_ips("192.168.1.255, 192.168.1.255 10.0.0.255").expect("应当解析成功");
        assert_eq!(ips, vec!["192.168.1.255", "10.0.0.255"]);
        assert!(parse_broadcast_ips("::1").is_err());
        assert!(parse_broadcast_ips("").expect("允许为空").is_empty());
    }

    #[test]
    fn 端口与重复次数缺省与范围检查() {
        assert_eq!(parse_port(None).unwrap(), DEFAULT_PORT);
        assert_eq!(parse_port(Some(65535)).unwrap(), 65535);
        assert!(parse_port(Some(0)).is_err());
        assert!(parse_port(Some(65536)).is_err());
        assert_eq!(parse_repeat(None).unwrap(), DEFAULT_REPEAT);
        assert!(parse_repeat(Some(0)).is_err());
        assert!(parse_repeat(Some(MAX_REPEAT as i64 + 1)).is_err());
    }

    #[test]
    fn 名称留空时使用第一个_mac() {
        let draft = DeviceDraft::new("  ", "ea:75:7a:03:5b:c3", "", None, None).expect("应当成功");
        assert_eq!(draft.name, "ea:75:7a:03:5b:c3");
        assert_eq!(draft.port, DEFAULT_PORT);
        assert_eq!(draft.repeat, DEFAULT_REPEAT);
    }

    #[test]
    fn mac_字节解析与规范化结果一致() {
        assert_eq!(mac_bytes("ea:75:7a:03:5b:c3"), Some([0xea, 0x75, 0x7a, 0x03, 0x5b, 0xc3]));
        assert_eq!(mac_bytes("ea:75:7a:03:5b"), None);
    }
}
