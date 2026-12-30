//! 文件服务的数据模型与校验规则。
//!
//! 这些类型同时是 `fileservice.toml` 的存储结构（snake_case 键），
//! 对前端的 JSON 视图在 `api/fileservice.rs` 中单独转换，避免两种命名风格互相影响。

use std::net::IpAddr;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// WebDAV 缺省端口。管理员可在页面修改；缺省关闭。
pub const DEFAULT_WEBDAV_PORT: u16 = 5005;
/// WebDAV 缺省监听地址：全部网卡，便于局域网内其他设备访问。
pub const DEFAULT_LISTEN_IP: &str = "0.0.0.0";
/// 允许配置的最小端口，低于 1024 的特权端口需要 root 权限，不在页面允许范围内。
pub const MIN_PORT: u16 = 1024;
/// 共享目录名与用户名的最大长度。
pub const NAME_MAX_LEN: usize = 32;

/// WebDAV 服务设置，对应 `[webdav]` 段。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebDavSettings {
    /// 是否启用 WebDAV，缺省关闭。
    pub enabled: bool,
    /// 监听 IP 文本形式，缺省 `0.0.0.0`。
    pub listen_ip: String,
    /// 监听端口，缺省 5005，取值 1024–65535。
    pub port: u16,
}

impl Default for WebDavSettings {
    /// 缺省值：关闭，监听全部网卡的 5005 端口。
    fn default() -> Self {
        Self {
            enabled: false,
            listen_ip: DEFAULT_LISTEN_IP.to_string(),
            port: DEFAULT_WEBDAV_PORT,
        }
    }
}

impl WebDavSettings {
    /// 校验设置：监听 IP 必须能解析，端口不得低于 [`MIN_PORT`]。
    ///
    /// 返回的错误消息直接展示给用户。
    pub fn validate(&self) -> Result<(), String> {
        self.listen_ip
            .trim()
            .parse::<IpAddr>()
            .map_err(|_| format!("监听 IP 格式不正确: {}", self.listen_ip))?;
        if self.port < MIN_PORT {
            return Err(format!("端口需在 {MIN_PORT}-65535 之间"));
        }
        Ok(())
    }
}

/// 共享目录：把本地目录以 `/{name}` 的形式暴露给 WebDAV 等协议。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mount {
    /// 目录 id，仅用于管理，创建时生成。
    pub id: String,
    /// 对外名称，即访问路径的第一段，只允许字母、数字、下划线与连字符。
    pub name: String,
    /// 本地绝对路径，保存时必须是存在的目录。
    pub path: String,
}

/// 用户对某个共享目录的授权。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// 授权的共享目录 id。
    pub mount_id: String,
    /// 是否允许写入（上传、新建、删除、重命名）；false 为只读。
    pub writable: bool,
}

/// 文件服务用户，与 WebStudio 管理员账号相互独立。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// 用户 id，创建时生成。
    pub id: String,
    /// 登录用户名，唯一。
    pub username: String,
    /// argon2id 密码哈希，不保存明文。
    pub password_hash: String,
    /// 可访问的共享目录列表，同一目录只保留一条。
    pub grants: Vec<Grant>,
}

/// 校验共享目录名：非空、不超过 [`NAME_MAX_LEN`]，只含字母、数字、下划线和连字符。
pub fn validate_mount_name(name: &str) -> Result<(), String> {
    let ok_chars = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if name.is_empty() || name.len() > NAME_MAX_LEN || !ok_chars {
        return Err(format!(
            "共享目录名需为 1-{NAME_MAX_LEN} 位字母、数字、下划线或连字符"
        ));
    }
    Ok(())
}

/// 校验共享目录的本地路径：必须是绝对路径，且指向一个存在的目录。
pub fn validate_mount_path(path: &str) -> Result<(), String> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("共享目录路径必须是绝对路径".to_string());
    }
    if !path.is_dir() {
        return Err(format!("目录不存在或不是文件夹: {}", path.display()));
    }
    Ok(())
}

/// 校验用户名：非空、不超过 [`NAME_MAX_LEN`]，只含字母、数字、点、下划线和连字符。
pub fn validate_username(username: &str) -> Result<(), String> {
    let ok_chars = username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if username.is_empty() || username.len() > NAME_MAX_LEN || !ok_chars {
        return Err(format!(
            "用户名需为 1-{NAME_MAX_LEN} 位字母、数字、点、下划线或连字符"
        ));
    }
    Ok(())
}

/// FTP 缺省控制端口，与 lucky 页面的缺省值一致。
pub const DEFAULT_FTP_PORT: u16 = 12121;
/// FTP 被动模式缺省起始端口。
pub const DEFAULT_PASSIVE_START: u16 = 12122;
/// FTP 被动模式缺省结束端口（含）。
pub const DEFAULT_PASSIVE_END: u16 = 12132;
/// 允许的 IP 版本取值：双栈、仅 IPv4、仅 IPv6。
pub const IP_VERSIONS: [&str; 3] = ["dual", "ipv4", "ipv6"];

/// FTP 服务设置，对应 `[ftp]` 段。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FtpSettings {
    /// 是否启用 FTP，缺省关闭。
    pub enabled: bool,
    /// 服务类型：`dual`（IPv4 与 IPv6）、`ipv4` 或 `ipv6`。
    pub ip_version: String,
    /// 控制端口，取值 1024–65535。
    pub port: u16,
    /// 被动模式起始端口（含），取值 1024–65535。
    pub passive_start: u16,
    /// 被动模式结束端口（含），不小于起始端口。
    pub passive_end: u16,
    /// 是否在 Linux 上通过 iptables 自动放行控制端口与被动端口段，缺省关闭。
    pub firewall_auto_open: bool,
    /// 被动模式对外通告的 IPv4 地址（NAT 或多网卡时使用）；留空则使用控制连接的本地地址。
    pub passive_host: String,
}

impl Default for FtpSettings {
    /// 缺省值：关闭，双栈，控制端口 12121，被动端口 12122–12132，不自动放行防火墙。
    fn default() -> Self {
        Self {
            enabled: false,
            ip_version: "dual".to_string(),
            port: DEFAULT_FTP_PORT,
            passive_start: DEFAULT_PASSIVE_START,
            passive_end: DEFAULT_PASSIVE_END,
            firewall_auto_open: false,
            passive_host: String::new(),
        }
    }
}

impl FtpSettings {
    /// 校验设置。错误消息直接展示给用户。
    ///
    /// 被动端口段不能包含控制端口，否则两个监听会争用同一端口。
    pub fn validate(&self) -> Result<(), String> {
        if !IP_VERSIONS.contains(&self.ip_version.as_str()) {
            return Err("服务类型不正确".to_string());
        }
        if self.port < MIN_PORT {
            return Err(format!("控制端口需在 {MIN_PORT}-65535 之间"));
        }
        if self.passive_start < MIN_PORT || self.passive_end < MIN_PORT {
            return Err(format!("被动模式端口需在 {MIN_PORT}-65535 之间"));
        }
        if self.passive_end < self.passive_start {
            return Err("被动模式结束端口不能小于起始端口".to_string());
        }
        if (self.passive_start..=self.passive_end).contains(&self.port) {
            return Err("控制端口不能位于被动模式端口段内".to_string());
        }
        let host = self.passive_host.trim();
        if !host.is_empty() {
            host.parse::<std::net::Ipv4Addr>()
                .map_err(|_| "被动模式对外地址需为 IPv4 地址，或留空".to_string())?;
        }
        Ok(())
    }

    /// 按服务类型返回监听地址。双栈与仅 IPv6 使用 `::`，双栈模式依赖系统默认的 IPv4 映射行为。
    pub fn listen_ip(&self) -> IpAddr {
        match self.ip_version.as_str() {
            "ipv4" => IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
            _ => IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED),
        }
    }
}

/// DLNA 缺省 HTTP 端口（设备描述、内容目录控制与媒体文件共用）。
pub const DEFAULT_DLNA_PORT: u16 = 8200;
/// DLNA 设备名称（电视、播放器上显示的名字）的缺省值。
pub const DEFAULT_DLNA_NAME: &str = "WebStudio";
/// DLNA 设备名称的最大字符数。
pub const DLNA_NAME_MAX_CHARS: usize = 64;

/// DLNA 媒体服务设置，对应 `[dlna]` 段。
///
/// 只共享 `mount_ids` 中列出的共享目录，且全部为只读；DLNA 协议本身没有认证，
/// 因此只应在可信局域网内开启。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DlnaSettings {
    /// 是否启用 DLNA，缺省关闭。
    pub enabled: bool,
    /// HTTP 端口，取值 1024–65535，缺省 8200。
    pub port: u16,
    /// 设备名称，取值 1–64 个字符，不含控制字符。
    pub friendly_name: String,
    /// 设备 UUID。首次加载时生成并持久化，保证客户端重启后仍识别为同一设备；不由界面修改。
    pub uuid: String,
    /// 对外共享的共享目录 id 列表，空表示不共享任何目录。
    pub mount_ids: Vec<String>,
}

impl Default for DlnaSettings {
    /// 缺省值：关闭，端口 8200，名称为 WebStudio，不共享任何目录。
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_DLNA_PORT,
            friendly_name: DEFAULT_DLNA_NAME.to_string(),
            uuid: String::new(),
            mount_ids: Vec::new(),
        }
    }
}

impl DlnaSettings {
    /// 校验端口与设备名称。共享目录 id 是否存在由管理器检查，这里不接触目录列表。
    pub fn validate(&self) -> Result<(), String> {
        if self.port < MIN_PORT {
            return Err(format!("DLNA 端口需在 {MIN_PORT}-65535 之间"));
        }
        let name = self.friendly_name.trim();
        if name.is_empty() || name.chars().count() > DLNA_NAME_MAX_CHARS {
            return Err(format!("设备名称需为 1-{DLNA_NAME_MAX_CHARS} 个字符"));
        }
        if name.chars().any(char::is_control) {
            return Err("设备名称不能包含控制字符".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod ftp_tests {
    use super::*;

    #[test]
    fn 缺省_ftp_设置合法且默认关闭() {
        let settings = FtpSettings::default();
        assert!(!settings.enabled);
        assert!(!settings.firewall_auto_open);
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn 被动端口段不能包含控制端口() {
        let settings = FtpSettings {
            port: 12125,
            passive_start: 12122,
            passive_end: 12132,
            ..FtpSettings::default()
        };
        assert!(settings.validate().is_err());
    }

    #[test]
    fn 端口与段的范围校验() {
        let low = FtpSettings {
            port: 21,
            ..FtpSettings::default()
        };
        assert!(low.validate().is_err(), "低于 1024 的控制端口应被拒绝");
        let reversed = FtpSettings {
            passive_start: 13000,
            passive_end: 12999,
            ..FtpSettings::default()
        };
        assert!(reversed.validate().is_err(), "结束端口小于起始端口应被拒绝");
        let bad_type = FtpSettings {
            ip_version: "both".to_string(),
            ..FtpSettings::default()
        };
        assert!(bad_type.validate().is_err());
    }

    #[test]
    fn 被动对外地址只接受_ipv4_或留空() {
        let v6 = FtpSettings {
            passive_host: "::1".to_string(),
            ..FtpSettings::default()
        };
        assert!(v6.validate().is_err());
        let v4 = FtpSettings {
            passive_host: "192.168.1.10".to_string(),
            ..FtpSettings::default()
        };
        assert!(v4.validate().is_ok());
    }

    #[test]
    fn 监听地址随服务类型变化() {
        let ipv4 = FtpSettings {
            ip_version: "ipv4".to_string(),
            ..FtpSettings::default()
        };
        assert_eq!(ipv4.listen_ip().to_string(), "0.0.0.0");
        assert_eq!(FtpSettings::default().listen_ip().to_string(), "::");
    }
}
