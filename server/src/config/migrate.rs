//! 旧配置目录迁移。
//!
//! 旧版本的默认配置目录是 `config/webstudio`，新版本改为 `data/config`。
//! 迁移只在“新目录还没有 `auth.toml`（视为全新安装）”时发生：把旧目录中存在的配置文件复制到新目录。
//! 只复制新目录中不存在的文件，不覆盖任何已有内容；旧目录原样保留，不做删除或移动。

use std::path::Path;

use anyhow::{Context, Result};

use super::ConfigModule;

/// 需要迁移的配置模块，按顺序检查。
const MIGRATED: [ConfigModule; 4] = [
    ConfigModule::Server,
    ConfigModule::Auth,
    ConfigModule::PortForward,
    ConfigModule::Ddns,
];

/// 若新配置目录尚未初始化，则把旧目录中的配置文件复制过去，返回实际复制的文件名。
///
/// 判断“已初始化”的依据是新目录中是否存在 `auth.toml`：服务首次启动时一定会创建它，
/// 因此迁移必须在授权服务初始化之前执行。
pub fn migrate_legacy(legacy: &Path, target: &Path) -> Result<Vec<&'static str>> {
    if !legacy.is_dir() || target.join(ConfigModule::Auth.file_name()).exists() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(target).with_context(|| format!("创建配置目录失败: {}", target.display()))?;
    let mut copied = Vec::new();
    for module in MIGRATED {
        let name = module.file_name();
        let from = legacy.join(name);
        let to = target.join(name);
        if from.is_file() && !to.exists() {
            std::fs::copy(&from, &to)
                .with_context(|| format!("迁移配置文件失败: {} -> {}", from.display(), to.display()))?;
            copied.push(name);
        }
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试用临时目录，结束时删除。
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("webstudio-migrate-{tag}-{}", std::process::id()));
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
    fn 新目录为空时复制旧配置() {
        let root = TempDir::new("copy");
        let legacy = root.0.join("legacy");
        let target = root.0.join("target");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("auth.toml"), "secret = 1").unwrap();
        std::fs::write(legacy.join("ddns.toml"), "x = 1").unwrap();

        let copied = migrate_legacy(&legacy, &target).expect("迁移");
        assert_eq!(copied, vec!["auth.toml", "ddns.toml"]);
        assert_eq!(std::fs::read_to_string(target.join("auth.toml")).unwrap(), "secret = 1");
        assert!(legacy.join("auth.toml").exists(), "旧文件应保留");
    }

    #[test]
    fn 新目录已有授权配置时不迁移() {
        let root = TempDir::new("skip");
        let legacy = root.0.join("legacy");
        let target = root.0.join("target");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(legacy.join("auth.toml"), "old").unwrap();
        std::fs::write(target.join("auth.toml"), "new").unwrap();

        assert!(migrate_legacy(&legacy, &target).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(target.join("auth.toml")).unwrap(), "new");
    }

    #[test]
    fn 旧目录不存在时什么都不做() {
        let root = TempDir::new("none");
        let target = root.0.join("target");
        assert!(migrate_legacy(&root.0.join("missing"), &target).unwrap().is_empty());
        assert!(!target.exists());
    }
}
