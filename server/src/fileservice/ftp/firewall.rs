//! FTP 防火墙自动放行：通过 iptables / ip6tables 放行控制端口与被动端口段。
//!
//! 仅支持 Linux 上的 iptables 与 ip6tables；nftables 环境与其他系统需要手动放行，
//! 失败时只记录原因，不影响 FTP 服务本身启动。
//!
//! 规则带固定注释 [`RULE_COMMENT`]，并且只删除本次新增的规则，
//! 已存在的同样规则（例如管理员手动添加的）不会被记录，也不会在停止服务时被删除。

use std::process::Command;

/// 规则注释，便于管理员在 `iptables -L` 中识别。
pub const RULE_COMMENT: &str = "webstudio-ftp";

/// 本次新增的一条放行规则，停止服务时据此删除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedRule {
    /// 使用的命令，`iptables` 或 `ip6tables`。
    pub binary: String,
    /// 端口规格，单端口如 `12121`，端口段如 `12122:12132`。
    pub spec: String,
}

/// 需要放行的端口计划。
#[derive(Debug, Clone)]
pub struct Plan {
    /// IP 版本：`dual`、`ipv4` 或 `ipv6`。
    pub ip_version: String,
    /// 控制端口。
    pub port: u16,
    /// 被动端口起始（含）。
    pub passive_start: u16,
    /// 被动端口结束（含）。
    pub passive_end: u16,
}

/// 按计划放行端口。返回本次新增的规则；任一步失败会回滚已新增的规则并返回错误原因。
pub fn open(plan: &Plan) -> Result<Vec<AppliedRule>, String> {
    if !cfg!(target_os = "linux") {
        return Err("当前系统不支持自动放行，请手动放行控制端口与被动端口段".to_string());
    }
    let passive = if plan.passive_start == plan.passive_end {
        plan.passive_start.to_string()
    } else {
        format!("{}:{}", plan.passive_start, plan.passive_end)
    };
    let specs = [plan.port.to_string(), passive];
    let mut applied: Vec<AppliedRule> = Vec::new();
    for binary in binaries(&plan.ip_version) {
        for spec in &specs {
            match add_rule(binary, spec) {
                Ok(Some(rule)) => applied.push(rule),
                Ok(None) => {}
                Err(message) => {
                    close(&applied);
                    return Err(message);
                }
            }
        }
    }
    Ok(applied)
}

/// 删除本次新增的规则。删除失败只记日志，不阻止停止流程。
pub fn close(rules: &[AppliedRule]) {
    for rule in rules {
        let mut args = vec!["-D".to_string(), "INPUT".to_string()];
        args.extend(rule_args(&rule.spec));
        if let Err(message) = run(&rule.binary, &args) {
            tracing::warn!(binary = %rule.binary, spec = %rule.spec, error = %message, "删除 FTP 防火墙规则失败，请手动检查");
        }
    }
}

/// 按 IP 版本选择要操作的命令。
fn binaries(ip_version: &str) -> Vec<&'static str> {
    match ip_version {
        "ipv4" => vec!["iptables"],
        "ipv6" => vec!["ip6tables"],
        _ => vec!["iptables", "ip6tables"],
    }
}

/// 若规则已存在则返回 None；否则新增并返回记录。
fn add_rule(binary: &'static str, spec: &str) -> Result<Option<AppliedRule>, String> {
    let mut check = vec!["-C".to_string(), "INPUT".to_string()];
    check.extend(rule_args(spec));
    if run(binary, &check).is_ok() {
        return Ok(None);
    }
    let mut insert = vec!["-I".to_string(), "INPUT".to_string()];
    insert.extend(rule_args(spec));
    run(binary, &insert)?;
    Ok(Some(AppliedRule {
        binary: binary.to_string(),
        spec: spec.to_string(),
    }))
}

/// 单条规则的匹配与动作部分。
fn rule_args(spec: &str) -> Vec<String> {
    vec![
        "-p".to_string(),
        "tcp".to_string(),
        "--dport".to_string(),
        spec.to_string(),
        "-m".to_string(),
        "comment".to_string(),
        "--comment".to_string(),
        RULE_COMMENT.to_string(),
        "-j".to_string(),
        "ACCEPT".to_string(),
    ]
}

/// 执行命令，成功返回 Ok；命令不存在或返回非零时返回包含 stderr 的错误。
fn run(binary: &str, args: &[String]) -> Result<(), String> {
    let output = Command::new(binary)
        .args(args)
        .output()
        .map_err(|err| format!("无法执行 {binary}（{err}），请手动放行端口"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(format!("{binary} 执行失败，请手动放行端口: {stderr}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 双栈同时操作_iptables_与_ip6tables() {
        assert_eq!(binaries("dual"), vec!["iptables", "ip6tables"]);
        assert_eq!(binaries("ipv4"), vec!["iptables"]);
        assert_eq!(binaries("ipv6"), vec!["ip6tables"]);
    }

    #[test]
    fn 规则带固定注释便于识别() {
        let args = rule_args("12122:12132");
        assert!(args.windows(2).any(|pair| pair == ["--comment", RULE_COMMENT]));
        assert!(args.windows(2).any(|pair| pair == ["--dport", "12122:12132"]));
    }
}
