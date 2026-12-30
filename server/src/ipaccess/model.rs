//! IP 访问管理的数据模型与输入校验。

use serde::{Deserialize, Serialize};

use super::error::IpAccessError;
use crate::netutil::ip_filter;

/// 备注的最大字符数。
pub const REMARK_MAX_CHARS: usize = 64;

/// 访问模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccessMode {
    /// 关闭：不做 IP 限制（默认）。
    #[default]
    Off,
    /// 白名单：只允许白名单内的 IP 访问。
    Whitelist,
    /// 黑名单：禁止黑名单内的 IP 访问，其余放行。
    Blacklist,
}

/// 名单种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ListKind {
    /// 白名单。
    Whitelist,
    /// 黑名单。
    Blacklist,
}

impl ListKind {
    /// 从接口路径段解析名单种类，取值只能是 `whitelist` 或 `blacklist`。
    pub fn parse(text: &str) -> Result<Self, IpAccessError> {
        match text {
            "whitelist" => Ok(Self::Whitelist),
            "blacklist" => Ok(Self::Blacklist),
            _ => Err(IpAccessError::NotFound(format!("名单类型 {text}"))),
        }
    }
}

/// 名单中的一条规则，对应 `ipaccess.toml` 中 `[whitelist]` / `[blacklist]` 的 `list` 项。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// 规则 id，由服务端生成。
    pub id: String,
    /// 规范化后的 IP 或网段（如 `192.168.1.10`、`10.0.0.0/8`）。
    pub ip: String,
    /// 备注。
    pub remark: String,
}

/// 规范化备注：去掉首尾空白，并限制长度。
pub fn normalize_remark(raw: &str) -> Result<String, IpAccessError> {
    let remark = raw.trim().to_string();
    if remark.chars().count() > REMARK_MAX_CHARS {
        return Err(IpAccessError::Invalid(format!("备注不能超过 {REMARK_MAX_CHARS} 个字符")));
    }
    Ok(remark)
}

/// 规范化 IP 或网段输入。非法时返回面向用户的错误。
pub fn normalize_ip(raw: &str) -> Result<String, IpAccessError> {
    ip_filter::normalize_entry(raw).map_err(IpAccessError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 名单种类只接受两种路径段() {
        assert_eq!(ListKind::parse("whitelist").unwrap(), ListKind::Whitelist);
        assert_eq!(ListKind::parse("blacklist").unwrap(), ListKind::Blacklist);
        assert!(matches!(ListKind::parse("other"), Err(IpAccessError::NotFound(_))));
    }

    #[test]
    fn ip_输入会被规范化() {
        assert_eq!(normalize_ip(" 10.1.2.3/8 ").unwrap(), "10.0.0.0/8");
        assert!(normalize_ip("not-ip").is_err());
    }
}
