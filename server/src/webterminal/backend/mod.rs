//! 终端后端：把一个连接（本机 shell、SSH、Telnet）转换为统一的“输入 / 输出”通道。
//!
//! 每个会话启动一个后台任务，任务通过两个 channel 与 WebSocket 处理函数通信：
//! - 输入：客户端的按键数据与窗口尺寸变化（[`Input`]）；
//! - 输出：连接建立事件、终端输出数据与结束原因（[`Event`]）。
//!
//! 输入通道的发送端被丢弃（客户端断开）时，后台任务会主动结束并释放资源：
//! 本机 shell 被杀掉，SSH 通道与连接被关闭，Telnet 套接字被关闭。

use std::time::Duration;

use tokio::sync::mpsc::{Receiver, Sender};

use super::model::{Connection, ConnectionKind};

pub mod local;
pub mod ssh;
pub mod telnet;

/// 建立远程连接（TCP、SSH 握手与认证）的超时时间。
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// 终端列数的取值范围，超出时按边界截断，防止异常尺寸导致后端分配过大。
pub const MIN_COLS: u16 = 1;
/// 终端列数上限。
pub const MAX_COLS: u16 = 1000;
/// 终端行数的取值范围下限。
pub const MIN_ROWS: u16 = 1;
/// 终端行数上限。
pub const MAX_ROWS: u16 = 500;

/// 客户端发给后端的输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// 键盘输入的原始字节，已由前端编码为 UTF-8。
    Data(Vec<u8>),
    /// 终端窗口尺寸变化，单位为字符列数与行数。
    Resize { cols: u16, rows: u16 },
}

/// 后端发给客户端的事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// 连接已建立，可以开始收发数据。
    Connected,
    /// 终端输出的原始字节。
    Data(Vec<u8>),
    /// 会话结束。`Some` 为失败原因（如无法连接、认证失败），`None` 为正常结束（如远端退出）。
    Closed(Option<String>),
}

/// 联通性检查中非交互执行测试命令的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    /// 退出码；命令超时或未正常结束时为 `None`。
    pub exit_status: Option<u32>,
    /// 标准输出与标准错误合并后的文本，已截断到 [`MAX_OUTPUT_CHARS`]。
    pub output: String,
}

/// 检查结果中保留的命令输出最大字符数，超出部分截断，避免接口响应过大。
pub const MAX_OUTPUT_CHARS: usize = 2000;

/// 去掉末尾空白并截断输出；超出上限时追加省略说明。
pub fn truncate_output(text: &str) -> String {
    let trimmed = text.trim_end();
    if trimmed.chars().count() <= MAX_OUTPUT_CHARS {
        return trimmed.to_string();
    }
    let head: String = trimmed.chars().take(MAX_OUTPUT_CHARS).collect();
    format!("{head}\n…（输出已截断）")
}

/// 启动一个后端任务。任务结束前一定会发送一个 [`Event::Closed`]，之后不再发送任何事件。
///
/// 调用方应保证 `cols` 与 `rows` 已经过 [`clamp_size`] 处理。
pub fn spawn(connection: Connection, cols: u16, rows: u16, input: Receiver<Input>, events: Sender<Event>) {
    tokio::spawn(async move {
        let reason = match connection.kind {
            ConnectionKind::Local => local::run(&connection.shell, cols, rows, input, events.clone()).await,
            ConnectionKind::Ssh => ssh::run(&connection, cols, rows, input, events.clone()).await,
            ConnectionKind::Telnet => telnet::run(&connection, cols, rows, input, events.clone()).await,
        };
        // 接收端已经关闭（客户端断开）时发送失败是正常情况，忽略即可。
        let _ = events.send(Event::Closed(reason)).await;
    });
}

/// 把客户端提交的窗口尺寸限制在合理范围内。
pub fn clamp_size(cols: u16, rows: u16) -> (u16, u16) {
    (cols.clamp(MIN_COLS, MAX_COLS), rows.clamp(MIN_ROWS, MAX_ROWS))
}
