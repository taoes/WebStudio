//! 系统监控：后台周期采集本机 CPU、内存、网速，以及本进程的运行信息，供总览页展示。
//!
//! 分层：
//! - [`history`]：纯数据结构，保存带序号的采样样本（环形缓冲，不做 IO）。
//! - [`monitor`]：采样器，持有 sysinfo 的系统对象，定时采样并写入历史。
//!
//! 本模块不依赖任何业务模块（端口转发、动态域名等），模块计数由 API 层汇总。

pub mod history;
pub mod monitor;

pub use history::Sample;
pub use monitor::{ProcessInfo, SysMonitor};
