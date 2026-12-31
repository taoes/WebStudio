//! Web 终端连接的联通性检查：ping、连接（含认证）与测试命令三步。
//!
//! 检查只在用户点击“检查”时发生，不影响已保存的配置，也不会留下长期会话。
//! 三步的含义：
//! - **ping**：ICMP 探测主机是否响应，仅供参考。很多服务器禁用 ICMP，ping 失败不代表无法连接；
//! - **连接**：SSH 为 TCP 连接加认证，Telnet 为 TCP 端口可达，本机终端为能否启动 shell；
//! - **测试命令**：认证成功后执行一条命令，退出码为 0 视为通过。Telnet 无法非交互执行，直接跳过。

use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use tokio::net::TcpStream;

use crate::webterminal::backend::{CONNECT_TIMEOUT, CommandOutcome, local, ssh};
use crate::webterminal::model::{Connection, ConnectionKind};

/// ping 的最长等待时间。ping 只是参考信息，不宜等待太久。
const PING_TIMEOUT: Duration = Duration::from_secs(5);

/// 单步检查的结果状态。序列化为 `ok`、`failed`、`skipped`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    /// 通过。
    Ok,
    /// 失败。
    Failed,
    /// 未执行（例如未设置测试命令，或前一步已失败）。
    Skipped,
}

/// 单步检查结果。
#[derive(Debug, Clone, Serialize)]
pub struct CheckStep {
    /// 状态。
    pub status: StepStatus,
    /// 面向用户的说明。
    pub message: String,
    /// ping 往返耗时（毫秒），仅 ping 成功时有值。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<f64>,
    /// 测试命令的退出码，仅测试命令执行完成时有值。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_status: Option<u32>,
    /// 测试命令的输出，已截断。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

/// 联通性检查的完整报告。
#[derive(Debug, Clone, Serialize)]
pub struct CheckReport {
    /// 整体是否通过：连接成功，且测试命令（若设置）没有失败。ping 失败不计入整体结果。
    pub ok: bool,
    /// ping 检查。
    pub ping: CheckStep,
    /// 连接检查（SSH 含认证，Telnet 为端口可达，本机终端为能否启动 shell）。
    pub connect: CheckStep,
    /// 测试命令检查。
    pub command: CheckStep,
}

/// 对一个连接执行完整的联通性检查。
///
/// 连接参数可以是已保存的连接，也可以是尚未保存的表单内容；调用方负责传入正确的敏感字段。
pub async fn run(connection: &Connection) -> CheckReport {
    let ping = match connection.kind {
        ConnectionKind::Local => step(StepStatus::Skipped, "本机终端不需要 ping"),
        _ => ping(&connection.host).await,
    };
    let (connect, command) = match connection.kind {
        ConnectionKind::Local => check_local(connection).await,
        ConnectionKind::Ssh => check_ssh(connection).await,
        ConnectionKind::Telnet => check_telnet(connection).await,
    };
    CheckReport {
        ok: connect.status == StepStatus::Ok && command.status != StepStatus::Failed,
        ping,
        connect,
        command,
    }
}

/// 本机终端：能启动 shell 即为连接成功；测试命令在同一 shell 中执行。
async fn check_local(connection: &Connection) -> (CheckStep, CheckStep) {
    // 退出码为 0 的空命令只验证 shell 能否启动，不做任何实际操作。
    let probe = local::run_command(&connection.shell, "exit 0").await;
    if probe.exit_status != Some(0) {
        let message = format!("无法启动本机 shell：{}", probe.output);
        return (step(StepStatus::Failed, message), skipped_after_failure());
    }
    let connect = step(StepStatus::Ok, "本机 shell 可以启动");
    let command = match non_empty(&connection.test_command) {
        Some(command) => command_step(local::run_command(&connection.shell, command).await),
        None => step(StepStatus::Skipped, NO_COMMAND),
    };
    (connect, command)
}

/// SSH：TCP 连接加认证；认证成功后执行测试命令。
async fn check_ssh(connection: &Connection) -> (CheckStep, CheckStep) {
    match ssh::probe(connection, non_empty(&connection.test_command)).await {
        Ok(Some(outcome)) => (step(StepStatus::Ok, "SSH 连接与认证成功"), command_step(outcome)),
        Ok(None) => (step(StepStatus::Ok, "SSH 连接与认证成功"), step(StepStatus::Skipped, NO_COMMAND)),
        Err(reason) => (step(StepStatus::Failed, reason), skipped_after_failure()),
    }
}

/// Telnet：只检查 TCP 端口是否可达。登录需要用户在终端中输入，无法在后台自动完成，也不执行测试命令。
async fn check_telnet(connection: &Connection) -> (CheckStep, CheckStep) {
    let target = format!("{}:{}", connection.host, connection.port);
    let connect = match tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((connection.host.as_str(), connection.port)),
    )
    .await
    {
        Ok(Ok(_stream)) => step(StepStatus::Ok, format!("端口 {target} 可以连接（登录需在终端中完成）")),
        Ok(Err(err)) => return (step(StepStatus::Failed, format!("无法连接到 {target}：{err}")), skipped_after_failure()),
        Err(_) => return (step(StepStatus::Failed, format!("连接 {target} 超时")), skipped_after_failure()),
    };
    let command = match non_empty(&connection.test_command) {
        Some(_) => step(StepStatus::Skipped, "Telnet 无法非交互执行测试命令，仅检查端口"),
        None => step(StepStatus::Skipped, NO_COMMAND),
    };
    (connect, command)
}

/// 执行 ping。主机名前的 `--` 防止主机被当作 ping 的选项解析（主机已在保存时校验，这里再加一层保护）。
async fn ping(host: &str) -> CheckStep {
    // IPv6 字面量在配置中带方括号，ping 需要去掉。
    let target = host.trim_start_matches('[').trim_end_matches(']');
    let mut process = tokio::process::Command::new("ping");
    process
        .args(["-c", "1", "--", target])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    match tokio::time::timeout(PING_TIMEOUT, process.output()).await {
        Ok(Ok(output)) if output.status.success() => {
            let latency = parse_latency(&String::from_utf8_lossy(&output.stdout));
            CheckStep {
                status: StepStatus::Ok,
                message: "ping 通".to_string(),
                latency_ms: latency,
                exit_status: None,
                output: None,
            }
        }
        Ok(Ok(_)) => step(StepStatus::Failed, PING_NO_REPLY),
        Ok(Err(err)) => step(StepStatus::Failed, format!("无法执行 ping：{err}")),
        Err(_) => step(StepStatus::Failed, "ping 超时。服务器可能禁用了 ICMP，不影响连接检查"),
    }
}

/// 从 ping 输出中取出 `time=12.3 ms` 的耗时。macOS 与 Linux 的输出格式都包含这一段。
fn parse_latency(text: &str) -> Option<f64> {
    let start = text.find("time=")? + "time=".len();
    let value: String = text[start..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    value.parse::<f64>().ok().map(|ms| (ms * 10.0).round() / 10.0)
}

/// ping 无响应时的说明。ICMP 常被禁用，所以特别提示它不代表连接失败。
const PING_NO_REPLY: &str = "ping 无响应。服务器可能禁用了 ICMP，不影响连接检查";
/// 未设置测试命令时的说明。
const NO_COMMAND: &str = "未设置测试命令";

/// 去掉首尾空白后为空则视为未设置。
fn non_empty(command: &str) -> Option<&str> {
    let trimmed = command.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// 连接失败时，测试命令不再执行。
fn skipped_after_failure() -> CheckStep {
    step(StepStatus::Skipped, "连接失败，未执行测试命令")
}

/// 把命令执行结果转换为检查步骤：退出码为 0 才算通过。
fn command_step(outcome: CommandOutcome) -> CheckStep {
    let (status, message) = match outcome.exit_status {
        Some(0) => (StepStatus::Ok, "测试命令执行成功（退出码 0）".to_string()),
        Some(code) => (StepStatus::Failed, format!("测试命令退出码为 {code}")),
        None => (StepStatus::Failed, "测试命令未正常结束".to_string()),
    };
    CheckStep {
        status,
        message,
        latency_ms: None,
        exit_status: outcome.exit_status,
        output: Some(outcome.output).filter(|output| !output.is_empty()),
    }
}

/// 构造只有状态与说明的检查步骤。
fn step(status: StepStatus, message: impl Into<String>) -> CheckStep {
    CheckStep {
        status,
        message: message.into(),
        latency_ms: None,
        exit_status: None,
        output: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// macOS 与 Linux 的 ping 输出都包含 `time=…ms`，耗时保留一位小数。
    #[test]
    fn parses_latency_from_both_ping_formats() {
        assert_eq!(parse_latency("64 bytes from 10.0.0.1: icmp_seq=0 ttl=64 time=12.345 ms"), Some(12.3));
        assert_eq!(parse_latency("64 bytes from 10.0.0.1: icmp_seq=1 ttl=64 time=0.8 ms"), Some(0.8));
        assert_eq!(parse_latency("no reply line"), None);
    }

    /// 只有退出码为 0 才算通过；其他退出码与未正常结束都算失败，并保留输出。
    #[test]
    fn maps_command_exit_status_to_step_status() {
        let ok = command_step(CommandOutcome { exit_status: Some(0), output: "hi".into() });
        assert_eq!(ok.status, StepStatus::Ok);
        assert_eq!(ok.output.as_deref(), Some("hi"));

        let failed = command_step(CommandOutcome { exit_status: Some(2), output: String::new() });
        assert_eq!(failed.status, StepStatus::Failed);
        assert_eq!(failed.output, None);

        let unknown = command_step(CommandOutcome { exit_status: None, output: "超时".into() });
        assert_eq!(unknown.status, StepStatus::Failed);
    }

    /// 空白命令视为未设置。
    #[test]
    fn blank_command_counts_as_unset() {
        assert_eq!(non_empty("   "), None);
        assert_eq!(non_empty(" uptime "), Some("uptime"));
    }
}
