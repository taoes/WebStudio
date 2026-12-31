//! 配置模块：读写 TOML 配置文件。
//!
//! - [`ConfigModule`]：配置所属的模块，每个模块对应配置目录下的一个 TOML 文件。
//! - [`ConfigStore`]：底层读写入口，`get` 读取（缺失时返回默认值），`set` 写入。
//! - [`Config`]：服务自身的运行配置，来自环境变量（监听地址、前端目录、配置目录）。

mod error;
mod migrate;
mod runtime;
mod store;

pub use error::ConfigError;
pub use migrate::migrate_legacy;
pub use runtime::Config;
pub use store::ConfigStore;

/// 配置所属的模块。每个变体对应配置目录下的一个 TOML 文件。
///
/// 新增模块时在这里加变体，并在 [`ConfigModule::file_name`] 中给出文件名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConfigModule {
    /// 服务自身的配置，文件为 `server.toml`。
    Server,
    /// 登录授权信息（账号、密码哈希、JWT 密钥、当前会话 token），文件为 `auth.toml`。
    Auth,
    /// 端口转发的全局设置与规则列表，文件为 `portforward.toml`。
    PortForward,
    /// 动态域名（DDNS）的全局设置与任务列表，文件为 `ddns.toml`。
    Ddns,
    /// 文件服务（WebDAV 等）的设置、共享目录与用户，文件为 `fileservice.toml`。
    FileService,
    /// SSL 证书列表（导入的证书与私钥、ACME 凭据），文件为 `ssl.toml`。
    /// 其中含私钥与 API 令牌，写入后权限被收紧为 0600，见 `ssl::store`。
    Ssl,
    /// IP 访问管理：访问模式与白名单、黑名单，文件为 `ipaccess.toml`。
    IpAccess,
    /// 网络唤醒设备列表（网卡 MAC、广播地址、端口、重复次数），文件为 `wol.toml`。
    Wol,
    /// Web 服务（反向代理）规则列表，文件为 `webservice.toml`。
    WebService,
    /// Web 终端连接列表（主机、认证信息与本机 shell 设置），文件为 `webterminal.toml`。
    /// 其中含 SSH 密码与私钥，写入后权限被收紧为 0600，见 `webterminal::store`。
    WebTerminal,
}

impl ConfigModule {
    /// 模块对应的配置文件名（不含目录）。
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Server => "server.toml",
            Self::Auth => "auth.toml",
            Self::PortForward => "portforward.toml",
            Self::Ddns => "ddns.toml",
            Self::FileService => "fileservice.toml",
            Self::Ssl => "ssl.toml",
            Self::IpAccess => "ipaccess.toml",
            Self::Wol => "wol.toml",
            Self::WebService => "webservice.toml",
            Self::WebTerminal => "webterminal.toml",
        }
    }
}
