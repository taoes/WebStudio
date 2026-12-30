//! 同步计划：决定每个域名这一轮“更新、保持、暂停”中的哪一种。
//!
//! 这里是纯函数，不做任何网络调用，便于单元测试。判断规则：
//!
//! - 记录内容引用的变量缺失（如 IP 获取失败）→ 暂停，不调用服务商接口；
//! - 到达强制同步周期 → 更新；
//! - 渲染后的值与上次不同（IP 变化）→ 更新；
//! - 上次结果是失败、暂停、等待 → 重试；
//! - 其余情况保持不变，减少服务商 API 调用次数。

use std::collections::{BTreeMap, BTreeSet};

use super::model::{DomainTarget, RecordType, ResolvedName, TaskSpec};
use super::status::{RecordState, TaskStatus};
use crate::webhook;

/// 计划对某个域名执行的动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// 调用服务商接口更新。
    Update,
    /// 保持上次的结果，不调用接口。
    Keep,
    /// 无法执行，附带原因。
    Paused(String),
}

/// 一条计划项：某个域名的目标值与动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    /// 完整域名。
    pub fqdn: String,
    /// 相对名。
    pub rr: String,
    /// 记录类型。
    pub record_type: RecordType,
    /// 渲染后的目标值；暂停时为空。
    pub value: String,
    /// TTL（秒），0 表示服务商默认。
    pub ttl: u32,
    /// 线路。
    pub line: String,
    /// 动作。
    pub action: Action,
}

/// 生成计划所需的输入。
#[derive(Debug)]
pub struct PlanInput<'a> {
    /// 任务配置。
    pub spec: &'a TaskSpec,
    /// 模板变量，如 `ipv4Addr`；缺失的变量不在表中。
    pub variables: &'a BTreeMap<String, String>,
    /// 上一轮的运行状态。
    pub previous: &'a TaskStatus,
    /// 是否到达强制同步周期。
    pub force_due: bool,
    /// 只同步指定域名（手动执行单个域名时使用）。为 None 时按每个域名的开关决定是否同步。
    pub only: Option<&'a DomainTarget>,
}

/// 判断某个展开后的域名是否为指定的目标域名。
fn is_target(name: &ResolvedName, target: &DomainTarget, spec: &TaskSpec) -> bool {
    name.record_index == target.record
        && spec
            .records
            .get(target.record)
            .and_then(|record| record.domains.get(name.domain_index))
            .is_some_and(|domain| domain.name == target.name)
}

/// 按配置顺序生成计划。同一个（域名, 类型）只保留第一次出现的记录，避免重复更新。
///
/// 域名开关关闭时跳过；但若指定了目标域名（手动执行），目标域名即使开关关闭也会执行一次，
/// 与“任务关闭时仍可手动同步一次”的行为保持一致。
pub fn plan(input: &PlanInput<'_>) -> Vec<Planned> {
    let mut seen: BTreeSet<(String, RecordType)> = BTreeSet::new();
    let mut planned = Vec::new();
    for name in input.spec.resolved_names() {
        let record = &input.spec.records[name.record_index];
        let domain = &record.domains[name.domain_index];
        match input.only {
            Some(target) => {
                if !is_target(&name, target, input.spec) {
                    continue;
                }
            }
            None => {
                if !domain.sync_enabled {
                    continue;
                }
            }
        }
        if !seen.insert((name.fqdn.clone(), record.record_type)) {
            continue;
        }
        let base = |value: String, action: Action| Planned {
            fqdn: name.fqdn.clone(),
            rr: name.rr.clone(),
            record_type: record.record_type,
            value,
            ttl: record.ttl,
            line: record.line.clone(),
            action,
        };

        let missing = webhook::missing_variables(&record.content, input.variables);
        if !missing.is_empty() {
            let reason = format!("缺少变量 {}，IP 获取失败或未启用", missing.join("、"));
            planned.push(base(String::new(), Action::Paused(reason)));
            continue;
        }

        let value = webhook::render(&record.content, input.variables);
        let previous = input.previous.record(&name.fqdn, record.record_type);
        let needs_update = match previous {
            None => true,
            Some(known) => {
                input.force_due
                    || known.value != value
                    || matches!(known.state, RecordState::Failed | RecordState::Paused | RecordState::Waiting)
            }
        };
        let action = if needs_update { Action::Update } else { Action::Keep };
        planned.push(base(value, action));
    }
    planned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddns::model::{DomainSpec, RecordSpec};
    use crate::ddns::status::RecordStatus;

    /// 构造一个只有 IPv6 记录的任务。
    fn spec() -> TaskSpec {
        TaskSpec {
            zone: "draw-x.com".to_string(),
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

    /// 构造变量表。
    fn vars(ip: Option<&str>) -> BTreeMap<String, String> {
        let mut table = BTreeMap::new();
        if let Some(ip) = ip {
            table.insert("ipv6Addr".to_string(), ip.to_string());
        }
        table
    }

    /// 构造一条已同步的历史状态。
    fn synced(value: &str) -> TaskStatus {
        let mut status = TaskStatus::default();
        status.put_record(RecordStatus {
            fqdn: "web.draw-x.com".to_string(),
            record_type: RecordType::Aaaa,
            value: value.to_string(),
            state: RecordState::Synced,
            message: String::new(),
            updated_at: 0,
        });
        status
    }

    #[test]
    fn 首次执行_全部更新() {
        let spec = spec();
        let table = vars(Some("2408::1"));
        let previous = TaskStatus::default();
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: false, only: None });
        assert_eq!(planned[0].action, Action::Update);
        assert_eq!(planned[0].value, "2408::1");
    }

    #[test]
    fn 值未变化且未到强制周期_保持() {
        let spec = spec();
        let table = vars(Some("2408::1"));
        let previous = synced("2408::1");
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: false, only: None });
        assert_eq!(planned[0].action, Action::Keep);
    }

    #[test]
    fn 值变化_更新() {
        let spec = spec();
        let table = vars(Some("2408::2"));
        let previous = synced("2408::1");
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: false, only: None });
        assert_eq!(planned[0].action, Action::Update);
    }

    #[test]
    fn 到达强制周期_即使未变化也更新() {
        let spec = spec();
        let table = vars(Some("2408::1"));
        let previous = synced("2408::1");
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: true, only: None });
        assert_eq!(planned[0].action, Action::Update);
    }

    #[test]
    fn 上次失败_即使未变化也重试() {
        let spec = spec();
        let table = vars(Some("2408::1"));
        let mut previous = synced("2408::1");
        previous.records[0].state = RecordState::Failed;
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: false, only: None });
        assert_eq!(planned[0].action, Action::Update);
    }

    #[test]
    fn 变量缺失_暂停且不调用接口() {
        let spec = spec();
        let table = vars(None);
        let previous = TaskStatus::default();
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: true, only: None });
        assert!(matches!(planned[0].action, Action::Paused(_)));
    }

    #[test]
    fn 关闭同步的记录被跳过() {
        let mut spec = spec();
        spec.records[0].domains[0].sync_enabled = false;
        let table = vars(Some("2408::1"));
        let previous = TaskStatus::default();
        assert!(plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: true, only: None }).is_empty());
    }

    #[test]
    fn 重复域名只保留第一条() {
        let mut spec = spec();
        spec.records.push(RecordSpec {
            domains: vec![DomainSpec {
                name: "web".to_string(),
                ..DomainSpec::default()
            }],
            content: "2001:db8::1".to_string(),
            ..RecordSpec::default()
        });
        let table = vars(Some("2408::1"));
        let previous = TaskStatus::default();
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: true, only: None });
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].value, "2408::1");
    }

    #[test]
    fn 指定域名执行_即使开关关闭也只同步该域名() {
        let mut spec = spec();
        spec.records[0].domains[0].sync_enabled = false;
        spec.records[0].domains.push(DomainSpec {
            name: "api".to_string(),
            ..DomainSpec::default()
        });
        let table = vars(Some("2408::1"));
        let previous = TaskStatus::default();
        let target = DomainTarget {
            record: 0,
            name: "web".to_string(),
        };
        let planned = plan(&PlanInput { spec: &spec, variables: &table, previous: &previous, force_due: true, only: Some(&target) });
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].fqdn, "web.draw-x.com");
    }
}
