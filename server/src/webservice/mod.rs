//! Web 服务（反向代理）：按监听端口与 Host 把 HTTP 请求转发到后端，参考 lucky 的反向代理能力。
//!
//! - [`model`]：规则与子规则的数据结构、默认值、校验与路由匹配（纯数据）；
//! - [`stats`]：流量计数、处理中请求数与访问日志环形缓冲（内存）；
//! - [`store`]：`webservice.toml` 读写；
//! - [`runtime`]：规则运行上下文、IP 过滤与 404 封禁、按协议族绑定监听；
//! - [`proxy`]：单个请求的转发逻辑；
//! - [`manager`]：规则增删改查、启停、排序与状态汇总。
//!
//! 接口层见 `api::webservice`。本模块不实现 CGI 服务管理。
//! TLS 终止、限速、防火墙放行、网页认证、CorazaWAF 等设置目前只保存，不在数据面生效，见 `model` 中各字段的说明。

pub mod error;
pub mod manager;
pub mod model;
pub mod proxy;
pub mod runtime;
pub mod stats;
pub mod store;

pub use error::WebServiceError;
pub use manager::{RuleView, WebServiceManager};
pub use model::RuleSpec;
pub use stats::AccessLog;
