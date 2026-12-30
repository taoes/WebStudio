//! 动态域名（DDNS）模块。
//!
//! 分层（自底向上，上层依赖下层，下层不感知上层）：
//!
//! - [`model`]：配置模型、默认值与校验。只描述“配置了什么”。
//! - [`store`]：`ddns.toml` 的读写，依赖配置模块。
//! - [`provider`]：DNS 服务商适配（当前仅阿里云）。只暴露统一的 `upsert`。
//! - [`sync`]：同步计划（纯函数，决定每个域名更新、保持或暂停）。
//! - [`status`]：运行时状态结构。
//! - [`log`]：同步日志（内存中按任务保留最近若干条）。
//! - [`runner`]：单次执行，串联 IP 获取、计划、服务商调用与 Webhook。
//! - [`manager`]：任务的增删改查、启停与定时循环，对外的唯一入口。
//!
//! 通用能力放在 [`crate::netutil`]（IP 获取、HTTP 客户端）与 [`crate::webhook`]（Webhook），
//! 与 DDNS 无关，可被其他模块复用。

mod error;
pub mod log;
pub mod manager;
pub mod model;
pub mod provider;
pub mod runner;
pub mod status;
pub mod status_file;
pub mod store;
pub mod sync;

pub use error::DdnsError;
pub use log::{LogTrigger, SyncLog};
pub use manager::{DdnsManager, TaskView};
pub use model::{DdnsSettings, DomainTarget, TaskRecord, TaskSpec};
pub use status::TaskStatus;
