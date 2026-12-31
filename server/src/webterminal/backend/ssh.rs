//! SSH 远程终端：使用 russh 建立连接，认证后申请伪终端并启动登录 shell。
//!
//! 安全说明：当前版本**不校验服务器主机密钥**（见 [`ClientHandler::check_server_key`]），
//! 与未配置 known_hosts 的常见 Web SSH 工具一样，存在中间人攻击的风险；
//! 后续若需要，可在此处加入指纹记录与比对。

use std::sync::Arc;
use std::time::Duration;

use russh::client::{self, AuthResult, Config, Handle};
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key};
use russh::{ChannelMsg, Disconnect};
use tokio::sync::mpsc::{Receiver, Sender};
use tokio::time::Instant;

use super::{CONNECT_TIMEOUT, CommandOutcome, Event, Input, truncate_output};
use crate::webterminal::model::{AuthMethod, Connection};

/// 远端终端类型，声明为支持 256 色的 xterm，与前端 xterm.js 保持一致。
const TERM_TYPE: &str = "xterm-256color";
/// 保活失败多少次后判定连接断开。
const KEEPALIVE_MAX: usize = 3;
/// 联通性检查中执行测试命令的最长时间。
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);

/// russh 客户端回调。
struct ClientHandler;

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    /// 服务器主机密钥的回调。当前直接放行，见模块文档的安全说明。
    async fn check_server_key(&mut self, _server_key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

/// 运行 SSH 终端，直到远端会话结束或客户端断开。返回 `None` 表示正常结束，`Some` 为失败原因。
pub async fn run(
    connection: &Connection,
    cols: u16,
    rows: u16,
    mut input: Receiver<Input>,
    events: Sender<Event>,
) -> Option<String> {
    let handle = match open_session(connection).await {
        Ok(handle) => handle,
        Err(reason) => return Some(reason),
    };

    let channel = match handle.channel_open_session().await {
        Ok(channel) => channel,
        Err(err) => return Some(format!("无法打开会话通道：{err}")),
    };
    if let Err(err) = channel
        .request_pty(false, TERM_TYPE, u32::from(cols), u32::from(rows), 0, 0, &[])
        .await
    {
        return Some(format!("无法申请伪终端：{err}"));
    }
    if let Err(err) = channel.request_shell(false).await {
        return Some(format!("无法启动远程 shell：{err}"));
    }

    if events.send(Event::Connected).await.is_err() {
        let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
        return None;
    }

    // 读写分离：读取端等待远端输出，写入端负责按键与窗口尺寸，两者在同一个 select 中轮询。
    let (mut read_half, write_half) = channel.split();
    let reason = loop {
        tokio::select! {
            message = input.recv() => match message {
                Some(Input::Data(bytes)) => {
                    if write_half.data_bytes(bytes).await.is_err() {
                        break Some("连接已断开".to_string());
                    }
                }
                Some(Input::Resize { cols, rows }) => {
                    let _ = write_half.window_change(u32::from(cols), u32::from(rows), 0, 0).await;
                }
                // 客户端已断开：结束远端会话。
                None => break None,
            },
            message = read_half.wait() => match message {
                Some(ChannelMsg::Data { data }) => {
                    if events.send(Event::Data(data.to_vec())).await.is_err() {
                        break None;
                    }
                }
                Some(ChannelMsg::ExtendedData { data, .. }) => {
                    if events.send(Event::Data(data.to_vec())).await.is_err() {
                        break None;
                    }
                }
                // 远端结束（EOF、关闭通道）或通道已不存在：正常结束。
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break None,
                // 退出码、窗口调整等其他消息对终端显示没有影响，忽略。
                Some(_) => {}
            },
        }
    };

    let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
    reason
}

/// 建立 SSH 连接并完成认证。失败时返回面向用户的原因，底层连接已被断开。
///
/// 终端会话与联通性检查共用这一段逻辑，保证两者对“能否登录”的判断一致。
async fn open_session(connection: &Connection) -> Result<Handle<ClientHandler>, String> {
    let target = format!("{}:{}", connection.host, connection.port);
    // Config 不是穷举结构体，不能用结构体字面量构造，只能先取缺省值再逐项设置。
    // 保活间隔为 0 时关闭保活；否则按间隔发送心跳，连续失败超过上限则断开。
    let mut config = Config::default();
    config.keepalive_interval =
        (connection.keepalive_secs > 0).then(|| Duration::from_secs(u64::from(connection.keepalive_secs)));
    config.keepalive_max = KEEPALIVE_MAX;
    let config = Arc::new(config);

    let address = (connection.host.as_str(), connection.port);
    let mut handle = match tokio::time::timeout(CONNECT_TIMEOUT, client::connect(config, address, ClientHandler)).await {
        Ok(Ok(handle)) => handle,
        Ok(Err(err)) => return Err(format!("无法连接到 {target}：{err}")),
        Err(_) => return Err(format!("连接 {target} 超时")),
    };

    if let Err(reason) = authenticate(&mut handle, connection).await {
        let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
        return Err(reason);
    }
    Ok(handle)
}

/// 联通性检查：建立连接并认证，认证成功后可选执行一条测试命令。
///
/// 返回值含义：
/// - `Err`：连接或认证失败，内容为面向用户的原因；
/// - `Ok(None)`：认证成功，未提供测试命令；
/// - `Ok(Some(outcome))`：认证成功并执行了测试命令。
pub async fn probe(connection: &Connection, command: Option<&str>) -> Result<Option<CommandOutcome>, String> {
    let handle = open_session(connection).await?;
    let outcome = match command {
        Some(command) => Some(exec_command(&handle, command).await),
        None => None,
    };
    let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
    Ok(outcome)
}

/// 在已认证的连接上以非交互方式执行一条命令，收集输出与退出码，超时后不再等待。
async fn exec_command(handle: &Handle<ClientHandler>, command: &str) -> CommandOutcome {
    let failed = |message: String| CommandOutcome {
        exit_status: None,
        output: message,
    };
    let mut channel = match handle.channel_open_session().await {
        Ok(channel) => channel,
        Err(err) => return failed(format!("无法打开会话通道：{err}")),
    };
    if let Err(err) = channel.exec(true, command).await {
        return failed(format!("无法执行命令：{err}"));
    }

    let deadline = Instant::now() + COMMAND_TIMEOUT;
    let mut output: Vec<u8> = Vec::new();
    let mut exit_status = None;
    // 服务器的发送顺序通常是：输出数据 -> EOF -> 退出码 -> 关闭。EOF 之后仍需等待退出码，
    // 所以不能在 EOF 时直接结束，只有拿到退出码（或通道关闭）才停止。
    let mut eof_seen = false;
    loop {
        match tokio::time::timeout_at(deadline, channel.wait()).await {
            // 超时：不再等待，退出码保持为空，表示未知。
            Err(_) => {
                output.extend_from_slice("\n[命令执行超时]".as_bytes());
                break;
            }
            Ok(None) | Ok(Some(ChannelMsg::Close)) => break,
            Ok(Some(ChannelMsg::Eof)) => {
                eof_seen = true;
                if exit_status.is_some() {
                    break;
                }
            }
            Ok(Some(ChannelMsg::Data { data })) | Ok(Some(ChannelMsg::ExtendedData { data, .. })) => {
                output.extend_from_slice(&data);
            }
            Ok(Some(ChannelMsg::ExitStatus { exit_status: code })) => {
                exit_status = Some(code);
                if eof_seen {
                    break;
                }
            }
            Ok(Some(_)) => {}
        }
    }
    let _ = channel.close().await;
    CommandOutcome {
        exit_status,
        output: truncate_output(&String::from_utf8_lossy(&output)),
    }
}

/// 按认证方式完成 SSH 认证。失败时返回面向用户的原因，不包含密码或私钥内容。
async fn authenticate(handle: &mut Handle<ClientHandler>, connection: &Connection) -> Result<(), String> {
    let username = connection.username.clone();
    let result = match connection.auth_method {
        AuthMethod::Password => handle
            .authenticate_password(username, connection.password.clone())
            .await
            .map_err(|err| format!("认证过程出错：{err}"))?,
        AuthMethod::PrivateKey => {
            let passphrase = (!connection.passphrase.is_empty()).then_some(connection.passphrase.as_str());
            let key = decode_secret_key(&connection.private_key, passphrase)
                .map_err(|err| format!("私钥无法解析：{err}"))?;
            // RSA 密钥需要选择签名算法，由服务器支持的算法决定；其他类型返回 None，直接使用默认算法。
            let hash_alg = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|err| format!("协商签名算法失败：{err}"))?
                .flatten();
            handle
                .authenticate_publickey(username, PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg))
                .await
                .map_err(|err| format!("认证过程出错：{err}"))?
        }
    };
    match result {
        AuthResult::Success => Ok(()),
        AuthResult::Failure { .. } => Err("用户名或认证信息不正确，或服务器不允许该认证方式".to_string()),
    }
}
