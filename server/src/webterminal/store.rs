//! `webterminal.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [connections]
//! list = [ { id = "...", name = "...", kind = "ssh", host = "...", port = 22, username = "...", ... } ]
//! ```
//!
//! 列表整段覆盖写回。读取时单条记录解析失败或内容不合法：该条跳过并给出提示。
//! 文件含 SSH 密码与私钥，写入后权限收紧为 0600，与 `ssl.toml` 的处理一致。

use std::fs;
use std::path::Path;

use toml::Value;

use super::error::WebTerminalError;
use super::model::Connection;
use crate::config::{ConfigModule, ConfigStore};

/// 连接列表所在的段名。
const SECTION: &str = "connections";
/// 列表在段内的键名。
const KEY_LIST: &str = "list";

/// 读取结果：可用的连接与给页面展示的提示。
pub struct Loaded {
    /// 解析成功且内容合法的连接。
    pub connections: Vec<Connection>,
    /// 配置问题提示，正常时为空。
    pub warnings: Vec<String>,
}

/// 读取连接列表。文件或段不存在时返回空列表。
pub fn load(store: &ConfigStore) -> Result<Loaded, WebTerminalError> {
    let raw = store.get(ConfigModule::WebTerminal, SECTION, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Ok(Loaded {
            connections: Vec::new(),
            warnings: vec!["webterminal.toml 的 connections.list 不是数组，已按空处理".to_string()],
        });
    };
    let mut loaded = Loaded {
        connections: Vec::with_capacity(items.len()),
        warnings: Vec::new(),
    };
    for (index, item) in items.into_iter().enumerate() {
        match item.try_into::<Connection>() {
            Ok(connection) if connection.is_valid() => loaded.connections.push(connection),
            Ok(_) => loaded.warnings.push(format!(
                "webterminal.toml 第 {} 条连接数据不合法，已跳过",
                index + 1
            )),
            Err(err) => loaded.warnings.push(format!(
                "webterminal.toml 第 {} 条连接记录格式错误，已跳过: {}",
                index + 1,
                err.to_string().trim()
            )),
        }
    }
    Ok(loaded)
}

/// 整段覆盖写回连接列表，并把文件权限收紧为仅所有者可读写。
pub fn save(store: &ConfigStore, connections: &[Connection]) -> Result<(), WebTerminalError> {
    let value = Value::try_from(connections)
        .map_err(|err| WebTerminalError::Internal(format!("序列化连接列表失败: {err}")))?;
    store.set(ConfigModule::WebTerminal, SECTION, &[KEY_LIST], value)?;
    restrict_permissions(&store.path_of(ConfigModule::WebTerminal))
}

/// 把文件权限收紧为仅所有者可读写（0600），文件含密码与私钥。
#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<(), WebTerminalError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|err| WebTerminalError::Store(format!("设置 {} 权限失败: {err}", path.display())))
}

/// 非 Unix 平台没有等价的权限位，直接跳过。
#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<(), WebTerminalError> {
    Ok(())
}
