//! Web 服务模块的错误类型。
//!
//! 参数错误（如域名格式不对、后端地址不是 http(s)）可直接展示给用户，API 层映射为 400；
//! 规则不存在映射为 404；存储与内部错误只记日志，返回通用文案。

use thiserror::Error;

use crate::config::ConfigError;

/// Web 服务模块的错误。
#[derive(Debug, Error)]
pub enum WebServiceError {
    /// 参数不合法，消息可直接展示给用户。
    #[error("{0}")]
    Invalid(String),
    /// 规则不存在。
    #[error("规则不存在: {0}")]
    NotFound(String),
    /// 开启规则时监听失败（如端口被占用），消息可直接展示给用户；此时规则保持关闭。
    #[error("启动失败：{0}")]
    StartFailed(String),
    /// 配置文件读写失败。
    #[error("Web 服务配置读写失败: {0}")]
    Store(String),
    /// 内部错误，仅记日志。
    #[error("Web 服务内部错误: {0}")]
    Internal(String),
}

impl From<ConfigError> for WebServiceError {
    /// 配置读写错误统一归为存储错误。
    fn from(err: ConfigError) -> Self {
        Self::Store(err.to_string())
    }
}
