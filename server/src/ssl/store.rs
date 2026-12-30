//! `ssl.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [certs]
//! list = [ { id = "...", remark = "...", source = "paste", key_pem = "...", ... } ]
//! ```
//!
//! 列表整段覆盖写回。读取时单条记录解析失败：该条不进入内存列表，但原始内容会被保留并在保存时写回，
//! 不会因为保存其他证书而丢失（与端口转发、动态域名的策略一致）。
//! 文件含私钥，每次写入后权限收紧为 0600。

use std::fs;
use std::path::Path;

use toml::Value;

use super::error::SslError;
use super::model::CertRecord;
use crate::config::{ConfigModule, ConfigStore};

/// 证书列表所在的段名。
const SECTION: &str = "certs";
/// 列表在段内的键名。
const KEY_LIST: &str = "list";

/// 读取结果：可用的证书记录、无法解析但需要保留的原始条目，以及给页面展示的提示。
pub struct Loaded {
    /// 解析成功的证书记录。
    pub certs: Vec<CertRecord>,
    /// 解析失败的原始条目，保存时原样写回。
    pub preserved: Vec<Value>,
    /// 配置问题提示，正常时为空。
    pub warnings: Vec<String>,
}

/// 读取证书列表。文件或段不存在时返回空列表。
pub fn load(store: &ConfigStore) -> Result<Loaded, SslError> {
    let raw = store.get(ConfigModule::Ssl, SECTION, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Ok(Loaded {
            certs: Vec::new(),
            preserved: Vec::new(),
            warnings: vec!["ssl.toml 的 certs.list 不是数组，证书列表已按空处理，原内容保留在文件中".to_string()],
        });
    };
    let mut loaded = Loaded {
        certs: Vec::with_capacity(items.len()),
        preserved: Vec::new(),
        warnings: Vec::new(),
    };
    for (index, item) in items.into_iter().enumerate() {
        match item.clone().try_into::<CertRecord>() {
            Ok(record) => loaded.certs.push(record),
            Err(err) => {
                loaded.warnings.push(format!(
                    "ssl.toml 第 {} 条证书记录格式错误，已跳过（原内容保留在文件中）: {}",
                    index + 1,
                    err.to_string().trim()
                ));
                loaded.preserved.push(item);
            }
        }
    }
    Ok(loaded)
}

/// 保存证书列表：解析成功的记录加上需要保留的原始条目，整段覆盖写回，并收紧文件权限。
pub fn save(store: &ConfigStore, certs: &[CertRecord], preserved: &[Value]) -> Result<(), SslError> {
    let mut items = Vec::with_capacity(certs.len() + preserved.len());
    for cert in certs {
        let value = Value::try_from(cert)
            .map_err(|err| SslError::Internal(format!("序列化证书记录失败: {err}")))?;
        items.push(value);
    }
    items.extend(preserved.iter().cloned());
    store.set(ConfigModule::Ssl, SECTION, &[KEY_LIST], Value::Array(items))?;
    restrict_permissions(&store.path_of(ConfigModule::Ssl))
}

/// 把文件权限收紧为仅所有者可读写（0600），文件含私钥与 API 令牌。
#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<(), SslError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|err| SslError::Store(format!("设置 {} 权限失败: {err}", path.display())))
}

/// 非 Unix 平台没有等价的权限位，直接跳过。
#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<(), SslError> {
    Ok(())
}
