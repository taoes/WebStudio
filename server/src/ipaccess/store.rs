//! `ipaccess.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [settings]
//! mode = "off"            # off | whitelist | blacklist
//!
//! [whitelist]
//! list = [ { id = "...", ip = "192.168.1.10", remark = "家里" } ]
//!
//! [blacklist]
//! list = [ ... ]
//! ```
//!
//! 与其他模块不同，这里的单条记录解析失败或 IP 不合法时直接跳过并给出提示（不做原样保留），
//! 因为规则只含 IP 与备注，不含需要保护的密钥。

use toml::Value;

use super::error::IpAccessError;
use super::model::{AccessMode, ListKind, Rule, normalize_ip};
use crate::config::{ConfigModule, ConfigStore};

/// 设置段名。
const SECTION_SETTINGS: &str = "settings";
/// 模式在设置段内的键名。
const KEY_MODE: &str = "mode";
/// 列表在段内的键名。
const KEY_LIST: &str = "list";

/// 名单种类对应的段名。
fn section_of(kind: ListKind) -> &'static str {
    match kind {
        ListKind::Whitelist => "whitelist",
        ListKind::Blacklist => "blacklist",
    }
}

/// 读取访问模式。缺失时为关闭；取值非法时使用关闭并给出提示。
pub fn load_mode(store: &ConfigStore) -> Result<(AccessMode, Vec<String>), IpAccessError> {
    let raw = store.get(
        ConfigModule::IpAccess,
        SECTION_SETTINGS,
        &[KEY_MODE],
        Value::String("off".to_string()),
    )?;
    match raw.try_into::<AccessMode>() {
        Ok(mode) => Ok((mode, Vec::new())),
        Err(err) => Ok((
            AccessMode::Off,
            vec![format!("ipaccess.toml 的访问模式取值不合法，已按关闭处理: {}", err.to_string().trim())],
        )),
    }
}

/// 读取某个名单。不合法的条目跳过并给出提示。
pub fn load_rules(store: &ConfigStore, kind: ListKind) -> Result<(Vec<Rule>, Vec<String>), IpAccessError> {
    let section = section_of(kind);
    let raw = store.get(ConfigModule::IpAccess, section, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Ok((
            Vec::new(),
            vec![format!("ipaccess.toml 的 {section}.list 不是数组，已按空处理")],
        ));
    };
    let mut rules = Vec::with_capacity(items.len());
    let mut warnings = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        match item.try_into::<Rule>() {
            Ok(rule) => match normalize_ip(&rule.ip) {
                Ok(ip) => rules.push(Rule { ip, ..rule }),
                Err(_) => warnings.push(format!(
                    "ipaccess.toml 的 {section} 第 {} 条 IP 不合法，已跳过: {}",
                    index + 1,
                    rule.ip
                )),
            },
            Err(err) => warnings.push(format!(
                "ipaccess.toml 的 {section} 第 {} 条记录格式错误，已跳过: {}",
                index + 1,
                err.to_string().trim()
            )),
        }
    }
    Ok((rules, warnings))
}

/// 整体保存访问模式与两个名单。
pub fn save(
    store: &ConfigStore,
    mode: AccessMode,
    whitelist: &[Rule],
    blacklist: &[Rule],
) -> Result<(), IpAccessError> {
    let mode_value = Value::try_from(mode)
        .map_err(|err| IpAccessError::Internal(format!("序列化访问模式失败: {err}")))?;
    store.set(ConfigModule::IpAccess, SECTION_SETTINGS, &[KEY_MODE], mode_value)?;
    save_rules(store, ListKind::Whitelist, whitelist)?;
    save_rules(store, ListKind::Blacklist, blacklist)
}

/// 整段覆盖写回某个名单。
fn save_rules(store: &ConfigStore, kind: ListKind, rules: &[Rule]) -> Result<(), IpAccessError> {
    let value = Value::try_from(rules)
        .map_err(|err| IpAccessError::Internal(format!("序列化名单失败: {err}")))?;
    store.set(ConfigModule::IpAccess, section_of(kind), &[KEY_LIST], value)?;
    Ok(())
}
