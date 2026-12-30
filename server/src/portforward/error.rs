//! 端口转发模块的错误类型。
//!
//! 错误分为三类：配置文件读写问题（来自 config）、用户输入不合法（面向用户的提示）、
//! 资源不存在。接口层据此选择 HTTP 状态码，本模块不关心 HTTP。

use crate::config::ConfigError;

/// 端口转发模块的统一错误类型。
#[derive(Debug, thiserror::Error)]
pub enum PortForwardError {
    /// 读写 `portforward.toml` 失败，原因来自配置模块。
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// 请求参数不合法，内容是面向用户的说明。
    #[error("{0}")]
    Invalid(String),
    /// 指定 id 的规则不存在。
    #[error("规则不存在: {0}")]
    NotFound(String),
    /// 配置文件中的内容无法解析为模型，内容是说明信息。
    #[error("{0}")]
    Corrupt(String),
}
