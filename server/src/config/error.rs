//! 配置读写的错误类型。
//!
//! 区分“不存在”与“出错”：文件或段、键不存在属于正常情况，由调用方的默认值兜底，
//! 不会返回错误；权限不足、解析失败、结构冲突等则直接报错，避免静默使用错误的默认值。

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// 配置模块的统一错误类型。
#[derive(Debug, Error)]
pub enum ConfigError {
    /// 没有读取配置文件的权限。
    #[error("没有读取配置文件的权限: {path}")]
    ReadPermissionDenied {
        /// 出错的文件路径。
        path: PathBuf,
        /// 底层 IO 错误。
        #[source]
        source: io::Error,
    },

    /// 没有写入配置文件（或其所在目录）的权限，也包括文件被设为只读。
    #[error("没有写入配置文件的权限: {path}")]
    WritePermissionDenied {
        /// 出错的文件或目录路径。
        path: PathBuf,
        /// 底层 IO 错误。
        #[source]
        source: io::Error,
    },

    /// 其他 IO 错误，例如路径是目录、磁盘已满等。
    #[error("读写配置文件失败: {path}: {source}")]
    Io {
        /// 出错的文件或目录路径。
        path: PathBuf,
        /// 底层 IO 错误。
        #[source]
        source: io::Error,
    },

    /// 配置文件不是合法的 TOML，拒绝读取以免覆盖用户内容。
    #[error("配置文件不是合法的 TOML: {path}: {source}")]
    Parse {
        /// 解析失败的文件路径。
        path: PathBuf,
        /// TOML 解析错误。
        #[source]
        source: toml::de::Error,
    },

    /// 写入时，路径中间的某一级已存在且不是表，无法继续向下写入。
    #[error("配置路径 {path} 已存在且不是表，无法写入其下的键")]
    InvalidStructure {
        /// 冲突位置的点分路径，例如 `server.tls`。
        path: String,
    },

    /// 段名或键名为空白，或写入时未给出键。
    #[error("无效的配置名: {0}")]
    InvalidName(String),

    /// 序列化为 TOML 失败。
    #[error("序列化配置失败: {0}")]
    Serialize(#[from] toml::ser::Error),
}
