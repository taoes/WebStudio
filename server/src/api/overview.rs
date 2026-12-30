//! `GET /api/overview`：总览页数据。
//!
//! 同时返回两部分：
//! - 模块计数：各功能模块的配置数量、启用数量与运行数量，由本层汇总（模块之间互不依赖）；
//! - 系统监控：最新样本、`since` 之后的增量样本与进程信息，来自 [`crate::sysmon`]。

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use super::{ApiError, AppState, RET_OK, require_login};
use crate::ddns::DdnsManager;
use crate::portforward::{PortForwardManager, RunStatus};
use crate::sysmon::monitor::SAMPLE_INTERVAL;
use crate::sysmon::{ProcessInfo, Sample};

/// 单个功能模块的计数。尚未实现的模块不会出现在列表中，由前端标注“未开发”。
#[derive(Debug, Serialize)]
pub struct ModuleCount {
    /// 模块标识，与前端的模块表对应。
    pub key: &'static str,
    /// 模块显示名称。
    pub name: &'static str,
    /// 配置总数。
    pub total: usize,
    /// 已启用的配置数。
    pub enabled: usize,
    /// 实际运行中的数量（端口转发为正在监听的规则，动态域名为定时循环在运行的任务）。
    pub running: usize,
}

/// 查询参数。
#[derive(Debug, Deserialize)]
pub struct OverviewQuery {
    /// 上一次拿到的最大样本序号；只返回序号更大的样本，省流量。缺省时返回全部历史。
    pub since: Option<u64>,
}

/// 总览接口的响应体。
#[derive(Debug, Serialize)]
pub struct OverviewResponse {
    /// 业务返回码，成功为 0。
    pub ret: i32,
    /// 各模块计数。
    pub modules: Vec<ModuleCount>,
    /// 最新样本，尚未采样时为 None。
    pub latest: Option<Sample>,
    /// 增量样本，按时间从旧到新。
    pub samples: Vec<Sample>,
    /// 进程信息。
    pub process: ProcessInfo,
    /// 前端应当使用的刷新间隔，毫秒。
    pub interval_ms: u64,
    /// 服务端当前时间，Unix 毫秒，用于前端显示查询时间。
    pub server_time_ms: i64,
}

/// `GET /api/overview`：需要登录。
pub async fn get_overview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OverviewQuery>,
) -> Result<Json<OverviewResponse>, ApiError> {
    require_login(&state, &headers).await?;
    let snapshot = state.sysmon.snapshot(query.since);
    let modules = module_counts(state.portforward.clone(), state.ddns.clone()).await?;
    Ok(Json(OverviewResponse {
        ret: RET_OK,
        modules,
        latest: snapshot.latest,
        samples: snapshot.samples,
        process: snapshot.process,
        interval_ms: SAMPLE_INTERVAL.as_millis() as u64,
        server_time_ms: crate::sysmon::history::unix_millis_now(),
    }))
}

/// 汇总各模块计数。管理器内部使用互斥锁，因此放到阻塞线程中执行。
async fn module_counts(
    portforward: Arc<PortForwardManager>,
    ddns: Arc<DdnsManager>,
) -> Result<Vec<ModuleCount>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let rules = portforward.list();
        let tasks = ddns.list();
        vec![
            ModuleCount {
                key: "portforward",
                name: "端口转发",
                total: rules.len(),
                enabled: rules.iter().filter(|rule| rule.record.spec.enabled).count(),
                running: rules
                    .iter()
                    .filter(|rule| matches!(rule.status, RunStatus::Running))
                    .count(),
            },
            ModuleCount {
                key: "ddns",
                name: "动态域名",
                total: tasks.len(),
                enabled: tasks.iter().filter(|task| task.record.spec.enabled).count(),
                running: tasks.iter().filter(|task| task.running).count(),
            },
        ]
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "总览模块计数异常退出");
        ApiError::internal()
    })
}
