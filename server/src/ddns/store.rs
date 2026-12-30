//! `ddns.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [settings]
//! webhook_enabled = false
//!
//! [tasks]
//! list = [ { id = "...", name = "...", zone = "example.com", records = [...], ... }, ... ]
//! ```
//!
//! 任务列表整体写回（与端口转发一致）：配置模块目前只提供读取与按键写入，
//! 整段覆盖既简单又保证文件内容与内存一致。本模块只依赖模型与配置模块的底层 API。

use toml::{Table, Value};

use super::error::DdnsError;
use super::model::{DdnsSettings, TaskRecord};
use crate::config::{ConfigModule, ConfigStore};

/// 全局设置所在的段名。
const SECTION_SETTINGS: &str = "settings";
/// 任务列表所在的段名。
const SECTION_TASKS: &str = "tasks";
/// 任务列表在 `tasks` 段内的键名。
const KEY_LIST: &str = "list";

/// 读取全局设置的结果。
#[derive(Debug, Default)]
pub struct LoadedSettings {
    /// 生效的设置；无法解析时为默认值。
    pub settings: DdnsSettings,
    /// 加载时的提示信息（供界面展示），为空表示加载正常。
    pub warnings: Vec<String>,
}

/// 读取全局设置。文件或段不存在时返回默认值。
///
/// `settings` 段无法解析时不阻止启动：回退到默认值并给出提示，保存设置时会按新值覆盖。
pub fn load_settings(store: &ConfigStore) -> Result<LoadedSettings, DdnsError> {
    let raw = store.get(
        ConfigModule::Ddns,
        SECTION_SETTINGS,
        &[],
        Value::Table(Table::new()),
    )?;
    Ok(match raw.try_into::<DdnsSettings>() {
        Ok(settings) => LoadedSettings {
            settings,
            warnings: Vec::new(),
        },
        Err(err) => LoadedSettings {
            settings: DdnsSettings::default(),
            warnings: vec![format!("ddns.toml 的 settings 段无法解析，已使用默认设置: {}", err.to_string().trim())],
        },
    })
}

/// 保存全局设置，逐个键写入 `settings` 段，文件中的其他段保持不变。
pub fn save_settings(store: &ConfigStore, settings: &DdnsSettings) -> Result<(), DdnsError> {
    let table = match Value::try_from(settings) {
        Ok(Value::Table(table)) => table,
        Ok(_) => return Err(DdnsError::Corrupt("全局设置无法序列化为表".to_string())),
        Err(err) => return Err(DdnsError::Corrupt(format!("全局设置序列化失败: {err}"))),
    };
    for (key, value) in table {
        store.set(ConfigModule::Ddns, SECTION_SETTINGS, &[key.as_str()], value)?;
    }
    Ok(())
}

/// 读取任务列表的结果。
#[derive(Debug, Default)]
pub struct LoadedTasks {
    /// 能够解析的任务，顺序与文件一致。
    pub valid: Vec<TaskRecord>,
    /// 加载时的提示信息：无法解析的条目与列表格式错误。
    /// 无法解析的条目不会参与运行，但其原始内容会在保存时保留在文件中。
    pub warnings: Vec<String>,
}

/// 读取任务列表。文件或列表不存在时返回空列表。
///
/// 单个任务无法解析（如旧版本格式、缺少必填字段）时只跳过该任务并给出提示，不阻止服务启动。
/// `tasks.list` 本身不是数组时同样不加载任何任务，并标记为错误，此时保存任务会被拒绝，避免覆盖文件内容。
pub fn load_tasks(store: &ConfigStore) -> Result<LoadedTasks, DdnsError> {
    let raw = store.get(ConfigModule::Ddns, SECTION_TASKS, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Ok(LoadedTasks {
            valid: Vec::new(),
            warnings: vec![LIST_NOT_ARRAY.to_string()],
        });
    };
    let mut loaded = LoadedTasks::default();
    for (index, item) in items.into_iter().enumerate() {
        match item.try_into::<TaskRecord>() {
            Ok(record) => loaded.valid.push(record),
            Err(err) => loaded.warnings.push(format!(
                "ddns.toml 第 {} 个任务无法解析，已跳过（原始内容保留在文件中，修正后重启服务生效）: {}",
                index + 1,
                err.to_string().trim()
            )),
        }
    }
    Ok(loaded)
}

/// `tasks.list` 不是数组时的提示文案。
const LIST_NOT_ARRAY: &str = "ddns.toml 的 tasks.list 必须是数组，本次未加载任何任务；修正文件后重启服务";

/// 保存任务列表，整体覆盖 `tasks.list`。
///
/// 文件中无法解析的条目会原样追加在末尾，避免保存其他任务时丢失用户尚未修正的内容。
/// 若 `tasks.list` 本身不是数组，则拒绝保存，防止覆盖用户手工编辑的内容。
pub fn save_tasks(store: &ConfigStore, records: &[TaskRecord]) -> Result<(), DdnsError> {
    let mut items = records
        .iter()
        .map(Value::try_from)
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|err| DdnsError::Corrupt(format!("任务序列化失败: {err}")))?;
    items.extend(unparsable_items(store)?);
    store.set(ConfigModule::Ddns, SECTION_TASKS, &[KEY_LIST], Value::Array(items))?;
    Ok(())
}

/// 返回文件中当前无法解析为任务的原始条目。`tasks.list` 不是数组时返回错误。
fn unparsable_items(store: &ConfigStore) -> Result<Vec<Value>, DdnsError> {
    let raw = store.get(ConfigModule::Ddns, SECTION_TASKS, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Err(DdnsError::Corrupt(format!("{LIST_NOT_ARRAY}，为避免覆盖内容已拒绝保存")));
    };
    Ok(items
        .into_iter()
        .filter(|item| item.clone().try_into::<TaskRecord>().is_err())
        .collect())
}
