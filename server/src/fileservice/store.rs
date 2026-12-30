//! `fileservice.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [webdav]
//! enabled = false
//! listen_ip = "0.0.0.0"
//! port = 5005
//!
//! [mounts]
//! list = [ { id = "...", name = "media", path = "/data/media" } ]
//!
//! [users]
//! list = [ { id = "...", username = "alice", password_hash = "$argon2id$...", grants = [...] } ]
//! ```
//!
//! 列表整段覆盖写回（`ConfigStore` 没有删除接口）。读取时单条记录解析失败只跳过该条并给出提示，
//! 不影响其他记录；与端口转发、动态域名的策略保持一致。

use serde::Serialize;
use serde::de::DeserializeOwned;
use toml::Value;

use super::error::FileServiceError;
use super::model::{DlnaSettings, FtpSettings, Mount, User, WebDavSettings};
use crate::config::{ConfigModule, ConfigStore};

/// WebDAV 设置所在的段名。
const SECTION_WEBDAV: &str = "webdav";
/// FTP 设置所在的段名。
const SECTION_FTP: &str = "ftp";
/// DLNA 设置所在的段名。
const SECTION_DLNA: &str = "dlna";
/// 共享目录段名。
const SECTION_MOUNTS: &str = "mounts";
/// 用户段名。
const SECTION_USERS: &str = "users";
/// 列表在段内的键名。
const KEY_LIST: &str = "list";

/// 读取 WebDAV 设置。段不存在或字段缺失时使用缺省值；字段类型错误时整体回退并给出提示。
pub fn load_webdav(store: &ConfigStore) -> Result<(WebDavSettings, Vec<String>), FileServiceError> {
    let raw = store.get(
        ConfigModule::FileService,
        SECTION_WEBDAV,
        &[],
        Value::Table(toml::Table::new()),
    )?;
    match raw.try_into::<WebDavSettings>() {
        Ok(settings) => Ok((settings, Vec::new())),
        Err(err) => Ok((
            WebDavSettings::default(),
            vec![format!(
                "fileservice.toml 的 webdav 段格式错误，已使用默认值: {}",
                err.to_string().trim()
            )],
        )),
    }
}

/// 写入 WebDAV 设置。逐键写入，每个键的写入是原子的。
pub fn save_webdav(store: &ConfigStore, settings: &WebDavSettings) -> Result<(), FileServiceError> {
    store.set(
        ConfigModule::FileService,
        SECTION_WEBDAV,
        &["enabled"],
        Value::Boolean(settings.enabled),
    )?;
    store.set(
        ConfigModule::FileService,
        SECTION_WEBDAV,
        &["listen_ip"],
        Value::String(settings.listen_ip.clone()),
    )?;
    store.set(
        ConfigModule::FileService,
        SECTION_WEBDAV,
        &["port"],
        Value::Integer(i64::from(settings.port)),
    )?;
    Ok(())
}

/// 读取 FTP 设置。规则与 [`load_webdav`] 相同：字段缺失用缺省值，类型错误整体回退并提示。
pub fn load_ftp(store: &ConfigStore) -> Result<(FtpSettings, Vec<String>), FileServiceError> {
    let raw = store.get(
        ConfigModule::FileService,
        SECTION_FTP,
        &[],
        Value::Table(toml::Table::new()),
    )?;
    match raw.try_into::<FtpSettings>() {
        Ok(settings) => Ok((settings, Vec::new())),
        Err(err) => Ok((
            FtpSettings::default(),
            vec![format!(
                "fileservice.toml 的 ftp 段格式错误，已使用默认值: {}",
                err.to_string().trim()
            )],
        )),
    }
}

/// 写入 FTP 设置。逐键写入，与 [`save_webdav`] 一致。
pub fn save_ftp(store: &ConfigStore, settings: &FtpSettings) -> Result<(), FileServiceError> {
    let table = match Value::try_from(settings)
        .map_err(|err| FileServiceError::Internal(format!("序列化 ftp 设置失败: {err}")))?
    {
        Value::Table(table) => table,
        _ => {
            return Err(FileServiceError::Internal(
                "ftp 设置序列化结果不是表".to_string(),
            ));
        }
    };
    for (key, value) in table {
        store.set(
            ConfigModule::FileService,
            SECTION_FTP,
            &[key.as_str()],
            value,
        )?;
    }
    Ok(())
}

/// 读取 DLNA 设置。规则与 [`load_ftp`] 相同。
pub fn load_dlna(store: &ConfigStore) -> Result<(DlnaSettings, Vec<String>), FileServiceError> {
    let raw = store.get(
        ConfigModule::FileService,
        SECTION_DLNA,
        &[],
        Value::Table(toml::Table::new()),
    )?;
    match raw.try_into::<DlnaSettings>() {
        Ok(settings) => Ok((settings, Vec::new())),
        Err(err) => Ok((
            DlnaSettings::default(),
            vec![format!(
                "fileservice.toml 的 dlna 段格式错误，已使用默认值: {}",
                err.to_string().trim()
            )],
        )),
    }
}

/// 写入 DLNA 设置。逐键写入，`mount_ids` 作为字符串数组保存。
pub fn save_dlna(store: &ConfigStore, settings: &DlnaSettings) -> Result<(), FileServiceError> {
    let table = match Value::try_from(settings)
        .map_err(|err| FileServiceError::Internal(format!("序列化 dlna 设置失败: {err}")))?
    {
        Value::Table(table) => table,
        _ => {
            return Err(FileServiceError::Internal(
                "dlna 设置序列化结果不是表".to_string(),
            ));
        }
    };
    for (key, value) in table {
        store.set(
            ConfigModule::FileService,
            SECTION_DLNA,
            &[key.as_str()],
            value,
        )?;
    }
    Ok(())
}

/// 读取共享目录列表。
pub fn load_mounts(store: &ConfigStore) -> Result<(Vec<Mount>, Vec<String>), FileServiceError> {
    load_list(store, SECTION_MOUNTS, "共享目录")
}

/// 写入共享目录列表（整段覆盖）。
pub fn save_mounts(store: &ConfigStore, mounts: &[Mount]) -> Result<(), FileServiceError> {
    save_list(store, SECTION_MOUNTS, mounts)
}

/// 读取文件服务用户列表。
pub fn load_users(store: &ConfigStore) -> Result<(Vec<User>, Vec<String>), FileServiceError> {
    load_list(store, SECTION_USERS, "用户")
}

/// 写入文件服务用户列表（整段覆盖）。
pub fn save_users(store: &ConfigStore, users: &[User]) -> Result<(), FileServiceError> {
    save_list(store, SECTION_USERS, users)
}

/// 读取某个段下的列表，逐条解析；不合法的条目跳过并记录提示。
fn load_list<T: DeserializeOwned>(
    store: &ConfigStore,
    section: &str,
    label: &str,
) -> Result<(Vec<T>, Vec<String>), FileServiceError> {
    let raw = store.get(
        ConfigModule::FileService,
        section,
        &[KEY_LIST],
        Value::Array(Vec::new()),
    )?;
    let Value::Array(items) = raw else {
        return Ok((
            Vec::new(),
            vec![format!(
                "fileservice.toml 的 {section}.list 不是数组，{label}列表已按空处理"
            )],
        ));
    };
    let mut list = Vec::with_capacity(items.len());
    let mut warnings = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        match item.try_into::<T>() {
            Ok(record) => list.push(record),
            Err(err) => warnings.push(format!(
                "fileservice.toml 的 {section} 第 {} 条{label}记录格式错误，已跳过: {}",
                index + 1,
                err.to_string().trim()
            )),
        }
    }
    Ok((list, warnings))
}

/// 把列表整段写入某个段的 `list` 键。
fn save_list<T: Serialize>(
    store: &ConfigStore,
    section: &str,
    items: &[T],
) -> Result<(), FileServiceError> {
    let value = Value::try_from(items)
        .map_err(|err| FileServiceError::Internal(format!("序列化 {section} 列表失败: {err}")))?;
    store.set(ConfigModule::FileService, section, &[KEY_LIST], value)?;
    Ok(())
}
