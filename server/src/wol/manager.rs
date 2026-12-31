//! 网络唤醒设备的增删改查。
//!
//! 设备列表保存在内存的互斥锁中；每次修改先写入 `wol.toml`，写入成功后再替换内存中的列表，
//! 写入失败时内存与文件保持一致（都不变）。唤醒操作不持有锁，发送期间不阻塞其他请求。

use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use super::error::WolError;
use super::model::{Device, DeviceDraft};
use super::store;
use crate::config::ConfigStore;

/// 网络唤醒设备管理器，供 API 层共享。
pub struct WolManager {
    /// `wol.toml` 的存储位置。
    store: ConfigStore,
    /// 设备列表。
    devices: Mutex<Vec<Device>>,
    /// 加载时的配置问题提示。
    warnings: Vec<String>,
}

impl WolManager {
    /// 从配置文件加载设备列表。
    pub fn load(store: ConfigStore) -> Result<Self, WolError> {
        let loaded = store::load(&store)?;
        loaded.warnings.iter().for_each(|warning| tracing::warn!(%warning, "网络唤醒配置存在问题"));
        tracing::info!(devices = loaded.devices.len(), "网络唤醒配置已加载");
        Ok(Self {
            store,
            devices: Mutex::new(loaded.devices),
            warnings: loaded.warnings,
        })
    }

    /// 加载时的配置提示。
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// 返回全部设备的副本。
    pub fn list(&self) -> Vec<Device> {
        self.lock().clone()
    }

    /// 按 id 查找设备的副本。
    pub fn get(&self, id: &str) -> Result<Device, WolError> {
        self.lock()
            .iter()
            .find(|device| device.id == id)
            .cloned()
            .ok_or_else(|| WolError::NotFound(id.to_string()))
    }

    /// 新增设备。
    pub fn create(&self, draft: DeviceDraft) -> Result<Device, WolError> {
        let mut devices = self.lock();
        let device = draft.into_device(new_id(), now());
        let mut next = devices.clone();
        next.push(device.clone());
        store::save(&self.store, &next)?;
        *devices = next;
        Ok(device)
    }

    /// 修改设备。设备 id 保持不变。
    pub fn update(&self, id: &str, draft: DeviceDraft) -> Result<Device, WolError> {
        let mut devices = self.lock();
        let index = devices
            .iter()
            .position(|device| device.id == id)
            .ok_or_else(|| WolError::NotFound(id.to_string()))?;
        let device = draft.into_device(id.to_string(), now());
        let mut next = devices.clone();
        next[index] = device.clone();
        store::save(&self.store, &next)?;
        *devices = next;
        Ok(device)
    }

    /// 删除设备。
    pub fn remove(&self, id: &str) -> Result<(), WolError> {
        let mut devices = self.lock();
        let index = devices
            .iter()
            .position(|device| device.id == id)
            .ok_or_else(|| WolError::NotFound(id.to_string()))?;
        let mut next = devices.clone();
        next.remove(index);
        store::save(&self.store, &next)?;
        *devices = next;
        Ok(())
    }

    /// 获取设备列表的锁。锁中毒时仍然使用内部数据，避免一次 panic 之后所有请求都失败。
    fn lock(&self) -> MutexGuard<'_, Vec<Device>> {
        self.devices.lock().unwrap_or_else(|err| err.into_inner())
    }
}

/// 当前 Unix 时间戳（秒）。系统时间早于 1970 年时记为 0。
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// 生成设备 id：纳秒时间戳加进程内自增计数，保证同一进程内不重复。
fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}
