//! SSL 证书模块的错误类型。
//!
//! 参数错误（如域名格式不对、私钥与证书不匹配）可直接展示给用户，API 层映射为 400；
//! 资源不存在映射为 404；存储与内部错误只记日志，返回通用文案。

use thiserror::Error;

use crate::config::ConfigError;

/// SSL 证书模块的错误。
#[derive(Debug, Error)]
pub enum SslError {
    /// 参数不合法，消息可直接展示给用户。
    #[error("{0}")]
    Invalid(String),
    /// 证书记录不存在。
    #[error("证书不存在: {0}")]
    NotFound(String),
    /// 证书配置读写失败。
    #[error("证书配置读写失败: {0}")]
    Store(String),
    /// ACME 申请失败，消息面向用户（会写入证书记录的 `error` 字段供页面展示）。
    /// 不得包含 API 令牌等敏感信息。
    #[error("{0}")]
    Acme(String),
    /// 内部错误（如密钥生成失败），仅记日志。
    #[error("SSL 内部错误: {0}")]
    Internal(String),
}

impl From<ConfigError> for SslError {
    /// 配置读写错误统一归为存储错误。
    fn from(err: ConfigError) -> Self {
        Self::Store(err.to_string())
    }
}
