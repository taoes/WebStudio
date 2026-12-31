//! `webservice.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [rules]
//! list = [ { id = "...", name = "...", enabled = true, listen_port = 16666, sub_rules = [...], ... } ]
//! ```
//!
//! 规则列表整体写回。读取时单条规则无法解析：跳过并给出提示，保存时原始条目原样追加在末尾，
//! 避免保存其他规则时丢失用户尚未修正的内容（与端口转发的处理方式一致）。
//! `rules.list` 本身不是数组时拒绝保存，防止覆盖用户手工编辑的文件。

use toml::Value;

use super::error::WebServiceError;
use super::model::RuleRecord;
use crate::config::{ConfigModule, ConfigStore};

/// 规则列表所在的段名。
const SECTION: &str = "rules";
/// 列表在段内的键名。
const KEY_LIST: &str = "list";
/// `rules.list` 不是数组时的提示文案。
const LIST_NOT_ARRAY: &str = "webservice.toml 的 rules.list 必须是数组，本次未加载任何规则；修正文件后重启服务";
/// 分组列表所在的段名（`[groups] list = ["...", ...]`）。分组是普通的名称列表，与规则列表分开保存。
const GROUPS_SECTION: &str = "groups";
/// `groups.list` 不是数组时的提示文案。
const GROUPS_NOT_ARRAY: &str = "webservice.toml 的 groups.list 必须是数组，本次未加载任何分组；修正文件后重启服务";

/// 读取结果：可用的规则与给页面展示的提示。
#[derive(Debug, Default)]
pub struct Loaded {
    /// 解析成功的规则，顺序与文件一致。
    pub records: Vec<RuleRecord>,
    /// 配置问题提示，正常时为空。
    pub warnings: Vec<String>,
}

/// 读取规则列表。文件或段不存在时返回空列表。
pub fn load(store: &ConfigStore) -> Result<Loaded, WebServiceError> {
    let raw = store.get(ConfigModule::WebService, SECTION, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Ok(Loaded {
            records: Vec::new(),
            warnings: vec![LIST_NOT_ARRAY.to_string()],
        });
    };
    let mut loaded = Loaded::default();
    for (index, item) in items.into_iter().enumerate() {
        match item.try_into::<RuleRecord>() {
            Ok(record) => loaded.records.push(record),
            Err(err) => loaded.warnings.push(format!(
                "webservice.toml 第 {} 条规则无法解析，已跳过（原始内容保留在文件中，修正后重启服务生效）: {}",
                index + 1,
                err.to_string().trim()
            )),
        }
    }
    Ok(loaded)
}

/// 整段覆盖写回规则列表，并保留文件中无法解析的原始条目。
pub fn save(store: &ConfigStore, records: &[RuleRecord]) -> Result<(), WebServiceError> {
    let mut items = records
        .iter()
        .map(Value::try_from)
        .collect::<Result<Vec<Value>, _>>()
        .map_err(|err| WebServiceError::Internal(format!("序列化规则列表失败: {err}")))?;
    items.extend(unparsable_items(store)?);
    store.set(ConfigModule::WebService, SECTION, &[KEY_LIST], Value::Array(items))?;
    Ok(())
}

/// 返回文件中当前无法解析为规则的原始条目。`rules.list` 不是数组时拒绝，避免覆盖用户内容。
fn unparsable_items(store: &ConfigStore) -> Result<Vec<Value>, WebServiceError> {
    let raw = store.get(ConfigModule::WebService, SECTION, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Err(WebServiceError::Invalid(format!("{LIST_NOT_ARRAY}，为避免覆盖内容已拒绝保存")));
    };
    Ok(items
        .into_iter()
        .filter(|item| item.clone().try_into::<RuleRecord>().is_err())
        .collect())
}

/// 分组读取结果。
#[derive(Debug, Default)]
pub struct GroupsLoaded {
    /// 分组名，顺序与文件一致；已去掉首尾空白并去重。
    pub names: Vec<String>,
    /// 配置问题提示，正常时为空。
    pub warnings: Vec<String>,
}

/// 读取分组列表。文件或段不存在时返回空列表；非字符串或空白的条目跳过并给出提示。
pub fn load_groups(store: &ConfigStore) -> Result<GroupsLoaded, WebServiceError> {
    let raw = store.get(ConfigModule::WebService, GROUPS_SECTION, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Ok(GroupsLoaded {
            names: Vec::new(),
            warnings: vec![GROUPS_NOT_ARRAY.to_string()],
        });
    };
    let mut loaded = GroupsLoaded::default();
    for (index, item) in items.iter().enumerate() {
        match item.as_str().map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) if loaded.names.iter().any(|existing| existing == name) => {}
            Some(name) => loaded.names.push(name.to_string()),
            None => loaded.warnings.push(format!(
                "webservice.toml 第 {} 个分组不是有效的名称，已跳过（保存时原样保留在文件中）",
                index + 1
            )),
        }
    }
    Ok(loaded)
}

/// 整段覆盖写回分组列表，并保留文件中无法识别的原始条目。`groups.list` 不是数组时拒绝保存。
pub fn save_groups(store: &ConfigStore, names: &[String]) -> Result<(), WebServiceError> {
    let raw = store.get(ConfigModule::WebService, GROUPS_SECTION, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(existing) = raw else {
        return Err(WebServiceError::Invalid(format!("{GROUPS_NOT_ARRAY}，为避免覆盖内容已拒绝保存")));
    };
    let mut items: Vec<Value> = names.iter().cloned().map(Value::String).collect();
    items.extend(
        existing
            .into_iter()
            .filter(|item| item.as_str().map(str::trim).filter(|name| !name.is_empty()).is_none()),
    );
    store.set(ConfigModule::WebService, GROUPS_SECTION, &[KEY_LIST], Value::Array(items))?;
    Ok(())
}
