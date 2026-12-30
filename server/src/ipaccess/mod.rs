//! IP 访问管理：限制可以访问本服务的客户端 IP，支持白名单模式与黑名单模式。
//!
//! - [`model`]：访问模式、名单种类与规则；
//! - [`store`]：`ipaccess.toml` 读写；
//! - [`policy`]：不可变的访问策略，回环地址始终放行；
//! - [`manager`]：增删改与防锁死校验。
//!
//! 中间件与接口层见 `api::ipaccess`，IP 与网段的匹配复用 `netutil::ip_filter`。

pub mod error;
pub mod manager;
pub mod model;
pub mod policy;
pub mod store;

pub use error::IpAccessError;
pub use manager::IpAccessManager;
pub use model::{AccessMode, ListKind, Rule};
