//! 网络唤醒：保存设备的网卡 MAC 与广播地址，向局域网广播魔术包唤醒主机。
//!
//! - [`model`]：设备模型与输入规范化（MAC、广播地址、端口、重复次数）；
//! - [`store`]：`wol.toml` 读写；
//! - [`manager`]：设备增删改查；
//! - [`sender`]：魔术包构造与 UDP 广播发送。
//!
//! 接口层见 `api::wol`。本模块不包含第三方物联网平台对接与中继转发。

pub mod error;
pub mod manager;
pub mod model;
pub mod sender;
pub mod store;

pub use error::WolError;
pub use manager::WolManager;
pub use model::{Device, DeviceDraft};
