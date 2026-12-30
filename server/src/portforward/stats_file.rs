//! 规则累计流量的磁盘保存。
//!
//! 每条规则一个 JSON 文件：`<日志目录>/portforward/<规则id>.stats.json`，内容为 [`Totals`]。
//! 只保存上行、下行的累计字节数；连接数与访问日志属于运行时数据，不保存。
//!
//! - 写入采用“临时文件 + 原子重命名”，避免写到一半时文件损坏；
//! - 读取失败或内容损坏时回退为 0 并记录警告，不阻止服务启动；
//! - 规则 id 只接受字母、数字、`-`、`_`，其余情况不落盘，避免路径穿越。

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 子目录名（位于日志根目录下）。
const SUBDIR: &str = "portforward";

/// 统计文件的扩展名。
const STATS_EXTENSION: &str = "stats.json";

/// 规则的累计流量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Totals {
    /// 上行累计字节数（客户端到目标）。
    pub upload: u64,
    /// 下行累计字节数（目标到客户端）。
    pub download: u64,
}

/// 计算规则的统计文件路径。规则 id 不合法时返回 None，统计仅保存在内存中。
pub fn stats_path(log_dir: &Path, rule_id: &str) -> Option<PathBuf> {
    let safe = !rule_id.is_empty()
        && rule_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    safe.then(|| log_dir.join(SUBDIR).join(format!("{rule_id}.{STATS_EXTENSION}")))
}

/// 读取累计流量。文件不存在视为从未统计，返回 0；损坏时记录警告并返回 0。
pub fn load(path: &Path) -> Totals {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
            tracing::warn!(file = %path.display(), error = %err, "端口转发统计文件损坏，已从 0 开始统计");
            Totals::default()
        }),
        Err(err) if err.kind() == ErrorKind::NotFound => Totals::default(),
        Err(err) => {
            tracing::warn!(file = %path.display(), error = %err, "读取端口转发统计文件失败，已从 0 开始统计");
            Totals::default()
        }
    }
}

/// 保存累计流量：先写临时文件，再原子重命名覆盖。目录不存在时先创建。
pub fn save(path: &Path, totals: &Totals) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string(totals).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("stats.json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// 删除统计文件。文件不存在视为已删除。
pub fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => tracing::warn!(file = %path.display(), error = %err, "删除端口转发统计文件失败"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试用临时目录，结束时删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-pfstats-{tag}-{}", std::process::id()));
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
    fn 保存后重新读取一致() {
        let dir = TempDir::new("roundtrip");
        let path = stats_path(&dir.0, "rule1").expect("合法 id");
        let totals = Totals {
            upload: 123_456,
            download: 987_654_321,
        };
        save(&path, &totals).expect("保存");
        assert_eq!(load(&path), totals);
    }

    #[test]
    fn 缺失或损坏时从零开始() {
        let dir = TempDir::new("broken");
        let missing = stats_path(&dir.0, "missing").expect("合法 id");
        assert_eq!(load(&missing), Totals::default());

        let path = stats_path(&dir.0, "broken").expect("合法 id");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "oops").unwrap();
        assert_eq!(load(&path), Totals::default());
    }

    #[test]
    fn 不安全的规则id不落盘() {
        let dir = TempDir::new("unsafe");
        assert!(stats_path(&dir.0, "../x").is_none());
        assert!(stats_path(&dir.0, "").is_none());
    }
}
