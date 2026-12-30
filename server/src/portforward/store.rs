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

/// 读取全局设置的结果。
#[derive(Debug, Default)]
pub struct LoadedSettings {
    /// 生效的设置；无法解析或取值越界时为默认值。
    pub settings: Settings,
    /// 加载时的提示信息（供界面展示），为空表示加载正常。
    pub warnings: Vec<String>,
}

/// 读取全局设置。文件或段不存在时返回默认值；字段缺失时逐项使用默认值。
///
/// 段无法解析或取值越界时不阻止启动：回退到默认值并给出提示，保存设置时会按新值覆盖。
pub fn load_settings(store: &ConfigStore) -> Result<LoadedSettings, PortForwardError> {
    let raw = store.get(
        ConfigModule::PortForward,
        SECTION_SETTINGS,
        &[],
        Value::Table(Table::new()),
    )?;
    let parsed = raw
        .try_into::<Settings>()
        .map_err(|err| format!("portforward.toml 的 settings 段格式错误: {}", err.to_string().trim()))
        .and_then(|settings| {
            settings
                .validate()
                .map(|()| settings)
                .map_err(|err| format!("portforward.toml 的全局设置无效: {err}"))
        });
    Ok(match parsed {
        Ok(settings) => LoadedSettings {
            settings,
            warnings: Vec::new(),
        },
        Err(warning) => LoadedSettings {
            settings: Settings::default(),
            warnings: vec![format!("{warning}，已使用默认设置")],
        },
    })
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

/// 读取规则列表的结果。
#[derive(Debug, Default)]
pub struct LoadedRules {
    /// 能够解析的规则，顺序与文件一致。
    pub valid: Vec<RuleRecord>,
    /// 加载时的提示信息：无法解析的规则与列表格式错误。
    /// 无法解析的规则不会参与运行，但其原始内容会在保存时保留在文件中。
    pub warnings: Vec<String>,
}

/// 读取规则列表。文件或列表不存在时返回空列表。
///
/// 单条规则无法解析时只跳过该规则并给出提示，不阻止服务启动。
/// `rules.list` 本身不是数组时同样不加载任何规则，此时保存规则会被拒绝，避免覆盖文件内容。
pub fn load_rules(store: &ConfigStore) -> Result<LoadedRules, PortForwardError> {
    let raw = store.get(
        ConfigModule::PortForward,
        SECTION_RULES,
        &[KEY_LIST],
        Value::Array(Vec::new()),
    )?;
    let Value::Array(items) = raw else {
        return Ok(LoadedRules {
            valid: Vec::new(),
            warnings: vec![LIST_NOT_ARRAY.to_string()],
        });
    };
    let mut loaded = LoadedRules::default();
    for (index, item) in items.into_iter().enumerate() {
        match item.try_into::<RuleRecord>() {
            Ok(record) => loaded.valid.push(record),
            Err(err) => loaded.warnings.push(format!(
                "portforward.toml 第 {} 条规则无法解析，已跳过（原始内容保留在文件中，修正后重启服务生效）: {}",
                index + 1,
                err.to_string().trim()
            )),
        }
    }
    Ok(loaded)
}

/// `rules.list` 不是数组时的提示文案。
const LIST_NOT_ARRAY: &str = "portforward.toml 的 rules.list 必须是数组，本次未加载任何规则；修正文件后重启服务";

/// 保存规则列表，整体覆盖 `rules.list`。
///
/// 文件中无法解析的规则会原样追加在末尾，避免保存其他规则时丢失用户尚未修正的内容。
/// 若 `rules.list` 本身不是数组，则拒绝保存，防止覆盖用户手工编辑的内容。
pub fn save_rules(store: &ConfigStore, records: &[RuleRecord]) -> Result<(), PortForwardError> {
    let mut items = records
        .iter()
        .map(Value::try_from)
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|err| PortForwardError::Corrupt(format!("规则序列化失败: {err}")))?;
    items.extend(unparsable_items(store)?);
    store.set(
        ConfigModule::PortForward,
        SECTION_RULES,
        &[KEY_LIST],
        Value::Array(items),
    )?;
    Ok(())
}

/// 返回文件中当前无法解析为规则的原始条目。`rules.list` 不是数组时返回错误。
fn unparsable_items(store: &ConfigStore) -> Result<Vec<Value>, PortForwardError> {
    let raw = store.get(
        ConfigModule::PortForward,
        SECTION_RULES,
        &[KEY_LIST],
        Value::Array(Vec::new()),
    )?;
    let Value::Array(items) = raw else {
        return Err(PortForwardError::Corrupt(format!("{LIST_NOT_ARRAY}，为避免覆盖内容已拒绝保存")));
    };
    Ok(items
        .into_iter()
        .filter(|item| item.clone().try_into::<RuleRecord>().is_err())
        .collect())
}
