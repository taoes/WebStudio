//! Web 服务规则的数据模型、默认值与输入校验（纯数据，无 IO）。
//!
//! 字段名与前端契约（`webservice-api-contract.md`）保持一致，全部使用 snake_case。
//! 每个结构体都带 `#[serde(default)]`：配置文件或请求体缺字段时取默认值，便于以后新增字段而不破坏旧文件。
//!
//! 校验与规范化集中在 [`RuleSpec::normalized`]：去空白、去重、检查格式；通过后的数据才会被保存与运行。

use std::collections::HashSet;
use std::net::IpAddr;

use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::netutil::ip_filter::normalize_entry;

/// 唯一支持的服务类型：反向代理。
pub const SERVICE_REVERSE_PROXY: &str = "reverse_proxy";
/// CorazaWAF 未选择时的取值。WAF 本身尚未实现，字段只保存。
pub const CORAZA_NONE: &str = "none";
/// 最大请求头大小下限（KB），与 lucky 的定制模式保持一致。
pub const MIN_HEADER_KB: u32 = 32;
/// 最大请求头大小上限（KB）。
pub const MAX_HEADER_KB: u32 = 10240;
/// 规则名称的最大字符数，超出会被拒绝，避免界面和日志被撑爆。
const MAX_NAME_CHARS: usize = 64;

/// IP 过滤规则的模式。`Disabled` 表示不做过滤，列表被忽略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IpFilterSetting {
    /// 禁用 IP 过滤（默认）。
    #[default]
    Disabled,
    /// 白名单：只允许列表内的地址访问。
    Whitelist,
    /// 黑名单：拒绝列表内的地址访问。
    Blacklist,
}

/// 界面操作模式。只影响界面展示，后端不区分两种模式的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiMode {
    /// 简易模式（默认）。
    #[default]
    Simple,
    /// 定制模式。
    Custom,
}

/// 规则运行状态，列表页展示用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleStatus {
    /// 监听中。
    Running,
    /// 已停用，未监听。
    Stopped,
    /// 启动失败（如端口被占用），原因见 `error`。
    Error,
}

/// 限速设置，单位 KB/s，0 表示不限速。
///
/// 当前版本只保存这些字段，尚未在数据面生效（界面上标注“暂未生效”）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RateLimit {
    /// 规则整体发送速率。
    pub rule_send_kbps: u32,
    /// 规则整体接收速率。
    pub rule_recv_kbps: u32,
    /// 单连接发送速率。
    pub conn_send_kbps: u32,
    /// 单连接接收速率。
    pub conn_recv_kbps: u32,
    /// 单 IP 发送速率。
    pub ip_send_kbps: u32,
    /// 单 IP 接收速率。
    pub ip_recv_kbps: u32,
    /// 单 IP 最大连接数，0 表示不限。
    pub ip_max_conns: u32,
}

/// 子规则（也用于“默认规则”）。一条子规则把若干前端域名反向代理到一组后端地址。
///
/// “默认规则”复用同一结构：`frontend_addrs` 被忽略，`backend_addrs` 为空表示未设置，
/// 此时未匹配任何子规则的请求会得到 404。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubRuleSpec {
    /// 子规则 id。空串表示新建，由管理器分配；更新时应传回已有 id，保证访问日志等能对应上。
    pub id: String,
    /// 子规则名称，可留空。
    pub name: String,
    /// 子规则开关。停用的子规则不参与域名匹配。
    pub enabled: bool,
    /// 分组名（自由文本），空串表示未分组。分组管理页尚未实现。
    pub group: String,
    /// 服务类型，目前只有 `reverse_proxy`。
    pub service_type: String,
    /// 前端地址（域名），每项一个，支持 `*.example.com` 通配。默认规则忽略此项。
    pub frontend_addrs: Vec<String>,
    /// 后端地址，每项形如 `http://192.168.1.2:8080` 或 `https://...`。多个时按轮询分发。
    pub backend_addrs: Vec<String>,
    /// CorazaWAF 选择。WAF 尚未实现，只保存。
    pub corazawaf: String,
    /// 访问 https 后端时是否忽略证书校验。内网后端常用自签名证书，默认开启。
    pub ignore_backend_tls_verify: bool,
    /// 转发时 Host 请求头是否改为后端地址。关闭时保留客户端访问的域名。
    pub use_target_host: bool,
    /// 是否改写后端响应的 Location，使重定向仍指向前端域名。
    pub auto_redirect: bool,
    /// 是否记录访问日志。
    pub access_log: bool,
    /// 基本认证（HTTP Basic）。开启后凭证取规则的全局认证设置。
    pub basic_auth: bool,
    /// 网页认证。尚未实现，只保存。
    pub web_auth: bool,
    /// “万事大吉”开关。截图中的含义尚未确认，只保存。
    pub all_good: bool,
}

impl Default for SubRuleSpec {
    /// 新建子规则的默认值：开启、反向代理、忽略后端证书校验、记录访问日志，其余关闭。
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: true,
            group: String::new(),
            service_type: SERVICE_REVERSE_PROXY.to_string(),
            frontend_addrs: Vec::new(),
            backend_addrs: Vec::new(),
            corazawaf: CORAZA_NONE.to_string(),
            ignore_backend_tls_verify: true,
            use_target_host: false,
            auto_redirect: false,
            access_log: true,
            basic_auth: false,
            web_auth: false,
            all_good: false,
        }
    }
}

impl SubRuleSpec {
    /// 判断本子规则是否接收给定的 Host（已去掉端口、转小写）。
    ///
    /// 域名大小写不敏感（调用前已转换）。`*.example.com` 只匹配子域名，不匹配 `example.com` 本身。
    pub fn matches_host(&self, host: &str) -> bool {
        self.frontend_addrs.iter().any(|pattern| match pattern.strip_prefix("*.") {
            // 通配：保留前导点后比较后缀，并要求前面至少有一个标签，避免 "xexample.com" 误中 "*.example.com"。
            Some(suffix) => host.len() > suffix.len() + 1 && host.ends_with(&format!(".{suffix}")),
            None => host == pattern,
        })
    }
}

/// 规则的完整设置（不含 id）。新增、修改、以及响应中的设置部分都使用这一结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleSpec {
    /// 规则名称，可留空。
    pub name: String,
    /// 规则开关。停用后不监听端口。
    pub enabled: bool,
    /// 操作模式（简易 / 定制），仅影响界面。
    pub mode: UiMode,
    /// 是否监听 IPv4。
    pub listen_ipv4: bool,
    /// 是否监听 IPv6（以 v6only 方式绑定，与 IPv4 互不冲突）。
    pub listen_ipv6: bool,
    /// 监听地址（定制模式）。空串表示全部地址。非空时只绑定与其协议族相同的一侧，另一侧仍监听全部地址。
    pub listen_addr: String,
    /// 监听端口，1–65535。
    pub listen_port: u16,
    /// 规则级 IP 过滤模式，优先级高于子规则的过滤（当前版本仅规则级生效）。
    pub ip_filter_mode: IpFilterSetting,
    /// IP 过滤列表，IP 或 CIDR 每项一条。仅在过滤模式不是禁用时保留。
    pub ip_filter_list: Vec<String>,
    /// 防火墙自动放行。需要系统权限，尚未实现，只保存。
    pub firewall_auto_release: bool,
    /// TLS 开关。TLS 终止尚未实现，只保存。
    pub tls_enabled: bool,
    /// 规则级 CorazaWAF。尚未实现，只保存。
    pub corazawaf: String,
    /// 最大请求头大小（KB），32–10240。尚未在数据面生效，只保存。
    pub max_header_kb: u32,
    /// 单 IP 连续 404 超过此值后拉入内存黑名单，0 表示不限。
    pub max_404_per_ip: u32,
    /// 规则全局认证设置，每行 `用户名:密码`。子规则开启基本认证时使用。
    pub auth_lines: Vec<String>,
    /// 允许所有第三方用户。尚未实现，只保存。
    pub allow_all_third_party: bool,
    /// 允许的第三方账户。尚未实现，只保存。
    pub third_party_accounts: Vec<String>,
    /// 第三方登录跳过二次验证。尚未实现，只保存。
    pub allow_third_party_skip_2fa: bool,
    /// 单 IP 的 Coraza 拦截次数上限。尚未实现，只保存。
    pub coraza_block_limit_per_ip: u32,
    /// 限速设置。尚未在数据面生效，只保存。
    pub rate_limit: RateLimit,
    /// 子规则列表，按顺序匹配，先命中者生效。
    pub sub_rules: Vec<SubRuleSpec>,
    /// 默认规则：没有任何子规则匹配 Host 时使用；后端为空则返回 404。
    pub default_rule: SubRuleSpec,
}

impl Default for RuleSpec {
    /// 新建规则的默认值：关闭（需用户手动开启，开启时才真正监听）、监听 IPv4、不做 IP 过滤，其余关闭。
    /// 端口需要调用方给出，默认 0 会被校验拒绝。
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: false,
            mode: UiMode::Simple,
            listen_ipv4: true,
            listen_ipv6: false,
            listen_addr: String::new(),
            listen_port: 0,
            ip_filter_mode: IpFilterSetting::Disabled,
            ip_filter_list: Vec::new(),
            firewall_auto_release: false,
            tls_enabled: false,
            corazawaf: CORAZA_NONE.to_string(),
            max_header_kb: MIN_HEADER_KB,
            max_404_per_ip: 0,
            auth_lines: Vec::new(),
            allow_all_third_party: false,
            third_party_accounts: Vec::new(),
            allow_third_party_skip_2fa: false,
            coraza_block_limit_per_ip: 0,
            rate_limit: RateLimit::default(),
            sub_rules: Vec::new(),
            default_rule: SubRuleSpec {
                enabled: true,
                ..SubRuleSpec::default()
            },
        }
    }
}

/// 持久化记录：规则 id 加设置。写入 `webservice.toml` 时设置字段平铺在同一张表中。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRecord {
    /// 规则 id，由管理器分配，之后不变。
    pub id: String,
    /// 规则设置。
    #[serde(flatten)]
    pub spec: RuleSpec,
}

impl RuleSpec {
    /// 校验并规范化设置，返回可以保存与运行的副本；不合法时返回面向用户的说明。
    ///
    /// 规范化包括：去掉首尾空白、丢弃空项、按原顺序去重、域名转小写、清理被禁用的 IP 列表。
    pub fn normalized(&self) -> Result<Self, String> {
        let mut spec = self.clone();
        spec.name = trimmed_name(&spec.name)?;
        if !spec.listen_ipv4 && !spec.listen_ipv6 {
            return Err("请至少选择一种监听类型（IPv4 或 IPv6）".to_string());
        }
        if spec.listen_port == 0 {
            return Err("监听端口必须在 1–65535 之间".to_string());
        }
        spec.listen_addr = spec.listen_addr.trim().to_string();
        if !spec.listen_addr.is_empty() {
            let addr: IpAddr = spec
                .listen_addr
                .parse()
                .map_err(|_| format!("监听地址不是合法的 IP 地址: {}", spec.listen_addr))?;
            let family_enabled = if addr.is_ipv4() { spec.listen_ipv4 } else { spec.listen_ipv6 };
            if !family_enabled {
                return Err("监听地址的协议族未在监听类型中勾选".to_string());
            }
        }
        spec.ip_filter_list = match spec.ip_filter_mode {
            // 禁用过滤时丢弃列表，避免界面残留的旧数据被当作生效配置。
            IpFilterSetting::Disabled => Vec::new(),
            _ => clean_list(&spec.ip_filter_list)
                .iter()
                .map(|entry| normalize_entry(entry).map_err(|err| format!("IP 过滤列表项“{entry}”无效: {err}")))
                .collect::<Result<Vec<_>, _>>()?,
        };
        spec.corazawaf = clean_corazawaf(&spec.corazawaf);
        if !(MIN_HEADER_KB..=MAX_HEADER_KB).contains(&spec.max_header_kb) {
            return Err(format!("最大请求头大小必须在 {MIN_HEADER_KB}–{MAX_HEADER_KB} KB 之间"));
        }
        spec.auth_lines = clean_list(&spec.auth_lines);
        for line in &spec.auth_lines {
            validate_auth_line(line)?;
        }
        spec.third_party_accounts = clean_list(&spec.third_party_accounts);
        spec.sub_rules = normalize_sub_rules(&spec.sub_rules)?;
        spec.default_rule = normalize_sub(&spec.default_rule, true)?;
        Ok(spec)
    }

    /// 为匹配 Host 找到应当处理请求的子规则。
    ///
    /// 先按顺序查找启用的子规则；都不匹配时回退到启用的默认规则。返回 `None` 表示没有可用规则。
    /// 注意：返回的默认规则可能后端为空，调用方需要再检查后端是否配置。
    pub fn route(&self, host: &str) -> Option<&SubRuleSpec> {
        self.sub_rules
            .iter()
            .find(|sub| sub.enabled && sub.matches_host(host))
            .or_else(|| self.default_rule.enabled.then_some(&self.default_rule))
    }
}

/// 规则名称：去空白后检查长度。
fn trimmed_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("规则名称不能超过 {MAX_NAME_CHARS} 个字符"));
    }
    Ok(name.to_string())
}

/// CorazaWAF 取值：空白时取 `none`。
fn clean_corazawaf(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        CORAZA_NONE.to_string()
    } else {
        value.to_string()
    }
}

/// 去掉空白项与首尾空白，保留首次出现的顺序并去重。
///
/// 输入不修改，返回新的 `Vec`；输入为空时返回空列表。
pub fn clean_list(items: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .filter(|item| seen.insert(item.to_string()))
        .map(str::to_string)
        .collect()
}

/// 校验一行认证信息 `用户名:密码`。用户名与密码都不能为空。
fn validate_auth_line(line: &str) -> Result<(), String> {
    match line.split_once(':') {
        Some((user, password)) if !user.trim().is_empty() && !password.is_empty() => Ok(()),
        _ => Err(format!("认证信息格式应为 用户名:密码（每行一条）: {}", mask_auth_line(line))),
    }
}

/// 错误信息中不回显密码：只保留用户名部分。
fn mask_auth_line(line: &str) -> String {
    match line.split_once(':') {
        Some((user, _)) => format!("{user}:******"),
        None => "******".to_string(),
    }
}

/// 校验域名（前端地址）。允许字母、数字、连字符与点；可以以 `*.` 开头表示通配。
///
/// 输入已转小写。不接受端口、路径或 IP 字面量，以免与“按域名匹配 Host”的语义混淆。
fn validate_domain(domain: &str) -> Result<(), String> {
    let body = domain.strip_prefix("*.").unwrap_or(domain);
    let valid_chars = !body.is_empty()
        && body.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    if valid_chars && body.contains('.') {
        Ok(())
    } else {
        Err(format!("前端地址不是合法的域名（不含端口与路径，通配写作 *.example.com）: {domain}"))
    }
}

/// 校验后端地址：必须是带主机名的 http:// 或 https:// 地址。返回去掉末尾斜杠后的字符串。
fn validate_backend(addr: &str) -> Result<String, String> {
    let url = Url::parse(addr).map_err(|_| format!("后端地址不是合法的 URL: {addr}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(format!("后端地址必须以 http:// 或 https:// 开头并包含主机: {addr}"));
    }
    Ok(addr.trim_end_matches('/').to_string())
}

/// 规范化子规则列表：逐条校验，并检查启用的子规则之间没有重复域名。
fn normalize_sub_rules(subs: &[SubRuleSpec]) -> Result<Vec<SubRuleSpec>, String> {
    let normalized = subs
        .iter()
        .map(|sub| normalize_sub(sub, false))
        .collect::<Result<Vec<_>, _>>()?;
    // 同一域名被两条启用的子规则同时声明时，匹配顺序会决定去向，属于配置错误，直接拒绝。
    let mut domains = HashSet::new();
    for sub in normalized.iter().filter(|sub| sub.enabled) {
        for domain in &sub.frontend_addrs {
            if !domains.insert(domain.clone()) {
                return Err(format!("前端地址“{domain}”在多条启用的子规则中重复"));
            }
        }
    }
    Ok(normalized)
}

/// 规范化单条子规则。`is_default` 为 true 时表示默认规则：忽略前端地址，后端可以为空。
///
/// 非默认子规则在启用时必须有前端地址与后端地址；停用的子规则允许暂时不完整。
fn normalize_sub(sub: &SubRuleSpec, is_default: bool) -> Result<SubRuleSpec, String> {
    let mut out = sub.clone();
    out.id = out.id.trim().to_string();
    out.name = trimmed_name(&out.name)?;
    out.group = out.group.trim().to_string();
    out.service_type = if out.service_type.trim().is_empty() {
        SERVICE_REVERSE_PROXY.to_string()
    } else {
        out.service_type.trim().to_string()
    };
    if out.service_type != SERVICE_REVERSE_PROXY {
        return Err(format!("不支持的服务类型: {}", out.service_type));
    }
    out.corazawaf = clean_corazawaf(&out.corazawaf);

    out.frontend_addrs = if is_default {
        Vec::new()
    } else {
        let domains = clean_list(&out.frontend_addrs)
            .into_iter()
            .map(|domain| domain.to_ascii_lowercase())
            .collect::<Vec<_>>();
        for domain in &domains {
            validate_domain(domain)?;
        }
        domains
    };
    out.backend_addrs = clean_list(&out.backend_addrs)
        .iter()
        .map(|addr| validate_backend(addr))
        .collect::<Result<Vec<_>, _>>()?;

    if out.enabled && !is_default {
        if out.frontend_addrs.is_empty() {
            return Err(format!("子规则“{}”未填写前端地址", display_name(&out)));
        }
        if out.backend_addrs.is_empty() {
            return Err(format!("子规则“{}”未填写后端地址", display_name(&out)));
        }
    }
    Ok(out)
}

/// 错误信息中用于标识子规则的名称：有名称用名称，否则用其首个前端地址。
fn display_name(sub: &SubRuleSpec) -> String {
    if !sub.name.is_empty() {
        sub.name.clone()
    } else {
        sub.frontend_addrs.first().cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一条可通过校验的基础规则，测试各用例在其上修改。
    fn valid_spec() -> RuleSpec {
        let mut spec = RuleSpec {
            listen_port: 16666,
            ..RuleSpec::default()
        };
        spec.sub_rules.push(SubRuleSpec {
            frontend_addrs: vec!["NAS.example.com".to_string()],
            backend_addrs: vec!["http://192.168.6.236:7050/".to_string()],
            ..SubRuleSpec::default()
        });
        spec
    }

    #[test]
    fn 规范化会转小写域名并去掉后端末尾斜杠() {
        let spec = valid_spec().normalized().expect("应当通过校验");
        assert_eq!(spec.sub_rules[0].frontend_addrs, vec!["nas.example.com"]);
        assert_eq!(spec.sub_rules[0].backend_addrs, vec!["http://192.168.6.236:7050"]);
    }

    #[test]
    fn 监听类型与端口必填() {
        let mut spec = valid_spec();
        spec.listen_ipv4 = false;
        assert!(spec.normalized().is_err(), "未选择监听类型应当拒绝");
        let mut spec = valid_spec();
        spec.listen_port = 0;
        assert!(spec.normalized().is_err(), "端口为 0 应当拒绝");
    }

    #[test]
    fn 监听地址的协议族必须已勾选() {
        let mut spec = valid_spec();
        spec.listen_addr = "::1".to_string();
        spec.listen_ipv6 = false;
        assert!(spec.normalized().is_err());
        spec.listen_ipv6 = true;
        assert!(spec.normalized().is_ok());
    }

    #[test]
    fn 禁用过滤时丢弃列表_启用时规范化网段() {
        let mut spec = valid_spec();
        spec.ip_filter_list = vec!["10.1.2.3".to_string()];
        assert!(spec.normalized().unwrap().ip_filter_list.is_empty());
        spec.ip_filter_mode = IpFilterSetting::Blacklist;
        spec.ip_filter_list = vec![" 10.0.0.0/8 ".to_string(), "bad".to_string()];
        assert!(spec.normalized().is_err(), "非法网段应当拒绝");
        spec.ip_filter_list = vec![" 10.1.2.3/32 ".to_string()];
        assert_eq!(spec.normalized().unwrap().ip_filter_list, vec!["10.1.2.3"]);
    }

    #[test]
    fn 域名格式与通配() {
        for bad in ["localhost", "a..b.com", "bad_name.com", "example.com:8080", "-x.com"] {
            let mut spec = valid_spec();
            spec.sub_rules[0].frontend_addrs = vec![bad.to_string()];
            assert!(spec.normalized().is_err(), "应当拒绝 {bad}");
        }
        let mut spec = valid_spec();
        spec.sub_rules[0].frontend_addrs = vec!["*.example.com".to_string()];
        assert!(spec.normalized().is_ok());
    }

    #[test]
    fn 后端地址必须是_http_或_https() {
        for bad in ["ftp://a.com", "192.168.1.2:8080", "http://", "not a url"] {
            let mut spec = valid_spec();
            spec.sub_rules[0].backend_addrs = vec![bad.to_string()];
            assert!(spec.normalized().is_err(), "应当拒绝 {bad}");
        }
    }

    #[test]
    fn 启用的子规则必须有前端与后端() {
        let mut spec = valid_spec();
        spec.sub_rules[0].backend_addrs.clear();
        assert!(spec.normalized().is_err());
        spec.sub_rules[0].enabled = false;
        assert!(spec.normalized().is_ok(), "停用的子规则允许不完整");
    }

    #[test]
    fn 启用的子规则之间域名不能重复() {
        let mut spec = valid_spec();
        let dup = spec.sub_rules[0].clone();
        spec.sub_rules.push(dup);
        assert!(spec.normalized().is_err());
    }

    #[test]
    fn 认证信息格式与密码不回显() {
        let mut spec = valid_spec();
        spec.auth_lines = vec!["alice".to_string()];
        let err = spec.normalized().unwrap_err();
        assert!(!err.contains("alice:"), "错误信息不应包含原文密码部分: {err}");
        spec.auth_lines = vec!["alice:secret".to_string()];
        assert!(spec.normalized().is_ok());
    }

    #[test]
    fn 请求头大小范围() {
        let mut spec = valid_spec();
        spec.max_header_kb = 31;
        assert!(spec.normalized().is_err());
        spec.max_header_kb = 10241;
        assert!(spec.normalized().is_err());
        spec.max_header_kb = 10240;
        assert!(spec.normalized().is_ok());
    }

    #[test]
    fn 通配域名只匹配子域名() {
        let sub = SubRuleSpec {
            frontend_addrs: vec!["*.example.com".to_string()],
            ..SubRuleSpec::default()
        };
        assert!(sub.matches_host("a.example.com"));
        assert!(sub.matches_host("a.b.example.com"));
        assert!(!sub.matches_host("example.com"));
        assert!(!sub.matches_host("xexample.com"));
    }

    #[test]
    fn 路由先匹配子规则再回退默认规则() {
        let mut spec = valid_spec().normalized().unwrap();
        assert!(spec.route("nas.example.com").is_some());
        assert!(spec.route("other.com").is_some_and(|sub| sub.id.is_empty()), "应回退到默认规则");
        spec.default_rule.enabled = false;
        assert!(spec.route("other.com").is_none(), "默认规则停用时无匹配");
    }
}
