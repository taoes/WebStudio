//! 单次执行：获取 IP → 生成计划 → 调用服务商更新 → 触发 Webhook → 产出新的运行状态。
//!
//! 本模块是 DDNS 的“执行器”，不关心调度频率（由 `manager` 决定何时调用），
//! 也不直接读写配置文件。输入是配置快照与上一轮状态，输出是新的状态。

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::Utc;

use super::model::{DomainTarget, IpMode, IpSetting, TaskSpec, VAR_IPV4, VAR_IPV6};
use super::provider::{Credentials, Provider, UpsertOutcome, UpsertRequest};
use super::status::{RecordState, RecordStatus, TaskStatus, WebhookState};
use super::sync::{Action, PlanInput, Planned, plan};
use crate::netutil::IpFamily;
use crate::netutil::http;
use crate::netutil::ip::{IpSource, fetch_ip};
use crate::webhook::{self, WebhookRequest};

/// 单次外部请求（查询 IP、调用服务商、Webhook）的超时时间。
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// 执行选项，来自全局设置等运行环境，与任务配置分开传入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    /// 全局 Webhook 开关；为关闭时任何任务都不发送 Webhook。
    pub webhook_global: bool,
    /// 只同步指定域名（手动执行单个域名）。为 None 时同步全部已开启的域名。
    pub only: Option<DomainTarget>,
}

/// 一轮执行的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutcome {
    /// 新的运行状态，写回任务。
    pub status: TaskStatus,
    /// 本轮真正调用了服务商接口的域名结果（含失败），供同步日志使用；未变化的域名不在其中。
    pub changed: Vec<RecordStatus>,
}

/// 执行一轮同步，返回新的运行状态与本轮变更。
///
/// - `previous`：上一轮状态，用于判断变化与保留未触发的 Webhook 结果。
/// - `force_due`：是否到达强制同步周期，由调用方根据上次同步时间计算。
///
/// 任何单项失败（IP 获取、服务商接口、Webhook）都只记录到状态中，不会中断整轮执行。
pub async fn run_once(spec: &TaskSpec, previous: &TaskStatus, force_due: bool, options: &RunOptions) -> RunOutcome {
    let now = Utc::now().timestamp();
    let mut errors: Vec<String> = Vec::new();
    let mut changed: Vec<RecordStatus> = Vec::new();
    let (need_v4, need_v6) = spec.required_families();

    let mut variables: BTreeMap<String, String> = BTreeMap::new();
    let mut ipv4 = String::new();
    let mut ipv6 = String::new();
    if need_v4 {
        match fetch_ip(IpFamily::V4, &ip_source(&spec.ipv4), REQUEST_TIMEOUT).await {
            Ok(ip) => {
                ipv4 = ip.to_string();
                variables.insert(VAR_IPV4.to_string(), ipv4.clone());
            }
            Err(err) => errors.push(format!("IPv4: {err}")),
        }
    }
    if need_v6 {
        match fetch_ip(IpFamily::V6, &ip_source(&spec.ipv6), REQUEST_TIMEOUT).await {
            Ok(ip) => {
                ipv6 = ip.to_string();
                variables.insert(VAR_IPV6.to_string(), ipv6.clone());
            }
            Err(err) => errors.push(format!("IPv6: {err}")),
        }
    }

    let planned = plan(&PlanInput {
        spec,
        variables: &variables,
        previous,
        force_due,
        only: options.only.as_ref(),
    });

    let mut next = TaskStatus {
        ipv4,
        ipv6,
        last_sync_time: previous.last_sync_time,
        last_work_time: now,
        last_error: String::new(),
        // 全量执行时未出现在计划中的域名（已删除或已关闭）不再保留状态；
        // 单域名执行只更新目标域名，其余域名的状态原样保留。
        records: if options.only.is_some() {
            previous.records.clone()
        } else {
            Vec::new()
        },
        webhook_state: previous.webhook_state,
        webhook_message: previous.webhook_message.clone(),
    };

    let provider = build_provider(spec);
    // 本轮调用过服务商的域名（含检查结果为"已一致"的），用于刷新强制同步计时。
    let mut attempted: Vec<(String, super::model::RecordType, u32)> = Vec::new();
    // 本轮真正写入或写入失败的域名，用于触发 Webhook。仅检查到一致时不计入，
    // 否则强制同步周期到了但 IP 未变，也会发出一次没有实际变化的 Webhook。
    let mut written: Vec<(String, super::model::RecordType, u32)> = Vec::new();
    for item in &planned {
        match &item.action {
            Action::Keep => {
                if let Some(known) = previous.record(&item.fqdn, item.record_type) {
                    next.put_record(known.clone());
                }
            }
            Action::Paused(reason) => next.put_record(RecordStatus {
                fqdn: item.fqdn.clone(),
                record_type: item.record_type,
                value: String::new(),
                state: RecordState::Paused,
                message: reason.clone(),
                updated_at: now,
            }),
            Action::Update => {
                attempted.push((item.fqdn.clone(), item.record_type, item.ttl));
                let status = update_one(provider.as_ref(), spec, item, now).await;
                if status.state == RecordState::Failed {
                    errors.push(format!("{}: {}", item.fqdn, status.message));
                }
                // 服务商检查后发现远端已与目标值一致：这只是一次检查，不算推送，
                // 不计入变更（因此不写日志），也不触发 Webhook。
                if status.state != RecordState::Unchanged {
                    written.push((item.fqdn.clone(), item.record_type, item.ttl));
                    changed.push(status.clone());
                }
                next.put_record(status);
            }
        }
    }

    if !attempted.is_empty() {
        next.last_sync_time = now;
    }
    next.last_error = errors.join("；");

    next.webhook_state = previous.webhook_state;
    next.webhook_message = previous.webhook_message.clone();
    if !options.webhook_global || !spec.webhook.enabled {
        next.webhook_state = WebhookState::None;
        next.webhook_message = String::new();
    } else if !written.is_empty() {
        let (state, message) = run_webhook(spec, &variables, &written, now).await;
        next.webhook_state = state;
        next.webhook_message = message;
    }

    if spec.debug {
        tracing::info!(
            task = %spec.name,
            ipv4 = %next.ipv4,
            ipv6 = %next.ipv6,
            attempted = attempted.len(),
            "动态域名执行完成"
        );
    } else {
        tracing::debug!(task = %spec.name, attempted = attempted.len(), "动态域名执行完成");
    }
    RunOutcome { status: next, changed }
}

/// 把 IP 设置转换为通用模块的来源描述。
fn ip_source(setting: &IpSetting) -> IpSource {
    match setting.mode {
        IpMode::Nic => IpSource::Nic {
            name: setting.nic.trim().to_string(),
            selector: setting.selector.clone(),
        },
        IpMode::Url => IpSource::Url {
            urls: setting.urls.clone(),
        },
    }
}

/// 构造服务商客户端。HTTP 客户端创建失败（如代理地址错误）时返回 `None`，
/// 调用方会把所有需要更新的域名标记为失败，并保留原因。
fn build_provider(spec: &TaskSpec) -> Result<Provider, String> {
    let http = http::client(REQUEST_TIMEOUT, spec.api_network.family(), &spec.api_proxy)
        .map_err(|err| err.to_string())?;
    // Cloudflare 只使用令牌，AccessKey ID 对它没有意义，这里统一传空串，由服务商实现忽略。
    let credentials = Credentials {
        access_key_id: if spec.provider.needs_access_key_id() {
            spec.access_key_id.trim().to_string()
        } else {
            String::new()
        },
        access_key_secret: spec.access_key_secret.trim().to_string(),
    };
    Ok(Provider::new(spec.provider, credentials, http))
}

/// 更新单个域名，返回它的新状态。`provider` 为错误时直接标记失败。
async fn update_one(
    provider: Result<&Provider, &String>,
    spec: &TaskSpec,
    item: &Planned,
    now: i64,
) -> RecordStatus {
    let provider = match provider {
        Ok(provider) => provider,
        Err(reason) => return failed(item, now, reason.clone()),
    };
    let request = UpsertRequest {
        zone: spec.zone.trim().to_ascii_lowercase(),
        fqdn: item.fqdn.clone(),
        rr: item.rr.clone(),
        record_type: item.record_type,
        value: item.value.clone(),
        ttl: item.ttl,
        line: item.line.clone(),
    };
    match provider.upsert(&request).await {
        Ok(UpsertOutcome::Created) => done(item, now, RecordState::Synced, "已新增记录"),
        Ok(UpsertOutcome::Updated) => done(item, now, RecordState::Synced, "已更新记录"),
        Ok(UpsertOutcome::Unchanged) => done(item, now, RecordState::Unchanged, "与公网 IP 一致"),
        Err(err) => failed(item, now, err.to_string()),
    }
}

/// 构造成功或无需更新的状态。
fn done(item: &Planned, now: i64, state: RecordState, message: &str) -> RecordStatus {
    RecordStatus {
        fqdn: item.fqdn.clone(),
        record_type: item.record_type,
        value: item.value.clone(),
        state,
        message: message.to_string(),
        updated_at: now,
    }
}

/// 构造失败状态。
fn failed(item: &Planned, now: i64, reason: String) -> RecordStatus {
    RecordStatus {
        fqdn: item.fqdn.clone(),
        record_type: item.record_type,
        value: item.value.clone(),
        state: RecordState::Failed,
        message: reason,
        updated_at: now,
    }
}

/// 触发 Webhook：先检查变量缺失（按设置决定是否跳过），再渲染并发送。
async fn run_webhook(
    spec: &TaskSpec,
    variables: &BTreeMap<String, String>,
    attempted: &[(String, super::model::RecordType, u32)],
    now: i64,
) -> (WebhookState, String) {
    let setting = &spec.webhook;
    let templates = [setting.url.as_str(), setting.headers.as_str(), setting.body.as_str()];
    let mut missing: Vec<String> = Vec::new();
    for template in templates {
        for name in webhook::missing_variables(template, variables) {
            if !missing.contains(&name) {
                missing.push(name);
            }
        }
    }
    // 变量缺失时（如 IP 获取失败）按设置决定是否跳过，避免把未渲染的占位符发给外部服务。
    if !missing.is_empty() && setting.ignore_missing_var {
        return (WebhookState::Skipped, format!("缺少变量 {}，已跳过", missing.join("、")));
    }

    let mut extended = variables.clone();
    let domains: Vec<&str> = attempted.iter().map(|(fqdn, _, _)| fqdn.as_str()).collect();
    if let Some((fqdn, record_type, ttl)) = attempted.first() {
        extended.insert("domain".to_string(), fqdn.clone());
        extended.insert("recordType".to_string(), record_type.as_str().to_string());
        extended.insert("ttl".to_string(), ttl.to_string());
    }
    extended.insert("domains".to_string(), domains.join(","));
    extended.insert("taskName".to_string(), spec.name.clone());
    extended.insert(
        "time".to_string(),
        chrono::DateTime::from_timestamp(now, 0)
            .map(|time| time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_default(),
    );

    let request = WebhookRequest {
        url: setting.url.trim().to_string(),
        method: setting.method.trim().to_ascii_uppercase(),
        headers: webhook::parse_headers(&setting.headers),
        body: setting.body.clone(),
        retries: setting.retries,
        success_keyword: if setting.skip_success_check {
            String::new()
        } else {
            setting.success_keyword.clone()
        },
    };
    let outcome = webhook::send(&request, &extended, REQUEST_TIMEOUT, "").await;
    if outcome.success {
        (WebhookState::Success, outcome.message)
    } else {
        (WebhookState::Failed, outcome.message)
    }
}

/// 按设置探测一次公网 IP，供界面“IP 选择匹配测试”使用。不改变任何任务状态。
pub async fn probe_ip(family: IpFamily, setting: &IpSetting) -> Result<std::net::IpAddr, crate::netutil::NetError> {
    fetch_ip(family, &ip_source(setting), REQUEST_TIMEOUT).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddns::model::{DomainSpec, IpMode, RecordSpec, RecordType};

    /// 构造一个 IPv6 来自不可达地址的任务：IP 获取必然失败，用于验证暂停路径且不产生真实外部请求。
    fn unreachable_ip_spec() -> TaskSpec {
        TaskSpec {
            zone: "draw-x.com".to_string(),
            access_key_id: "ak".to_string(),
            access_key_secret: "sk".to_string(),
            ipv6: IpSetting {
                mode: IpMode::Url,
                urls: vec!["http://127.0.0.1:1".to_string()],
                ..IpSetting::default()
            },
            records: vec![RecordSpec {
                domains: vec![DomainSpec {
                    name: "web".to_string(),
                    ..DomainSpec::default()
                }],
                ..RecordSpec::default()
            }],
            ..TaskSpec::default()
        }
    }

    #[tokio::test]
    async fn ip获取失败_记录暂停且不调用服务商() {
        let spec = unreachable_ip_spec();
        let status = run_once(&spec, &TaskStatus::default(), true, &RunOptions { webhook_global: false, only: None }).await.status;
        assert!(status.ipv6.is_empty());
        assert!(!status.last_error.is_empty(), "应记录 IP 获取失败的原因");
        let record = status.record("web.draw-x.com", RecordType::Aaaa).expect("应有该域名的状态");
        assert_eq!(record.state, RecordState::Paused);
        assert_eq!(status.last_sync_time, 0, "没有调用服务商接口，不应更新同步时间");
    }

    #[tokio::test]
    async fn 变量缺失时webhook被跳过() {
        let mut spec = unreachable_ip_spec();
        spec.webhook.enabled = true;
        spec.webhook.ignore_missing_var = true;
        spec.webhook.url = "http://127.0.0.1:1/hook?ip={ipv6Addr}".to_string();
        // 没有任何域名真正更新，因此 Webhook 本身不会被触发。
        let status = run_once(&spec, &TaskStatus::default(), true, &RunOptions { webhook_global: true, only: None }).await.status;
        assert_eq!(status.webhook_state, WebhookState::None);
    }

    #[tokio::test]
    async fn 全局webhook关闭时不触发() {
        let mut spec = unreachable_ip_spec();
        spec.webhook.enabled = true;
        let status = run_once(&spec, &TaskStatus::default(), true, &RunOptions { webhook_global: false, only: None }).await.status;
        assert_eq!(status.webhook_state, WebhookState::None);
    }
}
