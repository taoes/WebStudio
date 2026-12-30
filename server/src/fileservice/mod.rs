//! 文件服务：共享目录、文件服务用户与 WebDAV 服务。
//!
//! 对应 lucky 的「文件服务」菜单。本阶段实现 WebDAV；FTP、DLNA 后续阶段接入，
//! 共用同一份共享目录与用户配置。
//!
//! - [`model`]：数据模型与校验规则；
//! - [`store`]：`fileservice.toml` 读写；
//! - [`manager`]：状态与增删改查，以及 WebDAV 的启停；
//! - [`webdav`]：WebDAV 协议处理（基于 `dav-server`）；
//! - [`ftp`]：FTP 协议处理（基于 `libunftp`）与防火墙放行。

pub mod dlna;
pub mod error;
pub mod ftp;
pub mod manager;
pub mod model;
pub mod store;
pub mod webdav;

pub use error::FileServiceError;
pub use manager::{DlnaStatus, FileServiceManager, FtpStatus, Snapshot, WebDavStatus};
pub use model::{Grant, Mount, User, WebDavSettings};
