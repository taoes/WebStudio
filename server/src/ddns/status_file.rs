//! 任务运行状态的磁盘保存。
//!
//! 每个任务一个 JSON 文件：`<日志目录>/ddns/<任务id>.status.json`，内容为 [`TaskStatus`]。
//! 保存的目的是让域名列表中的“当前记录值”、IP、最近同步时间等在服务重启后仍可见，
//! 且任务未启用或尚未到达首次执行时也不会丢失。
//!
//! - 写入采用“临时文件 + 原子重命名”，避免写到一半时文件损坏；
//! - 读取失败或内容损坏时回退为空状态并记录警告，不阻止服务启动；
//! - 状态仅作为展示与判断依据使用，配置仍以 `ddns.toml` 为准。

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::log::task_file;
use super::status::TaskStatus;

/// 状态文件的扩展名（位于 `ddns/` 子目录下）。
const STATUS_EXTENSION: &str = "status.json";

/// 计算某个任务的状态文件路径。任务 id 不合法时返回 None，状态仅保存在内存中。
pub fn status_path(log_dir: &Path, task_id: &str) -> Option<PathBuf> {
    task_file(log_dir, task_id, STATUS_EXTENSION)
}

/// 读取任务状态。文件不存在视为从未执行，返回默认状态；损坏时记录警告并返回默认状态。
pub fn load(path: &Path) -> TaskStatus {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
            tracing::warn!(file = %path.display(), error = %err, "动态域名状态文件损坏，已按空状态处理");
            TaskStatus::default()
        }),
        Err(err) if err.kind() == ErrorKind::NotFound => TaskStatus::default(),
        Err(err) => {
            tracing::warn!(file = %path.display(), error = %err, "读取动态域名状态文件失败，已按空状态处理");
            TaskStatus::default()
        }
    }
}

/// 保存任务状态：先写临时文件，再原子重命名覆盖。目录不存在时先创建。
pub fn save(path: &Path, status: &TaskStatus) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(status).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("status.json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// 删除状态文件。文件不存在视为已删除。
pub fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => tracing::warn!(file = %path.display(), error = %err, "删除动态域名状态文件失败"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddns::status::{RecordState, RecordStatus, WebhookState};
    use crate::ddns::model::RecordType;

    /// 测试用临时目录，结束时删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-status-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn 保存后重新读取内容一致() {
        let dir = TempDir::new("roundtrip");
        let path = status_path(&dir.0, "task1").expect("合法 id");
        let status = TaskStatus {
            ipv4: "203.0.113.7".to_string(),
            last_sync_time: 100,
            last_work_time: 120,
            records: vec![RecordStatus {
                fqdn: "web.draw-x.com".to_string(),
                record_type: RecordType::A,
                value: "203.0.113.7".to_string(),
                state: RecordState::Synced,
                message: "已更新记录".to_string(),
                updated_at: 120,
            }],
            webhook_state: WebhookState::Success,
            ..TaskStatus::default()
        };
        save(&path, &status).expect("保存");
        assert_eq!(load(&path), status);
    }

    #[test]
    fn 文件不存在或损坏时返回默认状态() {
        let dir = TempDir::new("broken");
        let missing = status_path(&dir.0, "missing").expect("合法 id");
        assert_eq!(load(&missing), TaskStatus::default());

        let path = status_path(&dir.0, "broken").expect("合法 id");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load(&path), TaskStatus::default());
    }

    #[test]
    fn 删除状态文件() {
        let dir = TempDir::new("remove");
        let path = status_path(&dir.0, "task2").expect("合法 id");
        save(&path, &TaskStatus::default()).expect("保存");
        remove(&path);
        assert!(!path.exists());
    }
}
