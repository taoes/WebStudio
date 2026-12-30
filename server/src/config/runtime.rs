//! 运行配置：从环境变量读取，缺省时使用安全默认值。
//!
//! - `WEBSTUDIO_ADDR`：监听地址，默认 `127.0.0.1:9409`（只监听本机，避免误暴露到外网）。
//! - `WEBSTUDIO_WEB_DIR`：前端构建产物目录，默认指向仓库内 `web/dist`。
//! - `WEBSTUDIO_CONFIG_DIR`：TOML 配置文件目录，默认为程序所在目录下的 `data/config`。
//! - `WEBSTUDIO_LOG_DIR`：运行日志目录（如动态域名的同步日志），默认为程序所在目录下的 `data/log`。
//!
//! 旧版本的默认配置目录是 `config/webstudio`。使用默认配置目录时，若新目录尚无配置而旧目录存在，
//! 启动时会把旧配置复制过来（见 [`Config::legacy_config_dir`]），避免账号与规则被重置。

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};

/// 监听地址环境变量名。
const ENV_ADDR: &str = "WEBSTUDIO_ADDR";
/// 前端静态资源目录环境变量名。
const ENV_WEB_DIR: &str = "WEBSTUDIO_WEB_DIR";
/// TOML 配置目录环境变量名。
const ENV_CONFIG_DIR: &str = "WEBSTUDIO_CONFIG_DIR";
/// 运行日志目录环境变量名。
const ENV_LOG_DIR: &str = "WEBSTUDIO_LOG_DIR";
/// 缺省监听地址：仅本机回环，默认不对外暴露。
const DEFAULT_ADDR: &str = "127.0.0.1:9409";
/// 缺省前端目录：编译期由 CARGO_MANIFEST_DIR 推导，即 `<仓库>/web/dist`。
const DEFAULT_WEB_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/dist");

/// 缺省数据根目录：程序所在目录下的 `data`，其下分 `config`（配置）与 `log`（日志）两个子目录。
///
/// 放在程序目录而不是工作目录，保证无论从哪里启动，读写的都是同一份数据。
fn default_data_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("无法获取程序所在路径")?;
    let dir = exe.parent().context("程序路径没有父目录")?;
    Ok(dir.join("data"))
}

/// 缺省配置目录：`./data/config/`（相对程序所在目录）。
fn default_config_dir() -> Result<PathBuf> {
    Ok(default_data_dir()?.join("config"))
}

/// 缺省日志目录：`./data/log/`（相对程序所在目录）。
fn default_log_dir() -> Result<PathBuf> {
    Ok(default_data_dir()?.join("log"))
}

/// 旧版本的缺省配置目录：`./config/webstudio/`，仅用于迁移。
fn legacy_config_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("无法获取程序所在路径")?;
    let dir = exe.parent().context("程序路径没有父目录")?;
    Ok(dir.join("config").join("webstudio"))
}

/// 服务运行所需的配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// 服务监听地址。
    pub addr: SocketAddr,
    /// 前端构建产物目录，用于托管 SPA 静态资源。
    pub web_dir: PathBuf,
    /// TOML 配置文件所在目录，由 `config::ConfigStore` 读写。
    pub config_dir: PathBuf,
    /// 运行日志目录，同步日志等按模块分子目录保存。
    pub log_dir: PathBuf,
    /// 旧版本配置目录，仅在使用默认配置目录时存在，启动时用于迁移；显式指定配置目录时为 None。
    pub legacy_config_dir: Option<PathBuf>,
}

impl Config {
    /// 从进程环境变量加载配置。
    ///
    /// 空白值视为未设置，回退到默认值；地址格式错误时直接失败，不静默回退。
    pub fn from_env() -> Result<Self> {
        Self::from_values(
            std::env::var(ENV_ADDR).ok().as_deref(),
            std::env::var(ENV_WEB_DIR).ok().as_deref(),
            std::env::var(ENV_CONFIG_DIR).ok().as_deref(),
            std::env::var(ENV_LOG_DIR).ok().as_deref(),
        )
    }

    /// 根据给定的原始值构造配置，便于单元测试（不依赖进程环境）。
    fn from_values(
        addr: Option<&str>,
        web_dir: Option<&str>,
        config_dir: Option<&str>,
        log_dir: Option<&str>,
    ) -> Result<Self> {
        let addr_text = non_blank(addr).unwrap_or(DEFAULT_ADDR);
        let addr = addr_text
            .parse::<SocketAddr>()
            .with_context(|| format!("{ENV_ADDR} 不是合法的监听地址: {addr_text}"))?;
        let web_dir = non_blank(web_dir)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_WEB_DIR));
        let (config_dir, legacy_config_dir) = match non_blank(config_dir) {
            Some(dir) => (PathBuf::from(dir), None),
            None => (default_config_dir()?, Some(legacy_config_dir()?)),
        };
        let log_dir = match non_blank(log_dir) {
            Some(dir) => PathBuf::from(dir),
            None => default_log_dir()?,
        };
        Ok(Self {
            addr,
            web_dir,
            config_dir,
            log_dir,
            legacy_config_dir,
        })
    }
}

/// 去掉首尾空白后若为空则返回 None，用于把空白环境变量视为未设置。
fn non_blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 未设置时使用默认值() {
        let cfg = Config::from_values(None, None, None, None).expect("默认配置应当有效");
        assert_eq!(cfg.addr, "127.0.0.1:9409".parse::<SocketAddr>().unwrap());
        assert_eq!(cfg.web_dir, PathBuf::from(DEFAULT_WEB_DIR));
        assert_eq!(cfg.config_dir, default_config_dir().unwrap());
        assert!(cfg.config_dir.ends_with("data/config"));
        assert!(cfg.log_dir.ends_with("data/log"));
        assert_eq!(cfg.legacy_config_dir, Some(legacy_config_dir().unwrap()));
    }

    #[test]
    fn 空白值视为未设置() {
        let cfg = Config::from_values(Some("   "), Some(""), Some("  "), Some(" ")).expect("空白应回退默认值");
        assert_eq!(cfg.addr, "127.0.0.1:9409".parse::<SocketAddr>().unwrap());
        assert_eq!(cfg.web_dir, PathBuf::from(DEFAULT_WEB_DIR));
        assert_eq!(cfg.config_dir, default_config_dir().unwrap());
        assert_eq!(cfg.log_dir, default_log_dir().unwrap());
    }

    #[test]
    fn 合法地址与目录被采用() {
        let cfg = Config::from_values(Some("0.0.0.0:9000"), Some("/srv/web"), Some("/etc/ws"), Some("/var/ws/log")).unwrap();
        assert_eq!(cfg.addr, "0.0.0.0:9000".parse::<SocketAddr>().unwrap());
        assert_eq!(cfg.web_dir, PathBuf::from("/srv/web"));
        assert_eq!(cfg.config_dir, PathBuf::from("/etc/ws"));
        assert_eq!(cfg.log_dir, PathBuf::from("/var/ws/log"));
    }

    #[test]
    fn 显式指定配置目录时不做旧目录迁移() {
        let cfg = Config::from_values(None, None, Some("/etc/ws"), None).unwrap();
        assert_eq!(cfg.legacy_config_dir, None);
    }

    #[test]
    fn 非法地址直接报错() {
        let err = Config::from_values(Some("not-an-addr"), None, None, None).unwrap_err();
        assert!(err.to_string().contains("WEBSTUDIO_ADDR"));
    }
}
