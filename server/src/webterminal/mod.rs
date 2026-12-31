//! Web 终端：在浏览器里管理并打开终端连接，支持本机终端、SSH 与 Telnet 远程终端。
//!
//! - [`model`]：连接模型、输入规范化与返回给前端的视图（不含敏感字段）；
//! - [`store`]：`webterminal.toml` 读写；
//! - [`manager`]：连接增删改查与会话登记（供会话列表页展示与强制关闭）；
//! - [`backend`]：三类终端后端，把连接转换为统一的输入 / 输出通道。
//!
//! 接口层见 `api::webterminal`，实时数据通过 WebSocket 传输。
//! 本模块暂不包含 SFTP 文件浏览与 ZMODEM 文件传输。

pub mod backend;
pub mod check;
pub mod error;
pub mod manager;
pub mod model;
pub mod store;

pub use error::WebTerminalError;
pub use manager::{SessionView, WebTerminalManager};
pub use model::{Connection, ConnectionInput, ConnectionView};
