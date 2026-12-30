//! `portforward.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [settings]
//! enabled = true
//! max_listeners = 128
//! ...
//!
//! [rules]
//! list = [ { id = "...", name = "...", networks = ["tcp4"], ... }, ... ]
//! ```
//!
//! 规则列表整体写回：`ConfigStore` 目前只提供读取与按键写入，没有删除接口，
//! 整段覆盖既简单又保证文件内容与内存一致。本模块只依赖模型与配置模块的底层 API。

use toml::{Table, Value};

use super::error::PortForwardError;
use super::model::{RuleRecord, Settings};
use crate::config::{ConfigModule, ConfigStore};

/// 全局设置所在的段名。
const SECTION_SETTINGS: &str = "settings";
/// 规则列表所在的段名。
const SECTION_RULES: &str = "rules";
/// 规则列表在 `rules` 段内的键名。
const KEY_LIST: &str = "list";

/// 读取全局设置。文件或段不存在时返回默认值；字段缺失时逐项使用默认值。
///
/// 取值越界时返回 [`PortForwardError::Corrupt`]，不会悄悄修正，便于用户尽快发现配置问题。
pub fn load_settings(store: &ConfigStore) -> Result<Settings, PortForwardError> {
    let raw = store.get(
        ConfigModule::PortForward,
        SECTION_SETTINGS,
        &[],
        Value::Table(Table::new()),
    )?;
    let settings: Settings = raw
        .try_into()
        .map_err(|err| PortForwardError::Corrupt(format!("portforward.toml 的 settings 段格式错误: {err}")))?;
    settings
        .validate()
        .map_err(|err| PortForwardError::Corrupt(format!("portforward.toml 的全局设置无效: {err}")))?;
    Ok(settings)
}

/// 保存全局设置，逐个键写入 `settings` 段，文件中的其他段保持不变。
pub fn save_settings(store: &ConfigStore, settings: &Settings) -> Result<(), PortForwardError> {
    let table = match Value::try_from(settings) {
        Ok(Value::Table(table)) => table,
        Ok(_) => return Err(PortForwardError::Corrupt("全局设置无法序列化为表".to_string())),
        Err(err) => return Err(PortForwardError::Corrupt(format!("全局设置序列化失败: {err}"))),
    };
    for (key, value) in table {
        store.set(ConfigModule::PortForward, SECTION_SETTINGS, &[key.as_str()], value)?;
    }
    Ok(())
}

/// 读取规则列表。文件或列表不存在时返回空列表。
///
/// 任一条规则无法解析时整体失败，避免静默丢失规则。
pub fn load_rules(store: &ConfigStore) -> Result<Vec<RuleRecord>, PortForwardError> {
    let raw = store.get(
        ConfigModule::PortForward,
        SECTION_RULES,
        &[KEY_LIST],
        Value::Array(Vec::new()),
    )?;
    let Value::Array(items) = raw else {
        return Err(PortForwardError::Corrupt("portforward.toml 的 rules.list 必须是数组".to_string()));
    };
    items
        .into_iter()
        .map(|item| {
            item.try_into::<RuleRecord>()
                .map_err(|err| PortForwardError::Corrupt(format!("portforward.toml 中的规则格式错误: {err}")))
        })
        .collect()
}

/// 保存规则列表，整体覆盖 `rules.list`。
pub fn save_rules(store: &ConfigStore, records: &[RuleRecord]) -> Result<(), PortForwardError> {
    let items = records
        .iter()
        .map(Value::try_from)
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|err| PortForwardError::Corrupt(format!("规则序列化失败: {err}")))?;
    store.set(
        ConfigModule::PortForward,
        SECTION_RULES,
        &[KEY_LIST],
        Value::Array(items),
    )?;
    Ok(())
}
