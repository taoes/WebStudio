//! 本机终端：在服务进程所在的机器上通过伪终端（PTY）启动一个 shell。
//!
//! 安全说明：shell 以服务进程的用户身份运行，等同于拥有该用户的命令行权限。
//! 因此所有相关接口都必须先登录，且只应在可信网络中开放。

use std::io::{ErrorKind, Read, Write};
use std::process::Stdio;
use std::time::Duration;

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::mpsc::{Receiver, Sender};

use super::{CommandOutcome, Event, Input, truncate_output};

/// 联通性检查中执行测试命令的最长时间。
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);

/// 未指定 shell 且环境变量 `SHELL` 也不存在时使用的兜底 shell。
const FALLBACK_SHELL: &str = "/bin/sh";
/// 读取终端输出时的缓冲区大小。
const READ_BUF_SIZE: usize = 8192;
/// shell 结束后等待输出读取线程收尾的最长时间。
/// 子进程可能把 PTY 交给后台进程持有，读取端不一定能收到 EOF，因此必须设置上限。
const READER_WAIT: Duration = Duration::from_secs(2);

/// 运行本机终端，直到 shell 退出或客户端断开。返回 `None` 表示正常结束，`Some` 为失败原因。
pub async fn run(
    shell: &str,
    cols: u16,
    rows: u16,
    mut input: Receiver<Input>,
    events: Sender<Event>,
) -> Option<String> {
    let pair = match native_pty_system().openpty(pty_size(cols, rows)) {
        Ok(pair) => pair,
        Err(err) => return Some(format!("无法创建伪终端：{err}")),
    };

    let mut command = CommandBuilder::new(resolve_shell(shell));
    command.env("TERM", "xterm-256color");
    // 工作目录取用户主目录，便于直接执行命令；取不到时沿用服务进程的当前目录。
    if let Some(home) = std::env::var_os("HOME") {
        command.cwd(home);
    }
    let mut child = match pair.slave.spawn_command(command) {
        Ok(child) => child,
        Err(err) => return Some(format!("无法启动 shell：{err}")),
    };
    // 子进程已经持有从端（slave）。本进程保留的副本会让读取端收不到 EOF，必须释放。
    drop(pair.slave);

    let reader = match pair.master.try_clone_reader() {
        Ok(reader) => reader,
        Err(err) => return Some(format!("无法读取终端输出：{err}")),
    };
    let writer = match pair.master.take_writer() {
        Ok(writer) => writer,
        Err(err) => return Some(format!("无法写入终端输入：{err}")),
    };
    let mut killer = child.clone_killer();
    let master = pair.master;

    if events.send(Event::Connected).await.is_err() {
        let _ = killer.kill();
        return None;
    }

    // 输出：阻塞读取放到专用线程，避免占用异步运行时的工作线程。
    let output_events = events.clone();
    let reader_task = tokio::task::spawn_blocking(move || pump_output(reader, output_events));
    // 输入：写入同样是阻塞操作，交给一个专用线程按顺序写入。
    let (write_tx, write_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let _writer_task = tokio::task::spawn_blocking(move || pump_input(writer, write_rx));
    // 等待子进程退出，退出后主循环结束。
    let mut exit_task = tokio::task::spawn_blocking(move || {
        let _ = child.wait();
    });

    loop {
        tokio::select! {
            message = input.recv() => match message {
                Some(Input::Data(bytes)) => {
                    if write_tx.send(bytes).is_err() {
                        break;
                    }
                }
                Some(Input::Resize { cols, rows }) => {
                    // 调整尺寸失败只影响显示，不影响会话，因此忽略错误。
                    let _ = master.resize(pty_size(cols, rows));
                }
                // 客户端已断开：结束 shell。
                None => break,
            },
            // shell 自己退出（例如执行了 exit）。
            _ = &mut exit_task => break,
        }
    }

    // 无论因何结束，都确保子进程不再运行。进程已退出时杀进程会失败，忽略即可。
    let _ = killer.kill();
    drop(write_tx);
    // 关闭主端，让读取线程尽快退出。
    drop(master);
    let _ = tokio::time::timeout(READER_WAIT, reader_task).await;
    None
}

/// 非交互执行一条测试命令（联通性检查用）：以 `shell -c <命令>` 运行，工作目录为用户主目录。
/// 超时后子进程会被结束（`kill_on_drop`），不会遗留在后台。
pub async fn run_command(shell: &str, command: &str) -> CommandOutcome {
    let mut process = tokio::process::Command::new(resolve_shell(shell));
    process.arg("-c").arg(command).stdin(Stdio::null()).kill_on_drop(true);
    if let Some(home) = std::env::var_os("HOME") {
        process.current_dir(home);
    }
    match tokio::time::timeout(COMMAND_TIMEOUT, process.output()).await {
        Ok(Ok(output)) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            CommandOutcome {
                exit_status: output.status.code().map(|code| code as u32),
                output: truncate_output(&text),
            }
        }
        Ok(Err(err)) => CommandOutcome {
            exit_status: None,
            output: format!("无法执行命令：{err}"),
        },
        Err(_) => CommandOutcome {
            exit_status: None,
            output: "命令执行超时".to_string(),
        },
    }
}

/// 把终端尺寸转换为 PTY 尺寸（像素尺寸不使用，置 0）。
fn pty_size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// 决定使用的 shell：连接中指定的优先，其次 `$SHELL`，最后 `/bin/sh`。
fn resolve_shell(configured: &str) -> String {
    let configured = configured.trim();
    if !configured.is_empty() {
        return configured.to_string();
    }
    std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.trim().is_empty())
        .unwrap_or_else(|| FALLBACK_SHELL.to_string())
}

/// 持续读取 PTY 输出并转发给事件通道，直到读取结束或接收端关闭。
fn pump_output(mut reader: Box<dyn Read + Send>, events: Sender<Event>) {
    let mut buf = vec![0u8; READ_BUF_SIZE];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if events.blocking_send(Event::Data(buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

/// 按顺序把输入字节写入 PTY，直到通道关闭或写入失败。
fn pump_input(mut writer: Box<dyn Write + Send>, rx: std::sync::mpsc::Receiver<Vec<u8>>) {
    while let Ok(bytes) = rx.recv() {
        if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
            break;
        }
    }
}
