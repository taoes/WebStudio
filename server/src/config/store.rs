//! TOML 配置文件的底层读写。
//!
//! 配置文件结构为 `[section]` 段，段内可嵌套子表，键通过 `keys` 路径逐级访问：
//! `get(module, "tls", &["cert", "path"], default)` 对应 `[tls.cert]` 下的 `path` 键。

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use toml::{Table, Value};

use super::ConfigModule;
use super::error::ConfigError;

/// 进程内的写锁，串行化“读取-修改-写回”，避免同一进程内并发写丢失更新。
/// 不同进程之间的并发写入不在保护范围内。
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// 配置文件存储，绑定到一个配置目录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigStore {
    /// 配置文件所在目录，各模块文件位于其下。
    dir: PathBuf,
}

impl ConfigStore {
    /// 以给定目录创建存储。目录不存在不会报错，读取时按“文件不存在”处理，写入时自动创建。
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// 返回某个模块对应的配置文件完整路径。
    pub fn path_of(&self, module: ConfigModule) -> PathBuf {
        self.dir.join(module.file_name())
    }

    /// 读取配置值。
    ///
    /// - 文件、段或键不存在：返回 `default_value`，不报错。
    /// - `keys` 为空：返回整个段（以表的形式）。
    /// - 没有读取权限、文件不是合法 TOML：返回错误，不使用默认值掩盖问题。
    pub fn get(
        &self,
        module: ConfigModule,
        section: &str,
        keys: &[&str],
        default_value: Value,
    ) -> Result<Value, ConfigError> {
        let path = self.path_of(module);
        let Some(root) = read_table(&path)? else {
            return Ok(default_value);
        };
        Ok(lookup(&root, section, keys).cloned().unwrap_or(default_value))
    }

    /// 写入配置值，路径上缺失的段与子表会自动创建，文件中的其他内容保持不变。
    ///
    /// - 文件不存在时会创建文件（以及配置目录）。
    /// - 已存在的同名键会被覆盖。
    /// - 路径中间某级已存在且不是表时报 [`ConfigError::InvalidStructure`]，不做破坏性改写。
    /// - 写入采用“临时文件 + 重命名”，写入中途失败不会留下半截配置文件；
    ///   已有文件的权限位会保留。
    pub fn set(
        &self,
        module: ConfigModule,
        section: &str,
        keys: &[&str],
        value: Value,
    ) -> Result<(), ConfigError> {
        validate_name(section)?;
        if keys.is_empty() {
            return Err(ConfigError::InvalidName("写入时必须指定键".to_string()));
        }
        for key in keys {
            validate_name(key)?;
        }

        // 锁中毒（其他线程持锁时 panic）不影响数据正确性，直接取回内部值继续。
        let _guard = WRITE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

        let path = self.path_of(module);
        ensure_writable(&path)?;
        let mut root = read_table(&path)?.unwrap_or_default();
        insert(&mut root, section, keys, value)?;
        write_atomic(&path, &root)
    }
}

/// 读取并解析配置文件为根表。
///
/// 返回 `Ok(None)` 表示文件不存在（包括所在目录不存在），由调用方决定如何处理。
fn read_table(path: &Path) -> Result<Option<Table>, ConfigError> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str::<Table>(&text)
            .map(Some)
            .map_err(|source| ConfigError::Parse {
                path: path.to_path_buf(),
                source,
            }),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(read_error(path, err)),
    }
}

/// 按 `section` 再逐级按 `keys` 查找值，任一级不存在或不是表则返回 None。
fn lookup<'a>(root: &'a Table, section: &str, keys: &[&str]) -> Option<&'a Value> {
    let mut current: &Value = root.get(section)?;
    for key in keys {
        current = current.as_table()?.get(*key)?;
    }
    Some(current)
}

/// 在根表中插入值，缺失的中间表自动创建；遇到非表的中间值时报错。
fn insert(root: &mut Table, section: &str, keys: &[&str], value: Value) -> Result<(), ConfigError> {
    // 路径形如 section.k1.k2...，最后一级是要写入的键，其余各级都必须是表。
    let (last, parents) = keys.split_last().ok_or_else(|| {
        ConfigError::InvalidName("写入时必须指定键".to_string())
    })?;

    let mut table = root;
    let mut walked = String::from(section);
    let parent_names = std::iter::once(section).chain(parents.iter().copied());
    for (index, name) in parent_names.enumerate() {
        if index > 0 {
            walked.push('.');
            walked.push_str(name);
        }
        let entry = table
            .entry(name.to_string())
            .or_insert_with(|| Value::Table(Table::new()));
        table = entry
            .as_table_mut()
            .ok_or_else(|| ConfigError::InvalidStructure { path: walked.clone() })?;
    }
    table.insert((*last).to_string(), value);
    Ok(())
}

/// 校验段名与键名：不允许空白，避免生成难以理解的配置。
fn validate_name(name: &str) -> Result<(), ConfigError> {
    if name.trim().is_empty() {
        return Err(ConfigError::InvalidName(format!("名称不能为空: {name:?}")));
    }
    Ok(())
}

/// 写入前检查：已存在的文件若被设为只读，直接报权限错误，而不是靠重命名悄悄覆盖。
fn ensure_writable(path: &Path) -> Result<(), ConfigError> {
    match fs::metadata(path) {
        Ok(meta) if meta.permissions().readonly() => Err(ConfigError::WritePermissionDenied {
            path: path.to_path_buf(),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        }),
        // 文件不存在或可读元数据时，交给后续写入步骤判断目录权限等问题。
        _ => Ok(()),
    }
}

/// 以“临时文件 + 重命名”的方式原子写入，并保留原文件的权限位。
fn write_atomic(path: &Path, root: &Table) -> Result<(), ConfigError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|err| write_error(dir, err))?;

    let text = toml::to_string_pretty(root)?;

    // 临时文件与目标同目录，保证 rename 不跨文件系统。
    let tmp_path = path.with_extension("toml.tmp");
    let existing_perms = fs::metadata(path).ok().map(|meta| meta.permissions());

    let write_result = (|| -> io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        if let Some(perms) = existing_perms {
            fs::set_permissions(&tmp_path, perms)?;
        }
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(write_error(&tmp_path, err));
    }

    fs::rename(&tmp_path, path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        write_error(path, err)
    })
}

/// 把读取阶段的 IO 错误映射为带路径的语义化错误。
fn read_error(path: &Path, err: io::Error) -> ConfigError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        ConfigError::ReadPermissionDenied {
            path: path.to_path_buf(),
            source: err,
        }
    } else {
        ConfigError::Io {
            path: path.to_path_buf(),
            source: err,
        }
    }
}

/// 把写入阶段的 IO 错误映射为带路径的语义化错误。
fn write_error(path: &Path, err: io::Error) -> ConfigError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        ConfigError::WritePermissionDenied {
            path: path.to_path_buf(),
            source: err,
        }
    } else {
        ConfigError::Io {
            path: path.to_path_buf(),
            source: err,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 为每个测试创建独立的临时配置目录，测试结束后由 `Guard` 恢复权限并删除。
    struct Guard(PathBuf);

    impl Guard {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-cfg-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("创建临时配置目录");
            Self(dir)
        }

        fn store(&self) -> ConfigStore {
            ConfigStore::new(&self.0)
        }

        fn file(&self) -> PathBuf {
            self.0.join(ConfigModule::Server.file_name())
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            // 先恢复目录与文件的可写权限，否则可能删除失败。
            restore_writable(&self.0);
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("设置权限");
    }

    #[cfg(unix)]
    fn restore_writable(dir: &Path) {
        set_mode(dir, 0o755);
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                set_mode(&entry.path(), 0o644);
            }
        }
    }

    #[cfg(not(unix))]
    fn set_mode(_path: &Path, _mode: u32) {}

    #[cfg(not(unix))]
    fn restore_writable(_dir: &Path) {}

    fn s(text: &str) -> Value {
        Value::String(text.to_string())
    }

    #[test]
    fn 文件不存在时返回默认值且不创建文件() {
        let guard = Guard::new("missing");
        let got = guard
            .store()
            .get(ConfigModule::Server, "web", &["port"], Value::Integer(9409))
            .unwrap();
        assert_eq!(got, Value::Integer(9409));
        assert!(!guard.file().exists(), "读取不应创建文件");
    }

    #[test]
    fn 段或键不存在时返回默认值() {
        let guard = Guard::new("nokey");
        guard.store().set(ConfigModule::Server, "web", &["port"], Value::Integer(1)).unwrap();

        let no_section = guard
            .store()
            .get(ConfigModule::Server, "missing", &["port"], s("d"))
            .unwrap();
        assert_eq!(no_section, s("d"));

        let no_key = guard.store().get(ConfigModule::Server, "web", &["host"], s("d")).unwrap();
        assert_eq!(no_key, s("d"));

        // 路径中间经过的不是表，同样视为不存在。
        let through_scalar = guard
            .store()
            .get(ConfigModule::Server, "web", &["port", "deeper"], s("d"))
            .unwrap();
        assert_eq!(through_scalar, s("d"));
    }

    #[test]
    fn 读取嵌套键与整段() {
        let guard = Guard::new("nested");
        fs::write(
            guard.file(),
            "[tls]\nenabled = true\n[tls.cert]\npath = \"/etc/ssl/a.pem\"\n",
        )
        .unwrap();
        let store = guard.store();

        let path = store
            .get(ConfigModule::Server, "tls", &["cert", "path"], s("d"))
            .unwrap();
        assert_eq!(path, s("/etc/ssl/a.pem"));

        // keys 为空时返回整段表。
        let section = store.get(ConfigModule::Server, "tls", &[], Value::Table(Table::new())).unwrap();
        let table = section.as_table().expect("整段应为表");
        assert_eq!(table.get("enabled"), Some(&Value::Boolean(true)));
    }

    #[test]
    fn 写入会创建文件与嵌套表并可读回() {
        let guard = Guard::new("write");
        let store = guard.store();
        store
            .set(ConfigModule::Server, "tls", &["cert", "path"], s("/a.pem"))
            .unwrap();
        assert!(guard.file().is_file());
        let got = store
            .get(ConfigModule::Server, "tls", &["cert", "path"], s("d"))
            .unwrap();
        assert_eq!(got, s("/a.pem"));
        // 临时文件不应残留。
        assert!(!guard.0.join("server.toml.tmp").exists());
    }

    #[test]
    fn 写入保留文件中的其他内容() {
        let guard = Guard::new("keep");
        fs::write(guard.file(), "[web]\nport = 9409\n[other]\nname = \"x\"\n").unwrap();
        let store = guard.store();
        store.set(ConfigModule::Server, "web", &["host"], s("0.0.0.0")).unwrap();

        assert_eq!(
            store.get(ConfigModule::Server, "web", &["port"], s("d")).unwrap(),
            Value::Integer(9409)
        );
        assert_eq!(
            store.get(ConfigModule::Server, "other", &["name"], s("d")).unwrap(),
            s("x")
        );
        assert_eq!(
            store.get(ConfigModule::Server, "web", &["host"], s("d")).unwrap(),
            s("0.0.0.0")
        );
    }

    #[test]
    fn 中间路径不是表时拒绝写入且不改动文件() {
        let guard = Guard::new("conflict");
        fs::write(guard.file(), "[web]\nport = 9409\n").unwrap();
        let before = fs::read_to_string(guard.file()).unwrap();

        let err = guard
            .store()
            .set(ConfigModule::Server, "web", &["port", "deeper"], s("x"))
            .unwrap_err();
        assert!(matches!(err, ConfigError::InvalidStructure { .. }), "实际: {err}");
        assert_eq!(fs::read_to_string(guard.file()).unwrap(), before);
    }

    #[test]
    fn 非法_toml_读取报错而不是返回默认值() {
        let guard = Guard::new("badtoml");
        fs::write(guard.file(), "[web\nport = ").unwrap();
        let err = guard
            .store()
            .get(ConfigModule::Server, "web", &["port"], s("d"))
            .unwrap_err();
        assert!(matches!(err, ConfigError::Parse { .. }), "实际: {err}");
    }

    #[test]
    fn 空白段名或键名被拒绝() {
        let guard = Guard::new("blank");
        let store = guard.store();
        assert!(matches!(
            store.set(ConfigModule::Server, "  ", &["k"], s("v")),
            Err(ConfigError::InvalidName(_))
        ));
        assert!(matches!(
            store.set(ConfigModule::Server, "web", &[""], s("v")),
            Err(ConfigError::InvalidName(_))
        ));
        assert!(matches!(
            store.set(ConfigModule::Server, "web", &[], s("v")),
            Err(ConfigError::InvalidName(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn 无读取权限时报错而不是返回默认值() {
        let guard = Guard::new("noread");
        fs::write(guard.file(), "[web]\nport = 1\n").unwrap();
        set_mode(&guard.file(), 0o000);

        let err = guard
            .store()
            .get(ConfigModule::Server, "web", &["port"], s("d"))
            .unwrap_err();
        assert!(matches!(err, ConfigError::ReadPermissionDenied { .. }), "实际: {err}");
    }

    #[cfg(unix)]
    #[test]
    fn 只读文件拒绝写入() {
        let guard = Guard::new("readonly");
        fs::write(guard.file(), "[web]\nport = 1\n").unwrap();
        set_mode(&guard.file(), 0o444);

        let err = guard
            .store()
            .set(ConfigModule::Server, "web", &["port"], Value::Integer(2))
            .unwrap_err();
        assert!(matches!(err, ConfigError::WritePermissionDenied { .. }), "实际: {err}");
        // 原文件内容不应被改动。
        assert!(fs::read_to_string(guard.file()).unwrap().contains("port = 1"));
    }

    #[cfg(unix)]
    #[test]
    fn 目录不可写时新建文件报权限错误() {
        let guard = Guard::new("nodirwrite");
        set_mode(&guard.0, 0o555);

        let err = guard
            .store()
            .set(ConfigModule::Server, "web", &["port"], Value::Integer(2))
            .unwrap_err();
        assert!(matches!(err, ConfigError::WritePermissionDenied { .. }), "实际: {err}");
        assert!(!guard.file().exists());
    }

    #[cfg(unix)]
    #[test]
    fn 写入后保留原文件权限位() {
        use std::os::unix::fs::PermissionsExt;
        let guard = Guard::new("perm");
        fs::write(guard.file(), "[web]\nport = 1\n").unwrap();
        set_mode(&guard.file(), 0o600);

        guard
            .store()
            .set(ConfigModule::Server, "web", &["port"], Value::Integer(2))
            .unwrap();
        let mode = fs::metadata(guard.file()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
