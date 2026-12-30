//! IP 访问管理的错误类型。参数错误可直接展示给用户，API 层映射为 400；名单条目不存在为 404。

use thiserror::Error;

use crate::config::ConfigError;

/// IP 访问管理的错误。
#[derive(Debug, Error)]
pub enum IpAccessError {
    /// 参数不合法，或修改会把当前访问 IP 拒之门外。消息可直接展示给用户。
    #[error("{0}")]
    Invalid(String),
    /// 名单条目不存在。
    #[error("条目不存在: {0}")]
    NotFound(String),
    /// 配置文件读写失败。
    #[error("IP 访问配置读写失败: {0}")]
    Store(String),
    /// 内部错误，仅记日志。
    #[error("IP 访问内部错误: {0}")]
    Internal(String),
}

impl From<ConfigError> for IpAccessError {
    /// 配置读写错误统一归为存储错误。
    fn from(err: ConfigError) -> Self {
        Self::Store(err.to_string())
    }
}
