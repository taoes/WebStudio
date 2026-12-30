//! 访问日志的磁盘保存（JSONL，每行一条）。
//!
//! 每条规则一个文件：`<日志目录>/portforward/<规则id>.access.jsonl`。
//!
//! - 写入：每条记录追加一行。写入发生在统计对象的锁内，保证内存与文件的顺序一致；
//! - 截断：文件行数超过保留条数的两倍时，由调用方用内存中的最近记录整体重写（临时文件 + 原子重命名）；
//! - 读取：服务启动时只保留最近 `max` 条，其余丢弃；无法解析的行记录警告后跳过；
//! - 规则 id 只接受字母、数字、`-`、`_`，其余情况不落盘，避免路径穿越。

use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::stats::{AccessLog, LogResult};

/// 子目录名（位于日志根目录下），与端口转发统计文件共用。
const SUBDIR: &str = "portforward";

/// 访问日志文件的扩展名。
const ACCESS_EXTENSION: &str = "access.jsonl";

/// 从文件读回的一行。协议以字符串保存，读取后再映射回 `&'static str`。
#[derive(Deserialize)]
struct StoredLog {
    time: u64,
    protocol: String,
    client: String,
    target: String,
    upload: u64,
    download: u64,
    duration_ms: u64,
    result: LogResult,
}

/// 计算规则的访问日志文件路径。规则 id 不合法时返回 None，日志仅保存在内存中。
pub fn access_path(log_dir: &Path, rule_id: &str) -> Option<PathBuf> {
    let safe = !rule_id.is_empty()
        && rule_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    safe.then(|| log_dir.join(SUBDIR).join(format!("{rule_id}.{ACCESS_EXTENSION}")))
}

/// 读取访问日志文件，只保留最近 `max` 条（最旧的在前）。
///
/// 返回值中的第二项是文件的总行数（含被跳过的损坏行），调用方据此判断是否需要截断。
/// 文件不存在视为没有日志；读取失败时记录警告并返回空结果，不阻止服务启动。
pub fn load(path: &Path, max: usize) -> (VecDeque<AccessLog>, usize) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            if err.kind() != ErrorKind::NotFound {
                tracing::warn!(file = %path.display(), error = %err, "读取端口转发访问日志失败，已从空开始");
            }
            return (VecDeque::new(), 0);
        }
    };
    let mut logs = VecDeque::new();
    let mut lines = 0;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        lines += 1;
        match parse_line(line) {
            Some(entry) => {
                logs.push_back(entry);
                while logs.len() > max {
                    logs.pop_front();
                }
            }
            None => tracing::warn!(file = %path.display(), "访问日志中有无法识别的行，已跳过"),
        }
    }
    (logs, lines)
}

/// 解析一行。协议不是 `tcp` / `udp` 时视为无法识别。
fn parse_line(line: &str) -> Option<AccessLog> {
    let stored: StoredLog = serde_json::from_str(line).ok()?;
    let protocol = match stored.protocol.as_str() {
        "tcp" => "tcp",
        "udp" => "udp",
        _ => return None,
    };
    Some(AccessLog {
        time: stored.time,
        protocol,
        client: stored.client,
        target: stored.target,
        upload: stored.upload,
        download: stored.download,
        duration_ms: stored.duration_ms,
        result: stored.result,
    })
}

/// 在文件末尾追加一条日志，目录不存在时先创建。
pub fn append(path: &Path, entry: &AccessLog) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    line.push('\n');
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}

/// 用给定的日志整体重写文件（按传入顺序，最旧的在前）。先写临时文件，再原子重命名覆盖。
pub fn rewrite<'a>(path: &Path, logs: impl Iterator<Item = &'a AccessLog>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = String::new();
    for entry in logs {
        text.push_str(&serde_json::to_string(entry).map_err(std::io::Error::other)?);
        text.push('\n');
    }
    let tmp = path.with_extension("access.jsonl.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// 删除访问日志文件。文件不存在视为已删除。
pub fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => tracing::warn!(file = %path.display(), error = %err, "删除端口转发访问日志文件失败"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试用临时目录，结束时删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-access-{name}-{}", std::process::id()));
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

    fn entry(client: &str) -> AccessLog {
        AccessLog {
            time: 1,
            protocol: "tcp",
            client: client.to_string(),
            target: "t:1".to_string(),
            upload: 10,
            download: 20,
            duration_ms: 3,
            result: LogResult::Ok,
        }
    }

    #[test]
    fn 追加后读回_只保留最近的条数() {
        let dir = TempDir::new("append");
        let path = access_path(&dir.0, "r1").expect("合法 id");
        for name in ["a", "b", "c"] {
            append(&path, &entry(name)).expect("追加");
        }
        let (logs, lines) = load(&path, 2);
        assert_eq!(lines, 3, "文件中仍有三行");
        let clients: Vec<&str> = logs.iter().map(|log| log.client.as_str()).collect();
        assert_eq!(clients, ["b", "c"], "只保留最近两条，最旧在前");
        assert_eq!(logs[0].upload, 10);
        assert_eq!(logs[0].result, LogResult::Ok);
    }

    #[test]
    fn 损坏行被跳过_不影响其余记录() {
        let dir = TempDir::new("corrupt");
        let path = access_path(&dir.0, "r2").expect("合法 id");
        append(&path, &entry("ok")).expect("追加");
        let mut text = std::fs::read_to_string(&path).expect("读取");
        text.push_str("这不是 JSON\n{\"protocol\":\"icmp\",\"time\":1,\"client\":\"x\",\"target\":\"y\",\"upload\":0,\"download\":0,\"duration_ms\":0,\"result\":\"ok\"}\n");
        std::fs::write(&path, text).expect("写入");
        let (logs, lines) = load(&path, 10);
        assert_eq!(lines, 3);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].client, "ok");
    }

    #[test]
    fn 重写只保留给定日志() {
        let dir = TempDir::new("rewrite");
        let path = access_path(&dir.0, "r3").expect("合法 id");
        for name in ["a", "b", "c", "d"] {
            append(&path, &entry(name)).expect("追加");
        }
        let keep = [entry("c"), entry("d")];
        rewrite(&path, keep.iter()).expect("重写");
        let (logs, lines) = load(&path, 10);
        assert_eq!(lines, 2);
        assert_eq!(logs.iter().map(|log| log.client.as_str()).collect::<Vec<_>>(), ["c", "d"]);
    }

    #[test]
    fn 非法规则_id_不落盘() {
        let dir = TempDir::new("bad-id");
        assert!(access_path(&dir.0, "../evil").is_none());
        assert!(access_path(&dir.0, "").is_none());
    }
}
