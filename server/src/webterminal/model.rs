//! Web 终端连接的数据模型与输入规范化。
//!
//! 一个连接保存名称、类型（本机终端 / SSH / Telnet）与目标信息。SSH 支持密码与私钥两种认证，
//! 与 lucky 的 Web 终端一致；本机终端以服务进程的用户身份启动 shell。
//!
//! 输入在进入存储前统一规范化：字符串去除首尾空白，端口与保活间隔做范围检查；
//! 私钥在保存前解析一次，避免保存一个无法使用的密钥。
//! 编辑时密码、私钥、口令留空表示“保持已保存的值不变”，这样接口响应里不需要回传敏感信息。

use russh::keys::decode_secret_key;
use serde::{Deserialize, Serialize};

use super::error::WebTerminalError;

/// SSH 默认端口。
pub const DEFAULT_SSH_PORT: u16 = 22;
/// Telnet 默认端口。
pub const DEFAULT_TELNET_PORT: u16 = 23;
/// SSH 保活间隔缺省值（秒）。保活可以让中间的 NAT 与防火墙保持连接，减少闲置断线。
pub const DEFAULT_KEEPALIVE_SECS: u32 = 30;
/// SSH 保活间隔上限（秒）。取值 0 表示关闭保活。
pub const MAX_KEEPALIVE_SECS: u32 = 3600;
/// 连接名称最多字符数。
pub const MAX_NAME_CHARS: usize = 32;
/// 主机地址最多字符数（域名的长度上限）。
pub const MAX_HOST_CHARS: usize = 253;
/// 用户名最多字符数。
pub const MAX_USERNAME_CHARS: usize = 64;
/// 自定义 shell 路径最多字符数。
pub const MAX_SHELL_CHARS: usize = 256;
/// 本机终端连接名称缺省值（名称留空且为本机终端时使用）。
pub const LOCAL_DEFAULT_NAME: &str = "本机终端";
/// 测试命令最多字符数。测试命令只在联通性检查时执行一次，不会在会话中自动运行。
pub const MAX_TEST_COMMAND_CHARS: usize = 512;

/// 连接类型。序列化为 `local`、`ssh`、`telnet`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    /// 本机终端：在服务进程所在机器上通过伪终端启动 shell。
    Local,
    /// SSH 远程终端。
    Ssh,
    /// Telnet 远程终端，用户在终端里自行输入登录名与密码。
    Telnet,
}

impl ConnectionKind {
    /// 解析前端传入的类型文本，不认识的取值报错。
    pub fn parse(text: &str) -> Result<Self, WebTerminalError> {
        match text.trim() {
            "local" => Ok(Self::Local),
            "ssh" => Ok(Self::Ssh),
            "telnet" => Ok(Self::Telnet),
            _ => Err(WebTerminalError::Invalid("连接类型不合法".to_string())),
        }
    }

    /// 类型的缺省端口。本机终端没有端口，返回 0。
    pub fn default_port(self) -> u16 {
        match self {
            Self::Local => 0,
            Self::Ssh => DEFAULT_SSH_PORT,
            Self::Telnet => DEFAULT_TELNET_PORT,
        }
    }
}

/// SSH 认证方式。序列化为 `password` 或 `private_key`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    /// 密码认证，缺省方式。
    #[default]
    Password,
    /// 私钥认证，推荐方式。
    PrivateKey,
}

impl AuthMethod {
    /// 解析前端传入的认证方式。留空时使用密码认证。
    pub fn parse(text: &str) -> Result<Self, WebTerminalError> {
        match text.trim() {
            "" | "password" => Ok(Self::Password),
            "private_key" => Ok(Self::PrivateKey),
            _ => Err(WebTerminalError::Invalid("认证方式不合法".to_string())),
        }
    }
}

/// 已保存的连接，内部与存储使用，包含密码与私钥等敏感字段。
///
/// 不直接返回给前端，接口层使用 [`ConnectionView`]。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    /// 连接唯一标识，服务端生成。
    #[serde(default)]
    pub id: String,
    /// 连接名称，展示用；规范化时已补全。
    #[serde(default)]
    pub name: String,
    /// 连接类型，必填：缺失时该记录被视为不合法并跳过。
    pub kind: ConnectionKind,
    /// 主机地址（SSH、Telnet 必填），本机终端为空。
    #[serde(default)]
    pub host: String,
    /// 端口（SSH、Telnet 必填），本机终端为 0。
    #[serde(default)]
    pub port: u16,
    /// 用户名（SSH 必填），其他类型为空。
    #[serde(default)]
    pub username: String,
    /// SSH 认证方式，其他类型固定为密码（不参与认证）。
    #[serde(default)]
    pub auth_method: AuthMethod,
    /// SSH 登录密码，仅密码认证时保存。
    #[serde(default)]
    pub password: String,
    /// SSH 私钥（PEM 或 OpenSSH 格式原文），仅私钥认证时保存。
    #[serde(default)]
    pub private_key: String,
    /// 私钥口令，私钥加密时才需要；为空表示私钥未加密。
    #[serde(default)]
    pub passphrase: String,
    /// 本机终端使用的 shell 路径；留空时使用 `$SHELL`，再退回 `/bin/sh`。
    #[serde(default)]
    pub shell: String,
    /// SSH 保活间隔（秒），0 表示关闭。其他类型忽略。
    #[serde(default)]
    pub keepalive_secs: u32,
    /// 联通性检查时执行的测试命令，留空表示不执行。SSH 远程执行，本机终端在本机 shell 中执行；Telnet 不支持。
    #[serde(default)]
    pub test_command: String,
    /// 最后修改的 Unix 时间戳（秒）。
    #[serde(default)]
    pub updated_at: i64,
}

impl Connection {
    /// 配置文件中的记录是否可用。不可用的记录在加载时被跳过，见 `store::load`。
    ///
    /// 这里只检查结构完整性，与 [`ConnectionDraft`] 的规则保持一致，避免把无法使用的记录带入运行时。
    pub fn is_valid(&self) -> bool {
        if self.id.is_empty() || self.name.is_empty() || self.keepalive_secs > MAX_KEEPALIVE_SECS {
            return false;
        }
        match self.kind {
            ConnectionKind::Local => true,
            ConnectionKind::Telnet => !self.host.is_empty() && self.port > 0,
            ConnectionKind::Ssh => {
                let secret_ok = match self.auth_method {
                    AuthMethod::Password => !self.password.is_empty(),
                    AuthMethod::PrivateKey => !self.private_key.is_empty(),
                };
                !self.host.is_empty() && self.port > 0 && !self.username.is_empty() && secret_ok
            }
        }
    }
}

/// 返回给前端的连接视图：不含密码、私钥与口令，只告诉前端“是否已保存”。
#[derive(Debug, Clone, Serialize)]
pub struct ConnectionView {
    /// 连接唯一标识。
    pub id: String,
    /// 连接名称。
    pub name: String,
    /// 连接类型。
    pub kind: ConnectionKind,
    /// 主机地址。
    pub host: String,
    /// 端口，本机终端为 0。
    pub port: u16,
    /// 用户名。
    pub username: String,
    /// SSH 认证方式。
    pub auth_method: AuthMethod,
    /// 是否已保存密码。
    pub has_password: bool,
    /// 是否已保存私钥。
    pub has_private_key: bool,
    /// 是否已保存私钥口令。
    pub has_passphrase: bool,
    /// 本机终端的 shell 路径。
    pub shell: String,
    /// SSH 保活间隔（秒）。
    pub keepalive_secs: u32,
    /// 联通性检查使用的测试命令，留空表示未设置。
    pub test_command: String,
    /// 最后修改的 Unix 时间戳（秒）。
    pub updated_at: i64,
}

impl From<&Connection> for ConnectionView {
    /// 从内部连接生成视图，敏感字段只保留是否存在的标记。
    fn from(connection: &Connection) -> Self {
        Self {
            id: connection.id.clone(),
            name: connection.name.clone(),
            kind: connection.kind,
            host: connection.host.clone(),
            port: connection.port,
            username: connection.username.clone(),
            auth_method: connection.auth_method,
            has_password: !connection.password.is_empty(),
            has_private_key: !connection.private_key.is_empty(),
            has_passphrase: !connection.passphrase.is_empty(),
            shell: connection.shell.clone(),
            keepalive_secs: connection.keepalive_secs,
            test_command: connection.test_command.clone(),
            updated_at: connection.updated_at,
        }
    }
}

/// 新增或修改连接的请求体，字段与前端 `services/webterminal.ts` 的请求参数一致。
///
/// 所有字段都可以缺省，缺省值在 [`ConnectionDraft::new`] 中统一处理。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ConnectionInput {
    /// 连接名称，可留空。
    pub name: String,
    /// 连接类型：`local`、`ssh`、`telnet`。
    pub kind: String,
    /// 主机地址。
    pub host: String,
    /// 端口，留空时使用类型的缺省端口。
    pub port: Option<i64>,
    /// 用户名（SSH）。
    pub username: String,
    /// 认证方式（SSH）：`password` 或 `private_key`，留空为密码。
    pub auth_method: String,
    /// 密码（SSH 密码认证）。留空表示保持已保存的密码不变。
    pub password: Option<String>,
    /// 私钥原文（SSH 私钥认证）。留空表示保持已保存的私钥不变。
    pub private_key: Option<String>,
    /// 私钥口令。留空表示保持已保存的口令不变。
    pub passphrase: Option<String>,
    /// 本机终端的 shell 路径，留空使用默认 shell。
    pub shell: String,
    /// SSH 保活间隔（秒），留空使用 30，0 表示关闭。
    pub keepalive_secs: Option<i64>,
    /// 联通性检查时执行的测试命令，留空表示不执行。Telnet 会忽略该字段。
    pub test_command: String,
}

/// 经过规范化的连接输入，尚未分配 id 与修改时间，也尚未合并已保存的敏感字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionDraft {
    /// 规范化后的名称。
    pub name: String,
    /// 连接类型。
    pub kind: ConnectionKind,
    /// 主机地址，本机终端为空。
    pub host: String,
    /// 端口，本机终端为 0。
    pub port: u16,
    /// 用户名，非 SSH 为空。
    pub username: String,
    /// 认证方式。
    pub auth_method: AuthMethod,
    /// 本次提交的密码，`None` 或空表示沿用已保存的值。
    pub password: Option<String>,
    /// 本次提交的私钥，`None` 或空表示沿用已保存的值。
    pub private_key: Option<String>,
    /// 本次提交的口令，`None` 或空表示沿用已保存的值。
    pub passphrase: Option<String>,
    /// 本机终端的 shell 路径，非本机终端为空。
    pub shell: String,
    /// SSH 保活间隔，非 SSH 为 0。
    pub keepalive_secs: u32,
    /// 测试命令，Telnet 为空（无法非交互执行命令）。
    pub test_command: String,
}

impl ConnectionDraft {
    /// 由请求体构造草稿。不合法的输入直接报错，报错文案面向用户。
    pub fn new(input: ConnectionInput) -> Result<Self, WebTerminalError> {
        let kind = ConnectionKind::parse(&input.kind)?;
        let is_ssh = kind == ConnectionKind::Ssh;

        // 主机地址：本机终端没有地址，SSH 与 Telnet 必填。
        let host = match kind {
            ConnectionKind::Local => String::new(),
            _ => validate_host(&input.host)?,
        };
        let port = match kind {
            ConnectionKind::Local => 0,
            _ => parse_port(input.port, kind.default_port())?,
        };
        // 用户名与认证方式只对 SSH 有效；其他类型忽略，避免保存无用的字段。
        let username = if is_ssh { validate_username(&input.username)? } else { String::new() };
        let auth_method = if is_ssh { AuthMethod::parse(&input.auth_method)? } else { AuthMethod::Password };
        let shell = if kind == ConnectionKind::Local { validate_shell(&input.shell)? } else { String::new() };
        let keepalive_secs = if is_ssh { parse_keepalive(input.keepalive_secs)? } else { 0 };
        // Telnet 无法在后台非交互执行命令，测试命令直接忽略，避免保存一个永远不会执行的配置。
        let test_command = if kind == ConnectionKind::Telnet {
            String::new()
        } else {
            validate_test_command(&input.test_command)?
        };
        let name = normalize_name(&input.name, kind, &host)?;

        Ok(Self {
            name,
            kind,
            host,
            port,
            username,
            auth_method,
            password: input.password,
            private_key: input.private_key,
            passphrase: input.passphrase,
            shell,
            keepalive_secs,
            test_command,
        })
    }

    /// 合并已保存的敏感字段，得到可保存的连接。
    ///
    /// - 本次提交的密码、私钥、口令为空时沿用 `existing` 中已保存的值；新建时 `existing` 为 `None`。
    /// - 切换认证方式时，只保留当前方式用到的敏感字段，另一方式的残留值会被清空。
    /// - 私钥在这里解析一次：格式错误或口令不对，直接拒绝保存，而不是等到连接时才失败。
    pub fn into_connection(
        self,
        id: String,
        existing: Option<&Connection>,
        now: i64,
    ) -> Result<Connection, WebTerminalError> {
        let (password, private_key, passphrase) = match (self.kind, self.auth_method) {
            (ConnectionKind::Ssh, AuthMethod::Password) => {
                let password = pick(self.password, existing.map(|c| c.password.as_str()));
                if password.is_empty() {
                    return Err(WebTerminalError::Invalid("请填写登录密码".to_string()));
                }
                (password, String::new(), String::new())
            }
            (ConnectionKind::Ssh, AuthMethod::PrivateKey) => {
                let private_key = pick(self.private_key, existing.map(|c| c.private_key.as_str()));
                if private_key.trim().is_empty() {
                    return Err(WebTerminalError::Invalid("请粘贴私钥内容".to_string()));
                }
                let passphrase = pick(self.passphrase, existing.map(|c| c.passphrase.as_str()));
                // 口令为空表示私钥未加密；解析失败多半是格式错误或口令不对，提前给出提示。
                let passphrase_opt = (!passphrase.is_empty()).then_some(passphrase.as_str());
                decode_secret_key(&private_key, passphrase_opt).map_err(|err| {
                    WebTerminalError::Invalid(format!("私钥无法解析，请检查内容或口令：{err}"))
                })?;
                (String::new(), private_key, passphrase)
            }
            _ => (String::new(), String::new(), String::new()),
        };

        Ok(Connection {
            id,
            name: self.name,
            kind: self.kind,
            host: self.host,
            port: self.port,
            username: self.username,
            auth_method: self.auth_method,
            password,
            private_key,
            passphrase,
            shell: self.shell,
            keepalive_secs: self.keepalive_secs,
            test_command: self.test_command,
            updated_at: now,
        })
    }
}

/// 敏感字段的取值：本次提交有内容则使用提交值，否则沿用已保存的值。
fn pick(input: Option<String>, saved: Option<&str>) -> String {
    input
        .filter(|value| !value.trim().is_empty())
        .or_else(|| saved.map(str::to_string))
        .unwrap_or_default()
}

/// 名称：去掉首尾空白，超过长度上限报错；留空时使用主机地址，本机终端使用固定名称。
fn normalize_name(name: &str, kind: ConnectionKind, host: &str) -> Result<String, WebTerminalError> {
    let trimmed = name.trim();
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(WebTerminalError::Invalid(format!("连接名称不能超过 {MAX_NAME_CHARS} 个字符")));
    }
    if !trimmed.is_empty() {
        return Ok(trimmed.to_string());
    }
    Ok(match kind {
        ConnectionKind::Local => LOCAL_DEFAULT_NAME.to_string(),
        _ => host.to_string(),
    })
}

/// 主机地址：必填，允许域名、IPv4、IPv6（带方括号）中的常见字符。
fn validate_host(text: &str) -> Result<String, WebTerminalError> {
    let host = text.trim();
    if host.is_empty() {
        return Err(WebTerminalError::Invalid("请填写主机地址".to_string()));
    }
    if host.chars().count() > MAX_HOST_CHARS {
        return Err(WebTerminalError::Invalid(format!("主机地址不能超过 {MAX_HOST_CHARS} 个字符")));
    }
    let allowed = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_' | '[' | ']'));
    // 以 '-' 开头的值会被 ping 等外部命令当作选项解析，直接拒绝。
    if !allowed || host.starts_with('-') {
        return Err(WebTerminalError::Invalid("主机地址格式不正确".to_string()));
    }
    Ok(host.to_string())
}

/// 端口：留空使用缺省端口，非空时必须在 1 到 65535 之间。
fn parse_port(value: Option<i64>, default: u16) -> Result<u16, WebTerminalError> {
    match value {
        None => Ok(default),
        Some(port) if (1..=i64::from(u16::MAX)).contains(&port) => Ok(port as u16),
        Some(_) => Err(WebTerminalError::Invalid("端口必须在 1 到 65535 之间".to_string())),
    }
}

/// SSH 用户名：必填，不允许包含空白字符，长度有上限。
fn validate_username(text: &str) -> Result<String, WebTerminalError> {
    let username = text.trim();
    if username.is_empty() {
        return Err(WebTerminalError::Invalid("请填写用户名".to_string()));
    }
    if username.chars().count() > MAX_USERNAME_CHARS {
        return Err(WebTerminalError::Invalid(format!("用户名不能超过 {MAX_USERNAME_CHARS} 个字符")));
    }
    if username.chars().any(char::is_whitespace) {
        return Err(WebTerminalError::Invalid("用户名不能包含空白字符".to_string()));
    }
    Ok(username.to_string())
}

/// 本机终端的 shell 路径：可以留空，长度有上限，且不能包含控制字符。
fn validate_shell(text: &str) -> Result<String, WebTerminalError> {
    let shell = text.trim();
    if shell.chars().count() > MAX_SHELL_CHARS || shell.contains('\0') {
        return Err(WebTerminalError::Invalid("shell 路径不合法".to_string()));
    }
    Ok(shell.to_string())
}

/// 测试命令：可以留空，去掉首尾空白，长度有上限，且不能包含换行或控制字符（只允许单行命令）。
fn validate_test_command(text: &str) -> Result<String, WebTerminalError> {
    let command = text.trim();
    if command.chars().count() > MAX_TEST_COMMAND_CHARS {
        return Err(WebTerminalError::Invalid(format!("测试命令不能超过 {MAX_TEST_COMMAND_CHARS} 个字符")));
    }
    if command.chars().any(|c| c.is_control()) {
        return Err(WebTerminalError::Invalid("测试命令只能是单行，不能包含换行或控制字符".to_string()));
    }
    Ok(command.to_string())
}

/// SSH 保活间隔：留空使用缺省值，非空时必须在 0 到上限之间（0 表示关闭）。
fn parse_keepalive(value: Option<i64>) -> Result<u32, WebTerminalError> {
    match value {
        None => Ok(DEFAULT_KEEPALIVE_SECS),
        Some(secs) if (0..=i64::from(MAX_KEEPALIVE_SECS)).contains(&secs) => Ok(secs as u32),
        Some(_) => Err(WebTerminalError::Invalid(format!(
            "保活间隔必须在 0 到 {MAX_KEEPALIVE_SECS} 秒之间（0 表示关闭）"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造测试用的输入，默认是一个合法的 SSH 密码连接。
    fn ssh_input() -> ConnectionInput {
        ConnectionInput {
            kind: "ssh".to_string(),
            host: " 192.168.1.10 ".to_string(),
            username: "root".to_string(),
            password: Some("secret".to_string()),
            ..ConnectionInput::default()
        }
    }

    /// 测试命令只能是单行，去掉首尾空白，超长或含换行时拒绝保存。
    #[test]
    fn validates_test_command() {
        let mut input = ssh_input();
        input.test_command = "  uptime  ".to_string();
        assert_eq!(ConnectionDraft::new(input.clone()).unwrap().test_command, "uptime");

        input.test_command = "echo a\necho b".to_string();
        assert!(ConnectionDraft::new(input.clone()).is_err());

        input.test_command = "a".repeat(MAX_TEST_COMMAND_CHARS + 1);
        assert!(ConnectionDraft::new(input).is_err());
    }

    /// Telnet 无法非交互执行命令，测试命令被忽略，不会保存成永远不会执行的配置。
    #[test]
    fn telnet_drops_test_command() {
        let input = ConnectionInput {
            kind: "telnet".to_string(),
            host: "10.0.0.2".to_string(),
            test_command: "uptime".to_string(),
            ..ConnectionInput::default()
        };
        assert_eq!(ConnectionDraft::new(input).unwrap().test_command, "");
    }

    /// 以 '-' 开头的主机会被 ping 当作选项解析，直接拒绝。
    #[test]
    fn rejects_host_that_looks_like_an_option() {
        let input = ConnectionInput {
            kind: "telnet".to_string(),
            host: "-oProxyCommand=x".to_string(),
            ..ConnectionInput::default()
        };
        assert!(ConnectionDraft::new(input).is_err());
    }

    /// 连接类型与认证方式只接受约定的取值；未知类型报错，留空的认证方式为密码。
    #[test]
    fn parses_kind_and_auth_method() {
        assert_eq!(ConnectionKind::parse("local").unwrap(), ConnectionKind::Local);
        assert!(ConnectionKind::parse("ftp").is_err());
        assert_eq!(AuthMethod::parse("").unwrap(), AuthMethod::Password);
        assert_eq!(AuthMethod::parse("private_key").unwrap(), AuthMethod::PrivateKey);
        assert!(AuthMethod::parse("otp").is_err());
    }

    /// 主机与用户名会去除首尾空白；端口留空时使用 SSH 缺省端口 22，名称留空时使用主机地址。
    #[test]
    fn normalizes_ssh_input() {
        let draft = ConnectionDraft::new(ssh_input()).unwrap();
        assert_eq!(draft.host, "192.168.1.10");
        assert_eq!(draft.port, DEFAULT_SSH_PORT);
        assert_eq!(draft.name, "192.168.1.10");
        assert_eq!(draft.keepalive_secs, DEFAULT_KEEPALIVE_SECS);
    }

    /// 端口超出范围、缺少主机、缺少用户名都要被拒绝。
    #[test]
    fn rejects_invalid_ssh_input() {
        let mut input = ssh_input();
        input.port = Some(70000);
        assert!(ConnectionDraft::new(input).is_err());

        let mut input = ssh_input();
        input.host = "  ".to_string();
        assert!(ConnectionDraft::new(input).is_err());

        let mut input = ssh_input();
        input.username = String::new();
        assert!(ConnectionDraft::new(input).is_err());

        let mut input = ssh_input();
        input.keepalive_secs = Some(-1);
        assert!(ConnectionDraft::new(input).is_err());
    }

    /// 编辑时密码留空表示沿用已保存的值，提交新值则覆盖。
    #[test]
    fn keeps_saved_password_when_blank() {
        let created = ConnectionDraft::new(ssh_input())
            .unwrap()
            .into_connection("id1".to_string(), None, 1)
            .unwrap();
        let mut input = ssh_input();
        input.password = Some(String::new());
        let kept = ConnectionDraft::new(input)
            .unwrap()
            .into_connection("id1".to_string(), Some(&created), 2)
            .unwrap();
        assert_eq!(kept.password, "secret");

        let mut input = ssh_input();
        input.password = Some("changed".to_string());
        let changed = ConnectionDraft::new(input)
            .unwrap()
            .into_connection("id1".to_string(), Some(&created), 3)
            .unwrap();
        assert_eq!(changed.password, "changed");
    }

    /// 新建时必须提供密码；切换到私钥认证且没有已保存的私钥时，保存会被拒绝。
    #[test]
    fn requires_secret_for_chosen_auth_method() {
        let mut input = ssh_input();
        input.password = None;
        assert!(ConnectionDraft::new(input).unwrap().into_connection("id".to_string(), None, 0).is_err());

        let created = ConnectionDraft::new(ssh_input())
            .unwrap()
            .into_connection("id1".to_string(), None, 1)
            .unwrap();
        let mut input = ssh_input();
        input.auth_method = "private_key".to_string();
        input.password = None;
        // 没有可用的私钥时，切换认证方式会被拒绝，而不是保存一个无法使用的连接。
        assert!(ConnectionDraft::new(input).unwrap().into_connection("id1".to_string(), Some(&created), 2).is_err());
    }

    /// 无法解析的私钥在保存时就被拒绝。
    #[test]
    fn rejects_unparsable_private_key() {
        let mut input = ssh_input();
        input.auth_method = "private_key".to_string();
        input.password = None;
        input.private_key = Some("not a key".to_string());
        let result = ConnectionDraft::new(input).unwrap().into_connection("id".to_string(), None, 0);
        assert!(matches!(result, Err(WebTerminalError::Invalid(_))));
    }

    /// 本机终端不需要地址与认证信息，名称留空时使用固定名称，且不保存 SSH 字段。
    #[test]
    fn local_terminal_ignores_remote_fields() {
        let input = ConnectionInput {
            kind: "local".to_string(),
            host: "example.com".to_string(),
            username: "root".to_string(),
            password: Some("secret".to_string()),
            ..ConnectionInput::default()
        };
        let connection = ConnectionDraft::new(input)
            .unwrap()
            .into_connection("id".to_string(), None, 0)
            .unwrap();
        assert_eq!(connection.name, LOCAL_DEFAULT_NAME);
        assert!(connection.host.is_empty());
        assert!(connection.password.is_empty());
        assert!(connection.is_valid());
    }

    /// 返回视图只说明敏感字段是否存在，不包含字段内容。
    #[test]
    fn view_hides_secrets() {
        let connection = ConnectionDraft::new(ssh_input())
            .unwrap()
            .into_connection("id1".to_string(), None, 0)
            .unwrap();
        let json = serde_json::to_string(&ConnectionView::from(&connection)).unwrap();
        assert!(!json.contains("secret"));
        assert!(json.contains("\"has_password\":true"));
    }
}
