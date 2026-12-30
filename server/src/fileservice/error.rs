//! 文件服务的错误类型。
//!
//! 参数错误（如目录不存在、用户名不合法）与资源不存在需要区分，API 层据此返回 400 / 404，
//! 其余内部错误统一记日志后返回 500，不把底层细节暴露给前端。

use thiserror::Error;

use crate::config::ConfigError;

/// 文件服务模块的错误。
#[derive(Debug, Error)]
pub enum FileServiceError {
    /// 参数不合法，消息可直接展示给用户。
    #[error("{0}")]
    Invalid(String),
    /// 目标资源（共享目录或用户）不存在。
    #[error("资源不存在: {0}")]
    NotFound(String),
    /// 配置文件读写失败。
    #[error("文件服务配置读写失败: {0}")]
    Store(String),
    /// 内部错误（如密码哈希失败），仅记日志。
    #[error("文件服务内部错误: {0}")]
    Internal(String),
}

impl From<ConfigError> for FileServiceError {
    /// 配置读写错误统一归为存储错误。
    fn from(err: ConfigError) -> Self {
        Self::Store(err.to_string())
    }
}
