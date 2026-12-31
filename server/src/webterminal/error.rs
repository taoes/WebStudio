//! Web 终端模块的错误类型。
//!
//! 参数错误与连接不存在可直接展示给用户，API 层分别映射为 400 与 404；
//! 存储与内部错误只记日志，返回通用文案，避免泄露配置细节。

use thiserror::Error;

use crate::config::ConfigError;

/// Web 终端模块的错误。
#[derive(Debug, Error)]
pub enum WebTerminalError {
    /// 参数不合法，消息可直接展示给用户。
    #[error("{0}")]
    Invalid(String),
    /// 连接不存在。
    #[error("连接不存在: {0}")]
    NotFound(String),
    /// 会话不存在（已结束或从未存在）。
    #[error("会话不存在: {0}")]
    SessionNotFound(String),
    /// 连接配置读写失败。
    #[error("Web 终端配置读写失败: {0}")]
    Store(String),
    /// 内部错误，仅记日志。
    #[error("Web 终端内部错误: {0}")]
    Internal(String),
}

impl From<ConfigError> for WebTerminalError {
    /// 配置读写错误统一归为存储错误。
    fn from(err: ConfigError) -> Self {
        Self::Store(err.to_string())
    }
}
