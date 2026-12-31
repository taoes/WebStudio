//! 运行配置：从环境变量读取，缺省时使用安全默认值。
//!
//! - `WEBSTUDIO_ADDR`：监听地址，默认 `127.0.0.1:9409`（只监听本机，避免误暴露到外网）。
//! - `WEBSTUDIO_WEB_DIR`：前端构建产物目录。未设置时：启用 `embed-web` 特性编译的程序使用编译进二进制的前端，
//!   否则指向仓库内 `web/dist`。设置后始终从该目录读取。
//! - `WEBSTUDIO_CONFIG_DIR`：TOML 配置文件目录，默认为程序所在目录下的 `data/config`。
//! - `WEBSTUDIO_LOG_DIR`：运行日志目录（如动态域名的同步日志），默认为程序所在目录下的 `data/log`。
//! - `WEBSTUDIO_CORS_ORIGINS`：允许跨域访问 `/api` 的前端来源，逗号分隔；默认仅允许本机开发服务器
//!   `http://localhost:3003` 与 `http://127.0.0.1:3003`。生产环境前端与后端同源，无需设置。
//!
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
/// 允许跨域的前端来源环境变量名（逗号分隔的 Origin 列表）。
const ENV_CORS_ORIGINS: &str = "WEBSTUDIO_CORS_ORIGINS";
/// 缺省的允许跨域来源：Vite 开发服务器（端口 3003）的两种本机地址。
/// 只放行本机来源：认证依赖 Bearer 令牌，放宽来源并不会泄露凭据，但仍不对任意站点开放。
const DEFAULT_CORS_ORIGINS: &[&str] = &["http://localhost:3003", "http://127.0.0.1:3003"];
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
    /// 前端构建产物目录，用于托管 SPA 静态资源。仅在 `web_embedded` 为 false 时使用。
    pub web_dir: PathBuf,
    /// 是否使用编译进二进制的前端资源。仅当启用 `embed-web` 特性且未设置 `WEBSTUDIO_WEB_DIR` 时为 true；
    /// 显式指定目录时始终从磁盘读取，便于替换前端而无需重新编译。
    pub web_embedded: bool,
    /// TOML 配置文件所在目录，由 `config::ConfigStore` 读写。
    pub config_dir: PathBuf,
    /// 运行日志目录，同步日志等按模块分子目录保存。
    pub log_dir: PathBuf,
    /// 旧版本配置目录，仅在使用默认配置目录时存在，启动时用于迁移；显式指定配置目录时为 None。
    pub legacy_config_dir: Option<PathBuf>,
    /// 允许跨域访问 `/api` 的前端来源（完整 Origin，如 `http://localhost:3003`）。
    /// 来自 `WEBSTUDIO_CORS_ORIGINS`；未设置、空白或只含空项时使用 [`DEFAULT_CORS_ORIGINS`]，因此列表不会为空。
    pub cors_origins: Vec<String>,
}

impl Config {
    /// 从进程环境变量加载配置。
    ///
    /// 空白值视为未设置，回退到默认值；地址格式错误时直接失败，不静默回退。
    pub fn from_env() -> Result<Self> {
        let mut cfg = Self::from_values(
            std::env::var(ENV_ADDR).ok().as_deref(),
            std::env::var(ENV_WEB_DIR).ok().as_deref(),
            std::env::var(ENV_CONFIG_DIR).ok().as_deref(),
            std::env::var(ENV_LOG_DIR).ok().as_deref(),
        )?;
        // 跨域来源单独解析：不影响 from_values 的签名，便于已有测试保持不变。
        cfg.cors_origins = parse_cors_origins(std::env::var(ENV_CORS_ORIGINS).ok().as_deref());
        Ok(cfg)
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
        // 先判断是否显式指定了目录：未指定且编译时启用了 embed-web，则使用内嵌资源。
        let web_embedded = cfg!(feature = "embed-web") && non_blank(web_dir).is_none();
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
            web_embedded,
            config_dir,
            log_dir,
            legacy_config_dir,
            cors_origins: parse_cors_origins(None),
        })
    }
}

/// 去掉首尾空白后若为空则返回 None，用于把空白环境变量视为未设置。
fn non_blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

/// 解析 `WEBSTUDIO_CORS_ORIGINS`：按逗号切分，去掉首尾空白与空元素，并去重（保持原有顺序）。
///
/// 未设置或全部为空白时返回缺省的本机开发来源，这样直接执行 `npm run dev` 即可访问后端。
/// 当前不提供关闭跨域的环境变量：生产环境前端与后端同源，本来就不需要跨域。
fn parse_cors_origins(value: Option<&str>) -> Vec<String> {
    let parsed: Vec<String> = match non_blank(value) {
        Some(text) => text
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .fold(Vec::new(), |mut acc, item| {
                // 去重但保留第一次出现的顺序，避免重复项导致响应头重复。
                if !acc.contains(&item) {
                    acc.push(item);
                }
                acc
            }),
        None => Vec::new(),
    };
    if parsed.is_empty() {
        DEFAULT_CORS_ORIGINS.iter().map(|origin| origin.to_string()).collect()
    } else {
        parsed
    }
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

    #[test]
    fn 未设置跨域来源时使用本机开发地址() {
        let origins = parse_cors_origins(None);
        assert_eq!(origins, vec!["http://localhost:3003".to_string(), "http://127.0.0.1:3003".to_string()]);
        // 全部为空白等同于未设置。
        assert_eq!(parse_cors_origins(Some("  , ,  ")), origins);
    }

    #[test]
    fn 跨域来源按逗号切分并去重() {
        let origins = parse_cors_origins(Some(" https://a.example.com , https://b.example.com,https://a.example.com,, "));
        assert_eq!(origins, vec!["https://a.example.com".to_string(), "https://b.example.com".to_string()]);
    }

    #[test]
    fn 从环境变量读取的跨域来源可覆盖默认值() {
        let mut cfg = Config::from_values(None, None, None, None).unwrap();
        cfg.cors_origins = parse_cors_origins(Some("https://nas.example.com:9409"));
        assert_eq!(cfg.cors_origins, vec!["https://nas.example.com:9409".to_string()]);
    }
}
