//! Telnet 远程终端：建立 TCP 连接，并处理 Telnet 协议的选项协商（RFC 854 与若干扩展）。
//!
//! 协商策略：
//! - 服务器要求 ECHO、SGA（禁止行缓冲）时同意，便于逐字符交互；
//! - 支持 NAWS（窗口尺寸）与 TTYPE（终端类型，回复 `xterm-256color`）；
//! - 其他选项一律拒绝，保持最简单的 NVT 行为。
//!
//! 登录名与密码由用户在终端里自行输入，本模块不保存也不自动填写 Telnet 凭据。
//! Telnet 不加密，流量（包括密码）在网络上是明文，只应在可信网络中使用。

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{Receiver, Sender};

use super::{CONNECT_TIMEOUT, Event, Input};
use crate::webterminal::model::Connection;

/// 读取远端数据的缓冲区大小。
const READ_BUF_SIZE: usize = 8192;

// Telnet 命令字节（RFC 854）。
const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

// 选项代码。
/// 回显（RFC 857）。
const OPT_ECHO: u8 = 1;
/// 禁止继续进行（RFC 858）。
const OPT_SGA: u8 = 3;
/// 终端类型（RFC 1091）。
const OPT_TTYPE: u8 = 24;
/// 窗口尺寸（RFC 1073）。
const OPT_NAWS: u8 = 31;

/// TTYPE 子协商中的命令：IS 与 SEND。
const TTYPE_IS: u8 = 0;
const TTYPE_SEND: u8 = 1;
/// 回复给服务器的终端类型名称。
const TERMINAL_TYPE: &[u8] = b"xterm-256color";

/// 运行 Telnet 终端，直到远端断开或客户端断开。返回 `None` 表示正常结束，`Some` 为失败原因。
pub async fn run(
    connection: &Connection,
    cols: u16,
    rows: u16,
    mut input: Receiver<Input>,
    events: Sender<Event>,
) -> Option<String> {
    let target = format!("{}:{}", connection.host, connection.port);
    let stream = match tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((connection.host.as_str(), connection.port)),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        Ok(Err(err)) => return Some(format!("无法连接到 {target}：{err}")),
        Err(_) => return Some(format!("连接 {target} 超时")),
    };
    // 保持交互延迟低：关闭 Nagle 算法，每个按键尽快发出。失败不影响会话。
    let _ = stream.set_nodelay(true);

    if events.send(Event::Connected).await.is_err() {
        return None;
    }

    let (mut reader, mut writer) = stream.into_split();
    let mut parser = Parser::new(cols, rows);
    let mut buf = vec![0u8; READ_BUF_SIZE];
    let reason = loop {
        tokio::select! {
            read = reader.read(&mut buf) => match read {
                // 远端关闭连接。
                Ok(0) => break None,
                Ok(n) => {
                    let output = parser.feed(&buf[..n]);
                    if !output.replies.is_empty() && writer.write_all(&output.replies).await.is_err() {
                        break None;
                    }
                    if !output.data.is_empty() && events.send(Event::Data(output.data)).await.is_err() {
                        break None;
                    }
                }
                Err(err) => break Some(format!("连接已断开：{err}")),
            },
            message = input.recv() => match message {
                Some(Input::Data(bytes)) => {
                    // 数据中的 0xFF 字节必须转义为 IAC IAC，否则会被当成命令。
                    if writer.write_all(&escape_iac(&bytes)).await.is_err() {
                        break None;
                    }
                }
                Some(Input::Resize { cols, rows }) => {
                    let packet = parser.resize(cols, rows);
                    if !packet.is_empty() && writer.write_all(&packet).await.is_err() {
                        break None;
                    }
                }
                None => break None,
            },
        }
    };
    let _ = writer.shutdown().await;
    reason
}

/// 把数据中的 0xFF 转义为 `IAC IAC`。
fn escape_iac(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &byte in data {
        out.push(byte);
        if byte == IAC {
            out.push(IAC);
        }
    }
    out
}

/// 一次解析的结果：给终端显示的数据，以及需要回复给服务器的协商字节。
struct Output {
    /// 去掉协商命令后的终端数据。
    data: Vec<u8>,
    /// 需要发送给服务器的协商回复。
    replies: Vec<u8>,
}

/// Telnet 输入状态机。数据可能被任意切分到多次读取中，因此需要保留解析状态。
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// 普通数据。
    Data,
    /// 刚读到 IAC，等待命令字节。
    Iac,
    /// 读到 WILL、WONT、DO、DONT，等待选项代码。
    Negotiate(u8),
    /// 子协商内容（IAC SB ... IAC SE）。
    Sub,
    /// 子协商内读到 IAC，等待 SE 或转义的 IAC。
    SubIac,
}

/// Telnet 解析器：拆出终端数据，并生成协商回复。
struct Parser {
    /// 当前状态。
    state: State,
    /// 子协商的累积内容。
    sub: Vec<u8>,
    /// 服务器是否已同意 NAWS。同意后窗口尺寸变化才需要发送。
    naws: bool,
    /// 当前终端列数，用于 NAWS 回复。
    cols: u16,
    /// 当前终端行数，用于 NAWS 回复。
    rows: u16,
}

impl Parser {
    /// 新建解析器，记录初始终端尺寸。
    fn new(cols: u16, rows: u16) -> Self {
        Self {
            state: State::Data,
            sub: Vec::new(),
            naws: false,
            cols,
            rows,
        }
    }

    /// 更新终端尺寸。服务器已同意 NAWS 时返回需要发送的数据包，否则返回空。
    fn resize(&mut self, cols: u16, rows: u16) -> Vec<u8> {
        self.cols = cols;
        self.rows = rows;
        if self.naws { naws_packet(cols, rows) } else { Vec::new() }
    }

    /// 解析一段从服务器读到的字节。
    fn feed(&mut self, input: &[u8]) -> Output {
        let mut output = Output {
            data: Vec::with_capacity(input.len()),
            replies: Vec::new(),
        };
        for &byte in input {
            self.state = match self.state {
                State::Data => {
                    if byte == IAC {
                        State::Iac
                    } else {
                        output.data.push(byte);
                        State::Data
                    }
                }
                State::Iac => match byte {
                    // IAC IAC 表示一个真正的 0xFF 数据字节。
                    IAC => {
                        output.data.push(IAC);
                        State::Data
                    }
                    WILL | WONT | DO | DONT => State::Negotiate(byte),
                    SB => {
                        self.sub.clear();
                        State::Sub
                    }
                    // 其他两字节命令（如 NOP、GA）对终端显示没有影响，忽略。
                    _ => State::Data,
                },
                State::Negotiate(command) => {
                    self.negotiate(command, byte, &mut output.replies);
                    State::Data
                }
                State::Sub => {
                    if byte == IAC {
                        State::SubIac
                    } else {
                        self.sub.push(byte);
                        State::Sub
                    }
                }
                State::SubIac => match byte {
                    SE => {
                        self.subnegotiate(&mut output.replies);
                        State::Data
                    }
                    IAC => {
                        self.sub.push(IAC);
                        State::Sub
                    }
                    // 子协商中出现其他命令，视为协议错误，放弃本次子协商。
                    _ => State::Data,
                },
            };
        }
        output
    }

    /// 处理 WILL、WONT、DO、DONT 协商，决定同意还是拒绝。
    fn negotiate(&mut self, command: u8, option: u8, replies: &mut Vec<u8>) {
        match command {
            // 服务器请求我们启用某选项。
            DO => match option {
                OPT_NAWS => {
                    self.naws = true;
                    replies.extend_from_slice(&[IAC, WILL, OPT_NAWS]);
                    replies.extend(naws_packet(self.cols, self.rows));
                }
                OPT_TTYPE => replies.extend_from_slice(&[IAC, WILL, OPT_TTYPE]),
                _ => replies.extend_from_slice(&[IAC, WONT, option]),
            },
            // 服务器声明它将启用某选项，我们只接受回显与禁止行缓冲。
            WILL => match option {
                OPT_ECHO | OPT_SGA => replies.extend_from_slice(&[IAC, DO, option]),
                _ => replies.extend_from_slice(&[IAC, DONT, option]),
            },
            // 服务器的 WONT、DONT 只表示它不再使用某选项，无需回复。
            _ => {}
        }
    }

    /// 处理完整的子协商内容。目前只需要回应终端类型请求。
    fn subnegotiate(&mut self, replies: &mut Vec<u8>) {
        if self.sub.first() == Some(&OPT_TTYPE) && self.sub.get(1) == Some(&TTYPE_SEND) {
            replies.extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_IS]);
            replies.extend_from_slice(TERMINAL_TYPE);
            replies.extend_from_slice(&[IAC, SE]);
        }
        self.sub.clear();
    }
}

/// 生成 NAWS 子协商数据包：`IAC SB NAWS <列宽 2 字节> <行高 2 字节> IAC SE`，数值中的 0xFF 需要转义。
fn naws_packet(cols: u16, rows: u16) -> Vec<u8> {
    let [cols_hi, cols_lo] = cols.to_be_bytes();
    let [rows_hi, rows_lo] = rows.to_be_bytes();
    let mut packet = vec![IAC, SB, OPT_NAWS];
    packet.extend(escape_iac(&[cols_hi, cols_lo, rows_hi, rows_lo]));
    packet.extend_from_slice(&[IAC, SE]);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 普通文本原样输出，协商命令被拆出且不进入终端数据。
    #[test]
    fn strips_negotiation_and_keeps_text() {
        let mut parser = Parser::new(80, 24);
        let out = parser.feed(&[b'l', b'o', b'g', IAC, WILL, OPT_ECHO, b'i', b'n']);
        assert_eq!(out.data, b"login");
        assert_eq!(out.replies, vec![IAC, DO, OPT_ECHO]);
    }

    /// 协商命令可以跨越两次读取，状态不会丢失。
    #[test]
    fn handles_command_split_across_reads() {
        let mut parser = Parser::new(80, 24);
        let first = parser.feed(&[b'a', IAC]);
        let second = parser.feed(&[DO, OPT_TTYPE, b'b']);
        assert_eq!(first.data, b"a");
        assert_eq!(second.data, b"b");
        assert_eq!(second.replies, vec![IAC, WILL, OPT_TTYPE]);
    }

    /// IAC IAC 还原为单个 0xFF 数据字节。
    #[test]
    fn unescapes_iac_data() {
        let mut parser = Parser::new(80, 24);
        let out = parser.feed(&[IAC, IAC, b'x']);
        assert_eq!(out.data, vec![IAC, b'x']);
    }

    /// 服务器请求 NAWS 时同意并立即发送当前尺寸，之后尺寸变化才会再次发送。
    #[test]
    fn naws_is_sent_after_agreement() {
        let mut parser = Parser::new(100, 30);
        assert!(parser.resize(120, 40).is_empty());
        let out = parser.feed(&[IAC, DO, OPT_NAWS]);
        assert_eq!(out.replies[..3], [IAC, WILL, OPT_NAWS]);
        assert_eq!(parser.resize(120, 40), naws_packet(120, 40));
    }

    /// 终端类型子协商：服务器发送 SEND 时回复 IS xterm-256color。
    #[test]
    fn answers_terminal_type_request() {
        let mut parser = Parser::new(80, 24);
        let out = parser.feed(&[IAC, SB, OPT_TTYPE, TTYPE_SEND, IAC, SE]);
        let mut expected = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        expected.extend_from_slice(TERMINAL_TYPE);
        expected.extend_from_slice(&[IAC, SE]);
        assert_eq!(out.replies, expected);
    }

    /// 发送数据时 0xFF 需要转义。
    #[test]
    fn escapes_outgoing_iac() {
        assert_eq!(escape_iac(&[1, IAC, 2]), vec![1, IAC, IAC, 2]);
    }
}
