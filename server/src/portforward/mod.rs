//! 端口转发模块：TCP / UDP 转发规则的配置、运行与统计。配置保存在 `portforward.toml`。
//!
//! # 分层与依赖方向
//!
//! 模块自下而上分为四层，依赖只能指向更靠下的模块，同层之间不互相引用：
//!
//! 1. **纯数据与基础组件**：`stats`（统计与访问日志）、`net`（socket 创建）。
//!    只依赖标准库与第三方通用库。
//! 2. **模型与限制**：`model`（配置结构与校验，依赖 `netutil::ip_filter`）、`limit`（限速与并发计数，依赖 `model`）。
//! 3. **数据面**：`runtime`（单条规则的运行上下文）、`tcp`、`udp`（监听与转发）。
//!    数据面只依赖上面各层，不接触配置文件，也不认识管理器。
//! 4. **控制面**：`store`（读写 `portforward.toml`）、`manager`（规则增删改查、启停、状态汇总）。
//!
//! 对外只暴露 [`PortForwardManager`] 及相关的请求、响应类型。HTTP 层（`api::portforward`）
//! 只调用管理器的公开方法，不直接使用数据面或存储细节。

mod access_file;
mod error;
mod limit;
mod manager;
mod model;
pub(crate) mod net;
mod runtime;
mod stats;
mod stats_file;
mod store;
mod tcp;
mod udp;

pub use error::PortForwardError;
pub use crate::netutil::ip_filter::IpFilterMode;
pub use manager::{PortForwardManager, RunStatus, RuleView};
pub use model::{Mode, Network, RuleRecord, RuleSpec, Settings};
pub use stats::AccessLog;
