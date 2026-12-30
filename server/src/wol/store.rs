//! `wol.toml` 的读写。
//!
//! 文件结构：
//!
//! ```toml
//! [devices]
//! list = [ { id = "...", name = "...", macs = ["ea:75:..."], broadcast_ips = [], port = 9, repeat = 5, updated_at = 0 } ]
//! ```
//!
//! 列表整段覆盖写回。读取时单条记录解析失败或内容不合法：该条跳过并给出提示。
//! 与 ssl 不同，这里不保留原始条目，因为设备只含网络参数，不含需要保护的密钥。

use toml::Value;

use super::error::WolError;
use super::model::Device;
use crate::config::{ConfigModule, ConfigStore};

/// 设备列表所在的段名。
const SECTION: &str = "devices";
/// 列表在段内的键名。
const KEY_LIST: &str = "list";

/// 读取结果：可用的设备与给页面展示的提示。
pub struct Loaded {
    /// 解析成功且内容合法的设备。
    pub devices: Vec<Device>,
    /// 配置问题提示，正常时为空。
    pub warnings: Vec<String>,
}

/// 读取设备列表。文件或段不存在时返回空列表。
pub fn load(store: &ConfigStore) -> Result<Loaded, WolError> {
    let raw = store.get(ConfigModule::Wol, SECTION, &[KEY_LIST], Value::Array(Vec::new()))?;
    let Value::Array(items) = raw else {
        return Ok(Loaded {
            devices: Vec::new(),
            warnings: vec!["wol.toml 的 devices.list 不是数组，已按空处理".to_string()],
        });
    };
    let mut loaded = Loaded {
        devices: Vec::with_capacity(items.len()),
        warnings: Vec::new(),
    };
    for (index, item) in items.into_iter().enumerate() {
        match item.try_into::<Device>() {
            Ok(device) if device.is_valid() => loaded.devices.push(device),
            Ok(_) => loaded.warnings.push(format!(
                "wol.toml 第 {} 条设备数据不合法，已跳过",
                index + 1
            )),
            Err(err) => loaded.warnings.push(format!(
                "wol.toml 第 {} 条设备记录格式错误，已跳过: {}",
                index + 1,
                err.to_string().trim()
            )),
        }
    }
    Ok(loaded)
}

/// 整段覆盖写回设备列表。
pub fn save(store: &ConfigStore, devices: &[Device]) -> Result<(), WolError> {
    let value = Value::try_from(devices)
        .map_err(|err| WolError::Internal(format!("序列化设备列表失败: {err}")))?;
    store.set(ConfigModule::Wol, SECTION, &[KEY_LIST], value)?;
    Ok(())
}
