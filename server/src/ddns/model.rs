//! DDNS 的配置模型与校验。
//!
//! 这里只描述“用户配置了什么”，不包含运行时状态（见 `status`）。
//! 所有字段都有默认值，缺失字段按默认值解释，便于以后新增字段时兼容旧配置文件。
//!
//! 模板变量：记录内容与 Webhook 中可以使用 `{ipv4Addr}`、`{ipv6Addr}` 等占位符。
//! 是否需要获取某个协议族的 IP 由“是否被引用”决定，无需单独的开关。

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::netutil::IpFamily;
use crate::webhook::{self, MAX_RETRIES};

/// IPv4 变量名，用于记录内容与 Webhook 模板。
pub const VAR_IPV4: &str = "ipv4Addr";
/// IPv6 变量名，用于记录内容与 Webhook 模板。
pub const VAR_IPV6: &str = "ipv6Addr";
/// 任务名称的最大字符数。
pub const NAME_MAX_CHARS: usize = 64;
/// 强制同步周期（秒）的取值范围下限，对应界面“强制同步”。
pub const FORCE_SYNC_MIN: u64 = 60;
/// 强制同步周期（秒）的取值范围上限。
pub const FORCE_SYNC_MAX: u64 = 86_400;
/// 首次执行延迟（秒）的上限，给网络就绪留出时间。
pub const FIRST_DELAY_MAX: u64 = 3_600;
/// 检测周期（秒）的取值范围下限，避免过于频繁地请求 IP 接口。
pub const CHECK_INTERVAL_MIN: u64 = 30;
/// 检测周期（秒）的取值范围上限。
pub const CHECK_INTERVAL_MAX: u64 = 3_600;
/// 记录 TTL 的上限（秒），0 表示使用服务商默认值。
pub const TTL_MAX: u32 = 86_400;

/// 任务的操作模式。`simple` 只展示常用项，`custom` 展示全部高级设置。
/// 模式只影响界面展示，后端保存的是完整配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskMode {
    /// 简易模式。
    #[default]
    Simple,
    /// 定制模式。
    Custom,
}

/// DNS 服务商。新增服务商时在这里加变体，并在 `provider` 模块中实现。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    /// 阿里云云解析（DNS）。使用 AccessKey ID 与 AccessKey Secret。
    #[default]
    Aliyun,
    /// Cloudflare DNS。只使用 API 令牌，令牌保存在 `access_key_secret` 中，`access_key_id` 不使用。
    Cloudflare,
}

impl ProviderKind {
    /// 该服务商是否需要 AccessKey ID。Cloudflare 只用 API 令牌，因此不需要。
    pub fn needs_access_key_id(self) -> bool {
        match self {
            Self::Aliyun => true,
            Self::Cloudflare => false,
        }
    }
}

/// 记录类型。`A` 对应 IPv4，`AAAA` 对应 IPv6。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum RecordType {
    /// IPv4 记录。
    #[default]
    #[serde(rename = "A")]
    A,
    /// IPv6 记录。
    #[serde(rename = "AAAA")]
    Aaaa,
}

impl RecordType {
    /// 记录类型对应的协议族。
    pub fn family(self) -> IpFamily {
        match self {
            Self::A => IpFamily::V4,
            Self::Aaaa => IpFamily::V6,
        }
    }

    /// 服务商接口使用的字符串形式。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::Aaaa => "AAAA",
        }
    }
}

/// 公网 IP 的获取方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IpMode {
    /// 通过外部查询接口获取。
    #[default]
    Url,
    /// 通过本机网卡获取。
    Nic,
}

/// DNS 接口调用使用的网络类型，决定服务商 API 走 IPv4 还是 IPv6。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiNetwork {
    /// 由系统选择。
    #[default]
    Tcp,
    /// 强制 IPv4。
    Tcp4,
    /// 强制 IPv6。
    Tcp6,
}

impl ApiNetwork {
    /// 转换为协议族限制，`Tcp` 时不限制。
    pub fn family(self) -> Option<IpFamily> {
        match self {
            Self::Tcp => None,
            Self::Tcp4 => Some(IpFamily::V4),
            Self::Tcp6 => Some(IpFamily::V6),
        }
    }
}

/// 单个协议族的 IP 获取设置。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IpSetting {
    /// 获取方式。
    pub mode: IpMode,
    /// 网卡名，`mode = nic` 时使用。
    pub nic: String,
    /// 地址选择规则：空为第一个可用地址；正整数为第 n 个；其他为正则。
    pub selector: String,
    /// 查询接口列表，`mode = url` 时使用；留空使用内置接口。
    pub urls: Vec<String>,
}

/// 记录中的一个域名。每个域名有独立的同步开关，关闭后保留配置但不更新，便于临时停用某个域名。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DomainSpec {
    /// 域名，可写相对名（`web`）、`@` 或完整域名（`web.example.com`）。
    pub name: String,
    /// 是否参与同步；关闭后该域名不会被更新。任务整体关闭时，域名维护也一并关闭（由循环的启停体现，界面同步展示为关闭）。
    pub sync_enabled: bool,
}

impl Default for DomainSpec {
    /// 默认是空名称且开启同步；空名称在校验时会被拒绝。
    fn default() -> Self {
        Self {
            name: String::new(),
            sync_enabled: true,
        }
    }
}

/// 单条记录的配置。一条记录可以包含多个域名，所有域名共享同一类型、内容与 TTL。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordSpec {
    /// 备注，仅用于界面展示。
    pub remark: String,
    /// 域名列表。每个域名单独控制同步开关。
    pub domains: Vec<DomainSpec>,
    /// 记录类型。
    pub record_type: RecordType,
    /// 记录内容模板，如 `{ipv6Addr}`，也可以是固定地址。
    pub content: String,
    /// TTL（秒），0 表示使用服务商默认值。
    pub ttl: u32,
    /// 线路，留空表示默认线路。
    pub line: String,
}

impl Default for RecordSpec {
    /// 默认是一条启用同步、内容为 `{ipv6Addr}` 的 AAAA 记录。
    fn default() -> Self {
        Self {
            remark: String::new(),
            domains: Vec::new(),
            record_type: RecordType::Aaaa,
            content: format!("{{{VAR_IPV6}}}"),
            ttl: 0,
            line: String::new(),
        }
    }
}

/// Webhook 的设置。全局开关关闭时，即使这里启用也不会发送。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookSetting {
    /// 本任务是否启用 Webhook。
    pub enabled: bool,
    /// 模板引用的变量缺失时是否跳过本次 Webhook（否则仍发送，缺失变量保持原样）。
    pub ignore_missing_var: bool,
    /// 请求地址模板。
    pub url: String,
    /// 请求方法。
    pub method: String,
    /// 请求头，每行 `名称: 值`。
    pub headers: String,
    /// 请求体模板。
    pub body: String,
    /// 失败重试次数，0~10。
    pub retries: u32,
    /// 是否跳过返回内容检测。为 false 时必须在返回内容中包含 `success_keyword`。
    pub skip_success_check: bool,
    /// 成功标识文本，仅在 `skip_success_check = false` 时使用。
    pub success_keyword: String,
}

impl Default for WebhookSetting {
    /// 默认不启用，方法为 POST，跳过返回内容检测。
    fn default() -> Self {
        Self {
            enabled: false,
            ignore_missing_var: false,
            url: String::new(),
            method: "POST".to_string(),
            headers: String::new(),
            body: String::new(),
            retries: 0,
            skip_success_check: true,
            success_keyword: String::new(),
        }
    }
}

/// 任务的完整配置（不含 id）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskSpec {
    /// 任务名称，可以留空。
    pub name: String,
    /// 任务开关。
    pub enabled: bool,
    /// 调试模式：输出更多日志，便于定位问题。
    pub debug: bool,
    /// 操作模式。
    pub mode: TaskMode,
    /// 托管服务商。
    pub provider: ProviderKind,
    /// 主域名，如 `example.com`，服务商接口以它为区域。
    pub zone: String,
    /// 服务商 AccessKey ID。
    pub access_key_id: String,
    /// 服务商 AccessKey Secret。
    pub access_key_secret: String,
    /// 强制同步周期（秒）：即使 IP 未变化，超过该时间也会重新同步一次。
    pub force_sync_secs: u64,
    /// 首次执行延迟（秒）：启动后等待多久才第一次执行，用于等待网络就绪。
    pub first_delay_secs: u64,
    /// 检测周期（秒）：两次检测之间的间隔。
    pub check_interval_secs: u64,
    /// DNS 接口调用使用的网络类型。
    pub api_network: ApiNetwork,
    /// DNS 接口调用使用的代理，留空表示不使用代理。
    pub api_proxy: String,
    /// IPv4 获取设置，仅在被引用时生效。
    pub ipv4: IpSetting,
    /// IPv6 获取设置，仅在被引用时生效。
    pub ipv6: IpSetting,
    /// 记录列表。
    pub records: Vec<RecordSpec>,
    /// Webhook 设置。
    pub webhook: WebhookSetting,
}

impl Default for TaskSpec {
    /// 与界面默认值一致：强制同步 3600 秒、首次延迟 16 秒、检测周期 36 秒。
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: true,
            debug: false,
            mode: TaskMode::Simple,
            provider: ProviderKind::Aliyun,
            zone: String::new(),
            access_key_id: String::new(),
            access_key_secret: String::new(),
            force_sync_secs: 3600,
            first_delay_secs: 16,
            check_interval_secs: 36,
            api_network: ApiNetwork::Tcp,
            api_proxy: String::new(),
            ipv4: IpSetting::default(),
            ipv6: IpSetting::default(),
            records: Vec::new(),
            webhook: WebhookSetting::default(),
        }
    }
}

/// 配置文件中的一个任务：稳定的 id 加上任务配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecord {
    /// 任务 id，由服务端生成，创建后不变。
    pub id: String,
    /// 任务配置，平铺到同一层，与端口转发的规则结构保持一致。
    #[serde(flatten)]
    pub spec: TaskSpec,
}

/// 记录中的一个具体域名，展开后的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedName {
    /// 所属记录在 `TaskSpec::records` 中的下标。
    pub record_index: usize,
    /// 域名在所属记录 `domains` 中的下标。
    pub domain_index: usize,
    /// 完整域名，如 `web.example.com`。
    pub fqdn: String,
    /// 服务商接口使用的相对名，如 `web`，根域名为 `@`。
    pub rr: String,
}

/// 定位任务中的一个域名（手动执行、开关、删除等域名级操作使用）。
///
/// 用“记录下标 + 域名文本”定位而不是完整域名：同一完整域名可能出现在多条记录中（类型不同），
/// 下标与文本的组合才能唯一确定界面上的那一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainTarget {
    /// 记录下标，对应 `TaskSpec::records`。
    pub record: usize,
    /// 域名文本，与 `DomainSpec::name` 完全一致。
    pub name: String,
}

/// 全局设置。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DdnsSettings {
    /// 全局 Webhook 开关，关闭时所有任务的 Webhook 都不发送。
    pub webhook_enabled: bool,
}

impl TaskSpec {
    /// 本任务需要获取的协议族。只有被记录内容或 Webhook 引用的变量才会去获取 IP。
    pub fn required_families(&self) -> (bool, bool) {
        let mut texts: Vec<&str> = self.records.iter().map(|record| record.content.as_str()).collect();
        texts.extend([self.webhook.url.as_str(), self.webhook.headers.as_str(), self.webhook.body.as_str()]);
        let v4 = texts.iter().any(|text| references(text, VAR_IPV4));
        let v6 = texts.iter().any(|text| references(text, VAR_IPV6));
        (v4, v6)
    }

    /// 把记录中的域名展开为完整域名列表。名称以 `zone` 为后缀的视为完整域名，否则视为相对名。
    /// 仅做展开，不做校验，空名称跳过；校验由 [`TaskSpec::validate`] 负责。
    pub fn resolved_names(&self) -> Vec<ResolvedName> {
        let zone = self.zone.trim().trim_end_matches('.').to_ascii_lowercase();
        let mut result = Vec::new();
        for (record_index, record) in self.records.iter().enumerate() {
            for (domain_index, domain) in record.domains.iter().enumerate() {
                let name = domain.name.trim().trim_end_matches('.').to_ascii_lowercase();
                if name.is_empty() {
                    continue;
                }
                let fqdn = if name == "@" || name == zone {
                    zone.clone()
                } else if name.ends_with(&format!(".{zone}")) {
                    name.clone()
                } else {
                    format!("{name}.{zone}")
                };
                let rr = rr_of(&fqdn, &zone);
                result.push(ResolvedName {
                    record_index,
                    domain_index,
                    fqdn,
                    rr,
                });
            }
        }
        result
    }

    /// 任务中所有（完整域名，记录类型）组合，不论域名开关是否开启。
    /// 运行状态按这个集合清理：域名被删除后，对应的状态条目也随之移除。
    pub fn domain_keys(&self) -> Vec<(String, RecordType)> {
        self.resolved_names()
            .into_iter()
            .map(|name| (name.fqdn, self.records[name.record_index].record_type))
            .collect()
    }

    /// 设置某个域名的同步开关。定位失败时返回说明，不做任何修改。
    pub fn set_domain_enabled(&mut self, target: &DomainTarget, enabled: bool) -> Result<(), String> {
        let domain = self.domain_mut(target)?;
        domain.sync_enabled = enabled;
        Ok(())
    }

    /// 从记录中删除某个域名。若该记录已没有任何域名，记录一并删除，避免留下空记录导致校验失败。
    pub fn remove_domain(&mut self, target: &DomainTarget) -> Result<(), String> {
        self.domain_mut(target)?;
        let record = &mut self.records[target.record];
        record.domains.retain(|domain| domain.name != target.name);
        if record.domains.is_empty() {
            self.records.remove(target.record);
        }
        Ok(())
    }

    /// 按定位信息取得域名的可变引用，定位失败时说明原因。
    fn domain_mut(&mut self, target: &DomainTarget) -> Result<&mut DomainSpec, String> {
        let record = self
            .records
            .get_mut(target.record)
            .ok_or_else(|| "记录不存在，可能已被修改，请刷新后重试".to_string())?;
        record
            .domains
            .iter_mut()
            .find(|domain| domain.name == target.name)
            .ok_or_else(|| format!("域名不存在: {}，可能已被修改，请刷新后重试", target.name))
    }

    /// 校验配置，返回第一个问题的说明（面向用户的中文）。
    pub fn validate(&self) -> Result<(), String> {
        if self.name.chars().count() > NAME_MAX_CHARS {
            return Err(format!("任务名称不能超过 {NAME_MAX_CHARS} 个字符"));
        }
        let zone = self.zone.trim();
        if zone.is_empty() {
            return Err("请填写主域名，例如 example.com".to_string());
        }
        if !is_valid_domain(&zone.to_ascii_lowercase()) {
            return Err(format!("主域名格式不正确: {zone}"));
        }
        match self.provider {
            ProviderKind::Aliyun => {
                if self.access_key_id.trim().is_empty() || self.access_key_secret.trim().is_empty() {
                    return Err("请填写 AccessKey ID 与 AccessKey Secret".to_string());
                }
            }
            ProviderKind::Cloudflare => {
                if self.access_key_secret.trim().is_empty() {
                    return Err("请填写 Cloudflare API 令牌".to_string());
                }
            }
        }
        if !(FORCE_SYNC_MIN..=FORCE_SYNC_MAX).contains(&self.force_sync_secs) {
            return Err(format!("强制同步周期必须在 {FORCE_SYNC_MIN}~{FORCE_SYNC_MAX} 秒之间"));
        }
        if self.first_delay_secs > FIRST_DELAY_MAX {
            return Err(format!("首次执行延迟不能超过 {FIRST_DELAY_MAX} 秒"));
        }
        if !(CHECK_INTERVAL_MIN..=CHECK_INTERVAL_MAX).contains(&self.check_interval_secs) {
            return Err(format!("检测周期必须在 {CHECK_INTERVAL_MIN}~{CHECK_INTERVAL_MAX} 秒之间"));
        }
        if !self.api_proxy.trim().is_empty()
            && !["http://", "https://", "socks5://"].iter().any(|scheme| self.api_proxy.trim().starts_with(scheme))
        {
            return Err("DNS 接口代理必须以 http://、https:// 或 socks5:// 开头".to_string());
        }
        if self.records.is_empty() {
            return Err("请至少添加一条解析记录".to_string());
        }
        for (index, record) in self.records.iter().enumerate() {
            validate_record(record).map_err(|err| format!("第 {} 条记录{err}", index + 1))?;
        }
        let names = self.resolved_names();
        if names.is_empty() {
            return Err("解析记录中没有填写任何域名".to_string());
        }
        for name in &names {
            if !is_valid_domain(&name.fqdn) {
                return Err(format!("域名格式不正确: {}", name.fqdn));
            }
        }

        let (need_v4, need_v6) = self.required_families();
        if need_v4 {
            validate_ip_setting(&self.ipv4).map_err(|err| format!("IPv4 设置{err}"))?;
        }
        if need_v6 {
            validate_ip_setting(&self.ipv6).map_err(|err| format!("IPv6 设置{err}"))?;
        }

        if self.webhook.enabled {
            validate_webhook(&self.webhook)?;
        }
        Ok(())
    }
}

/// 校验单条记录，错误信息以“...”形式返回，由调用方补上记录序号。
fn validate_record(record: &RecordSpec) -> Result<(), String> {
    if record.domains.iter().all(|domain| domain.name.trim().is_empty()) {
        return Err("没有填写记录名".to_string());
    }
    if record.content.trim().is_empty() {
        return Err("没有填写记录内容".to_string());
    }
    if record.ttl != 0 && !(1..=TTL_MAX).contains(&record.ttl) {
        return Err(format!("TTL 必须为 0（自动）或 1~{TTL_MAX} 秒"));
    }
    Ok(())
}

/// 校验某协议族的 IP 获取设置。
fn validate_ip_setting(setting: &IpSetting) -> Result<(), String> {
    match setting.mode {
        IpMode::Nic => {
            if setting.nic.trim().is_empty() {
                return Err("选择本机网卡时必须指定网卡名".to_string());
            }
        }
        IpMode::Url => {
            for url in &setting.urls {
                let url = url.trim();
                if !(url.is_empty() || url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(format!("查询接口必须以 http:// 或 https:// 开头: {url}"));
                }
            }
        }
    }
    let selector = setting.selector.trim();
    if !selector.is_empty() && selector.parse::<usize>().is_err() && Regex::new(selector).is_err() {
        return Err("IP 选择匹配规则既不是序号，也不是合法的正则表达式".to_string());
    }
    Ok(())
}

/// 校验 Webhook 设置。
fn validate_webhook(webhook: &WebhookSetting) -> Result<(), String> {
    let url = webhook.url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Webhook 接口地址必须以 http:// 或 https:// 开头".to_string());
    }
    if !webhook::is_supported_method(&webhook.method) {
        return Err(format!("不支持的 Webhook 请求方法: {}", webhook.method));
    }
    if webhook.retries > MAX_RETRIES {
        return Err(format!("Webhook 重试次数不能超过 {MAX_RETRIES}"));
    }
    if !webhook.skip_success_check && webhook.success_keyword.trim().is_empty() {
        return Err("未跳过返回内容检测时，必须填写成功标识文本".to_string());
    }
    Ok(())
}

/// 模板是否引用了某个变量（形如 `{name}`）。
pub fn references(text: &str, name: &str) -> bool {
    text.contains(&format!("{{{name}}}"))
}

/// 由完整域名推导服务商接口使用的相对名：根域名为 `@`，子域名去掉主域名后缀。
pub fn rr_of(fqdn: &str, zone: &str) -> String {
    if fqdn == zone {
        return "@".to_string();
    }
    fqdn.strip_suffix(&format!(".{zone}")).unwrap_or(fqdn).to_string()
}

/// 域名格式校验：每段由字母、数字、下划线与连字符组成（首尾非连字符），允许首段为 `*`，至少两段。
pub fn is_valid_domain(name: &str) -> bool {
    let labels: Vec<&str> = name.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    labels.iter().enumerate().all(|(index, label)| {
        if index == 0 && *label == "*" {
            return true;
        }
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一个可通过校验的基础任务，测试时在此基础上修改。
    fn base() -> TaskSpec {
        TaskSpec {
            zone: "draw-x.com".to_string(),
            access_key_id: "ak".to_string(),
            access_key_secret: "sk".to_string(),
            records: vec![RecordSpec {
                domains: domains(&["web", "@"]),
                ..RecordSpec::default()
            }],
            ..TaskSpec::default()
        }
    }

    /// 由名称列表构造域名列表，全部开启同步。
    fn domains(names: &[&str]) -> Vec<DomainSpec> {
        names
            .iter()
            .map(|name| DomainSpec {
                name: name.to_string(),
                ..DomainSpec::default()
            })
            .collect()
    }

    #[test]
    fn 名称展开_相对名与根域名() {
        let names = base().resolved_names();
        assert_eq!(names[0].fqdn, "web.draw-x.com");
        assert_eq!(names[0].rr, "web");
        assert_eq!(names[1].fqdn, "draw-x.com");
        assert_eq!(names[1].rr, "@");
    }

    #[test]
    fn 名称展开_完整域名保持不变() {
        let mut spec = base();
        spec.records[0].domains = domains(&["web.draw-x.com"]);
        assert_eq!(spec.resolved_names()[0].fqdn, "web.draw-x.com");
    }

    #[test]
    fn 域名级开关_只改目标域名() {
        let mut spec = base();
        let target = DomainTarget {
            record: 0,
            name: "web".to_string(),
        };
        spec.set_domain_enabled(&target, false).expect("设置开关");
        assert!(!spec.records[0].domains[0].sync_enabled);
        assert!(spec.records[0].domains[1].sync_enabled);
        assert!(spec.set_domain_enabled(&DomainTarget { record: 0, name: "x".to_string() }, true).is_err());
    }

    #[test]
    fn 删除域名_记录为空时一并删除记录() {
        let mut spec = base();
        spec.remove_domain(&DomainTarget { record: 0, name: "web".to_string() }).expect("删除");
        assert_eq!(spec.records[0].domains.len(), 1);
        spec.remove_domain(&DomainTarget { record: 0, name: "@".to_string() }).expect("删除");
        assert!(spec.records.is_empty());
    }

    #[test]
    fn 校验_cloudflare只需要令牌() {
        let mut spec = base();
        spec.provider = ProviderKind::Cloudflare;
        spec.access_key_id.clear();
        assert_eq!(spec.validate(), Ok(()));
        spec.access_key_secret.clear();
        assert!(spec.validate().unwrap_err().contains("令牌"));
    }

    #[test]
    fn 需要的协议族_由模板引用决定() {
        let mut spec = base();
        assert_eq!(spec.required_families(), (false, true));
        spec.webhook.body = "ip={ipv4Addr}".to_string();
        assert_eq!(spec.required_families(), (true, true));
    }

    #[test]
    fn 校验_基础配置通过() {
        assert_eq!(base().validate(), Ok(()));
    }

    #[test]
    fn 校验_缺少主域名() {
        let mut spec = base();
        spec.zone.clear();
        assert!(spec.validate().unwrap_err().contains("主域名"));
    }

    #[test]
    fn 校验_强制同步周期越界() {
        let mut spec = base();
        spec.force_sync_secs = 10;
        assert!(spec.validate().unwrap_err().contains("强制同步"));
    }

    #[test]
    fn 校验_网卡模式必须有网卡名() {
        let mut spec = base();
        spec.records[0].content = "{ipv6Addr}".to_string();
        spec.ipv6.mode = IpMode::Nic;
        assert!(spec.validate().unwrap_err().contains("网卡"));
    }

    #[test]
    fn 校验_非法选择规则被拒绝() {
        let mut spec = base();
        spec.ipv6.selector = "(".to_string();
        assert!(spec.validate().unwrap_err().contains("IP 选择"));
    }

    #[test]
    fn 校验_webhook需要合法地址() {
        let mut spec = base();
        spec.webhook.enabled = true;
        spec.webhook.url = "ftp://x".to_string();
        assert!(spec.validate().unwrap_err().contains("Webhook"));
    }

    #[test]
    fn 域名格式() {
        assert!(is_valid_domain("web.draw-x.com"));
        assert!(is_valid_domain("*.draw-x.com"));
        assert!(!is_valid_domain("-bad.com"));
        assert!(!is_valid_domain("localhost"));
    }

    #[test]
    fn rr_推导() {
        assert_eq!(rr_of("draw-x.com", "draw-x.com"), "@");
        assert_eq!(rr_of("a.b.draw-x.com", "draw-x.com"), "a.b");
    }
}
