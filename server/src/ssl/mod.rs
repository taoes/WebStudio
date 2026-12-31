//! SSL 证书管理：导入（文件上传、粘贴 PEM）、自签证书（仅测试）与 ACME 自动申请及续期。
//!
//! - [`model`]：数据模型与输入校验；
//! - [`store`]：`ssl.toml` 读写（含私钥，权限 0600）；
//! - [`pem`]：证书与私钥的解析、匹配校验；
//! - [`keys`]：密钥生成、CSR 与自签证书；
//! - [`acme`]：ACME 申请流程（DNS-01），账户凭据可复用；[`cloudflare`]：Cloudflare 上的 TXT 记录操作；
//! - [`export`]：证书、证书链与私钥打包为 ZIP；
//! - [`manager`]：证书列表、后台申请与自动续期。
//!
//! 证书目前只做管理，尚未被任何服务用于 TLS 终止；后续的反向代理等功能可直接取用 [`SslManager::get`]。

pub mod acme;
pub mod cloudflare;
pub mod error;
pub mod export;
pub mod keys;
pub mod manager;
pub mod model;
pub mod pem;
pub mod store;

pub use error::SslError;
pub use manager::{AcmeInput, SslManager};
pub use model::{CaKind, CertRecord, CertSource, EabCredential, KeyAlgorithm};
