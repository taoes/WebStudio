//! WebStudio 后端入口：启动 Axum 服务，同时托管前端构建产物与 `/api` 接口。

mod api;
mod app;
mod auth;
// 配置模块是服务内部复用的 Rust 底层 API。其中部分接口（如整段读取、部分错误变体）
// 目前没有调用方，因此允许未使用的代码；全部接入后移除该属性。
#[allow(dead_code, unused_imports)]
mod config;
// 端口转发模块：部分导出类型与错误变体目前只在测试或后续功能中使用，因此允许未使用的代码。
#[allow(dead_code, unused_imports)]
mod portforward;

use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use crate::api::AppState;
use crate::auth::AuthService;
use crate::config::{Config, ConfigStore};
use crate::portforward::PortForwardManager;

/// 默认日志级别；可通过 `RUST_LOG` 覆盖，例如 `RUST_LOG=debug`。
const DEFAULT_LOG_FILTER: &str = "webstudio_server=info,tower_http=info";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| DEFAULT_LOG_FILTER.into()))
        .init();

    let config = Config::from_env()?;

    // 前端产物缺失不致命：接口仍可用，但页面会 404，因此只给出警告。
    if !config.web_dir.join("index.html").is_file() {
        tracing::warn!(
            dir = %config.web_dir.display(),
            "未找到前端产物 index.html，请先在 web/ 下执行 npm run build"
        );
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
    }
    // 端口转发：加载 portforward.toml，并按配置启动已启用的规则。
    // 单条规则启动失败只体现在它自己的状态里，不阻止服务启动。
    let portforward = PortForwardManager::load(ConfigStore::new(&config.config_dir))
        .with_context(|| format!("加载端口转发配置失败: {}", config.config_dir.display()))?;
    portforward.start_enabled();

    let state = AppState {
        auth: Arc::new(auth),
        portforward: Arc::new(portforward),
    };

    let app = app::build_router(&config.web_dir, state);
    let listener = TcpListener::bind(config.addr)
        .await
        .with_context(|| format!("绑定监听地址失败: {}", config.addr))?;

    tracing::info!(addr = %config.addr, web_dir = %config.web_dir.display(), "WebStudio 后端已启动");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP 服务异常退出")?;
    tracing::info!("WebStudio 后端已停止");
    Ok(())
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
