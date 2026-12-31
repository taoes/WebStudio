//! WebStudio 后端入口：启动 Axum 服务，同时托管前端构建产物与 `/api` 接口。

mod api;
mod app;
mod auth;
// 动态域名模块：部分导出类型与接口目前只在测试或前端调用中使用，因此允许未使用的代码。
#[allow(dead_code, unused_imports)]
mod ddns;
mod fileservice;
// SSL 证书管理：导入、自签与 ACME 自动申请续期。
mod ssl;
// IP 访问管理：白名单与黑名单模式限制可访问本服务的来源地址。
mod ipaccess;
// 网络唤醒：保存设备的网卡 MAC，向局域网广播魔术包唤醒主机。
mod wol;
// Web 服务（反向代理）：按端口与 Host 把 HTTP 请求转发到后端，参考 lucky 的反向代理。
mod webservice;
// Web 终端：在浏览器里打开本机 shell、SSH 或 Telnet 终端，参考 lucky 的 Web 终端。
mod web_assets;
mod webterminal;
// 配置模块是服务内部复用的 Rust 底层 API。其中部分接口（如整段读取、部分错误变体）
// 目前没有调用方，因此允许未使用的代码；全部接入后移除该属性。
#[allow(dead_code, unused_imports)]
mod config;
// 端口转发模块：部分导出类型与错误变体目前只在测试或后续功能中使用，因此允许未使用的代码。
#[allow(dead_code, unused_imports)]
mod portforward;
// 通用网络能力（IP 获取、HTTP 客户端）与通用 Webhook，与业务模块解耦。
#[allow(dead_code, unused_imports)]
mod netutil;
#[allow(dead_code, unused_imports)]
mod webhook;
// 系统监控：后台采样 CPU、内存、网速与进程信息，供总览页使用。
mod sysmon;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use crate::api::AppState;
use crate::auth::AuthService;
use crate::config::{Config, ConfigStore};
use crate::ddns::DdnsManager;
use crate::fileservice::FileServiceManager;
use crate::ipaccess::IpAccessManager;
use crate::portforward::PortForwardManager;
use crate::ssl::SslManager;

/// 默认日志级别；可通过 `RUST_LOG` 覆盖，例如 `RUST_LOG=debug`。
const DEFAULT_LOG_FILTER: &str = "webstudio_server=info,tower_http=info";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| DEFAULT_LOG_FILTER.into()))
        .init();

    let config = Config::from_env()?;
    tracing::info!(
        config_dir = %config.config_dir.display(),
        log_dir = %config.log_dir.display(),
        cors_origins = ?config.cors_origins,
        "运行目录已确定"
    );

    // 前端产物缺失不致命：接口仍可用，但页面会 404，因此只给出警告。
    // 内嵌资源缺失说明发布包不完整，提示重新打包；磁盘目录缺失则提示先构建前端。
    if config.web_embedded {
        if !web_assets::has_index() {
            tracing::warn!("内嵌的前端资源缺少 index.html，页面将不可用，请使用 build/ 下的脚本重新打包");
        }
    } else if !config.web_dir.join("index.html").is_file() {
        tracing::warn!(
            dir = %config.web_dir.display(),
            "未找到前端产物 index.html，请先在 web/ 下执行 npm run build"
        );
    }

    // 旧版本默认配置目录（config/webstudio）中已有配置、而新目录尚未初始化时，复制过来，避免账号与规则被重置。
    if let Some(legacy) = &config.legacy_config_dir {
        let copied = config::migrate_legacy(legacy, &config.config_dir)
            .with_context(|| format!("迁移旧配置失败: {}", legacy.display()))?;
        if !copied.is_empty() {
            tracing::warn!(from = %legacy.display(), to = %config.config_dir.display(), files = ?copied, "已从旧配置目录迁移配置文件");
        }
    }
    // 授权服务：首次启动在配置目录下创建 auth.toml（默认账号 admin / admin，密码仅保存哈希）。
    let auth = AuthService::new(ConfigStore::new(&config.config_dir));
    let created = auth
        .ensure_initialized()
        .with_context(|| format!("初始化授权配置失败: {}", config.config_dir.display()))?;
    if created {
        tracing::warn!(
            dir = %config.config_dir.display(),
            "首次启动：已创建默认账号 admin / admin，请尽快修改默认密码"
        );
    } else {
        tracing::info!(dir = %config.config_dir.display(), "授权配置已加载");
    }
    // 端口转发：加载 portforward.toml，并按配置启动已启用的规则。
    // 单条规则启动失败只体现在它自己的状态里，不阻止服务启动。
    let portforward = Arc::new(
        PortForwardManager::load(ConfigStore::new(&config.config_dir), config.log_dir.clone())
            .with_context(|| format!("加载端口转发配置失败: {}", config.config_dir.display()))?,
    );
    portforward.start_enabled();
    // 累计流量定时写盘，避免异常退出时丢失全部统计。
    spawn_stats_flusher(portforward.clone());
    // 动态域名：加载 ddns.toml，并启动已启用任务的定时循环。
    let ddns = DdnsManager::load(ConfigStore::new(&config.config_dir), config.log_dir.clone())
        .with_context(|| format!("加载动态域名配置失败: {}", config.config_dir.display()))?;
    ddns.start_enabled();
    // 文件服务：加载 fileservice.toml，若 WebDAV 已启用则开始监听（默认关闭）。
    let fileservice = Arc::new(
        FileServiceManager::load(ConfigStore::new(&config.config_dir))
            .with_context(|| format!("加载文件服务配置失败: {}", config.config_dir.display()))?,
    );
    fileservice.clone().start_enabled().await;
    // SSL 证书：加载 ssl.toml，并启动每小时一次的自动续期检查。
    let ssl = Arc::new(
        SslManager::load(ConfigStore::new(&config.config_dir))
            .with_context(|| format!("加载证书配置失败: {}", config.config_dir.display()))?,
    );
    ssl.clone().spawn_renew_loop();
    // IP 访问管理：加载 ipaccess.toml，访问限制由中间件在每个请求上执行。
    let ipaccess = Arc::new(
        IpAccessManager::load(ConfigStore::new(&config.config_dir))
            .with_context(|| format!("加载 IP 访问配置失败: {}", config.config_dir.display()))?,
    );
    // 网络唤醒：加载 wol.toml 中的设备列表。
    let wol = Arc::new(
        wol::WolManager::load(ConfigStore::new(&config.config_dir))
            .with_context(|| format!("加载网络唤醒配置失败: {}", config.config_dir.display()))?,
    );
    // Web 服务：加载 webservice.toml，并按配置启动已启用规则的监听。单条失败只体现在该规则状态中。
    let webservice = Arc::new(
        webservice::WebServiceManager::load(ConfigStore::new(&config.config_dir))
            .with_context(|| format!("加载 Web 服务配置失败: {}", config.config_dir.display()))?,
    );
    webservice.start_enabled();
    // Web 终端：加载 webterminal.toml 中的连接列表。会话在有客户端连接时才创建。
    let webterminal = Arc::new(
        webterminal::WebTerminalManager::load(ConfigStore::new(&config.config_dir))
            .with_context(|| format!("加载 Web 终端配置失败: {}", config.config_dir.display()))?,
    );
    // 系统监控：启动后台采样循环，每 2 秒采集一次。
    let sysmon = Arc::new(sysmon::SysMonitor::new());
    sysmon::SysMonitor::spawn(sysmon.clone());

    let state = AppState {
        auth: Arc::new(auth),
        portforward: portforward.clone(),
        ddns: Arc::new(ddns),
        fileservice,
        sysmon,
        ssl,
        ipaccess,
        wol,
        webservice,
        webterminal,
    };

    // 前端来源：内嵌资源或磁盘目录，见 web_assets::select。
    let web = web_assets::select(config.web_embedded, &config.web_dir);
    let app = app::build_router(web, state, &config.cors_origins);
    let listener = TcpListener::bind(config.addr)
        .await
        .with_context(|| format!("绑定监听地址失败: {}", config.addr))?;

    // 内嵌前端时 web_dir 没有意义，日志中只说明来源。
    if config.web_embedded {
        tracing::info!(addr = %config.addr, web = "embedded", "WebStudio 后端已启动");
    } else {
        tracing::info!(addr = %config.addr, web_dir = %config.web_dir.display(), "WebStudio 后端已启动");
    }
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP 服务异常退出")?;
    // 正常关闭时把最后的累计流量写盘，丢失的最多是最近一次写盘之后的未写入部分。
    portforward.flush_stats();
    tracing::info!("WebStudio 后端已停止");
    Ok(())
}

/// 端口转发累计流量的定时写盘间隔。
const STATS_FLUSH_INTERVAL: Duration = Duration::from_secs(10);

/// 启动后台任务，按固定间隔把端口转发的累计流量写入磁盘。
fn spawn_stats_flusher(manager: Arc<PortForwardManager>) {
    tracing::info!(interval = ?STATS_FLUSH_INTERVAL, "端口转发统计定时写盘已启动");
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(STATS_FLUSH_INTERVAL);
        loop {
            ticker.tick().await;
            manager.flush_stats();
        }
    });
}

/// 等待 Ctrl+C 或 SIGTERM，用于优雅关闭。
async fn shutdown_signal() {
    let ctrl_c = async {
        // 安装信号处理失败时无法优雅关闭，直接让该分支永久挂起，由其他分支决定退出。
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
