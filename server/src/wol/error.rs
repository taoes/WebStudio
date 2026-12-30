//! 网络唤醒模块的错误类型。
//!
//! 参数错误（如 MAC 格式不对、找不到可用的广播地址）可直接展示给用户，API 层映射为 400；
//! 设备不存在映射为 404；存储与内部错误只记日志，返回通用文案。

use thiserror::Error;

use crate::config::ConfigError;

/// 网络唤醒模块的错误。
#[derive(Debug, Error)]
pub enum WolError {
    /// 参数不合法，消息可直接展示给用户。
    #[error("{0}")]
    Invalid(String),
    /// 设备不存在。
    #[error("设备不存在: {0}")]
    NotFound(String),
    /// 设备配置读写失败。
    #[error("网络唤醒配置读写失败: {0}")]
    Store(String),
    /// 发送唤醒包失败（如网络不可达），消息面向用户，不含敏感信息。
    #[error("{0}")]
    Send(String),
    /// 内部错误，仅记日志。
    #[error("网络唤醒内部错误: {0}")]
    Internal(String),
}

impl From<ConfigError> for WolError {
    /// 配置读写错误统一归为存储错误。
    fn from(err: ConfigError) -> Self {
        Self::Store(err.to_string())
    }
}
