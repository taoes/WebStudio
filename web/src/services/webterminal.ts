import { API_BASE_URL, del, get, post, put } from 'utils/request';

/**
 * Web 终端接口的类型与调用封装，与服务端 `server/src/webterminal` 及 `api/webterminal.rs` 的 JSON 结构保持一致。
 * 接口字段在服务端为 snake_case，这里在 service 层转换为 camelCase。
 */

/** 连接类型：本机终端、SSH、Telnet。 */
export type WebTerminalKind = 'local' | 'ssh' | 'telnet';

/** SSH 认证方式：密码或私钥。 */
export type WebTerminalAuthMethod = 'password' | 'private_key';

/** 一个终端连接（不含敏感字段，只有“是否已保存”的标记）。 */
export interface WebTerminalConnection {
  /** 连接 id，由服务端生成。 */
  id: string;
  /** 连接名称。 */
  name: string;
  /** 连接类型。 */
  kind: WebTerminalKind;
  /** 主机地址，本机终端为空。 */
  host: string;
  /** 端口，本机终端为 0。 */
  port: number;
  /** 用户名（SSH）。 */
  username: string;
  /** SSH 认证方式。 */
  authMethod: WebTerminalAuthMethod;
  /** 是否已保存密码。 */
  hasPassword: boolean;
  /** 是否已保存私钥。 */
  hasPrivateKey: boolean;
  /** 是否已保存私钥口令。 */
  hasPassphrase: boolean;
  /** 本机终端使用的 shell 路径，留空时使用默认 shell。 */
  shell: string;
  /** SSH 保活间隔（秒），0 表示关闭。 */
  keepaliveSecs: number;
  /** 联通性检查时执行的测试命令，留空表示未设置。 */
  testCommand: string;
  /** 最后修改时间（Unix 秒）。 */
  updatedAt: number;
}

/**
 * 新增或修改连接的请求参数。
 * 密码、私钥、口令留空（空串或不传）表示保持已保存的值不变。
 */
export interface WebTerminalConnectionSpec {
  /** 连接名称，可留空。 */
  name: string;
  /** 连接类型。 */
  kind: WebTerminalKind;
  /** 主机地址，本机终端不需要。 */
  host: string;
  /** 端口，留空时由服务端使用类型的缺省端口。 */
  port?: number;
  /** 用户名（SSH）。 */
  username: string;
  /** 认证方式（SSH）。 */
  authMethod: WebTerminalAuthMethod;
  /** 密码（SSH 密码认证）。 */
  password?: string;
  /** 私钥原文（SSH 私钥认证）。 */
  privateKey?: string;
  /** 私钥口令。 */
  passphrase?: string;
  /** 本机终端的 shell 路径。 */
  shell: string;
  /** SSH 保活间隔（秒），留空时由服务端使用 30。 */
  keepaliveSecs?: number;
  /** 联通性检查时执行的测试命令，留空表示不执行。 */
  testCommand?: string;
}

/** 单步检查的状态：通过、失败、未执行。 */
export type WebTerminalCheckStatus = 'ok' | 'failed' | 'skipped';

/** 联通性检查中的一步（ping、连接、测试命令）。 */
export interface WebTerminalCheckStep {
  /** 状态。 */
  status: WebTerminalCheckStatus;
  /** 说明文字，由服务端给出。 */
  message: string;
  /** ping 往返耗时（毫秒），仅 ping 成功时有值。 */
  latencyMs?: number;
  /** 测试命令的退出码。 */
  exitStatus?: number;
  /** 测试命令的输出。 */
  output?: string;
}

/** 联通性检查报告。 */
export interface WebTerminalCheckReport {
  /** 整体是否通过：连接成功且测试命令（若有）没有失败。ping 失败不计入。 */
  ok: boolean;
  /** ping 检查。 */
  ping: WebTerminalCheckStep;
  /** 连接检查。 */
  connect: WebTerminalCheckStep;
  /** 测试命令检查。 */
  command: WebTerminalCheckStep;
}

/** 正在进行中的终端会话。 */
export interface WebTerminalSession {
  /** 会话 id。 */
  id: string;
  /** 所属连接的 id。 */
  connectionId: string;
  /** 连接名称。 */
  connectionName: string;
  /** 连接类型。 */
  kind: WebTerminalKind;
  /** 开始时间（Unix 秒）。 */
  startedAt: number;
}

/** 服务端返回的连接原始结构。 */
interface RawConnection {
  id: string;
  name: string;
  kind: WebTerminalKind;
  host: string;
  port: number;
  username: string;
  auth_method: WebTerminalAuthMethod;
  has_password: boolean;
  has_private_key: boolean;
  has_passphrase: boolean;
  shell: string;
  keepalive_secs: number;
  test_command: string;
  updated_at: number;
}

/** 服务端返回的检查步骤原始结构。 */
interface RawCheckStep {
  status: WebTerminalCheckStatus;
  message: string;
  latency_ms?: number;
  exit_status?: number;
  output?: string;
}

/** 服务端返回的检查报告原始结构。 */
interface RawCheckReport {
  ok: boolean;
  ping: RawCheckStep;
  connect: RawCheckStep;
  command: RawCheckStep;
}

/** 服务端返回的会话原始结构。 */
interface RawSession {
  id: string;
  connection_id: string;
  connection_name: string;
  kind: WebTerminalKind;
  started_at: number;
}

const BASE = '/api/webterminal';

/** 把服务端连接结构转换为前端结构。 */
function toConnection(raw: RawConnection): WebTerminalConnection {
  return {
    id: raw.id,
    name: raw.name,
    kind: raw.kind,
    host: raw.host,
    port: raw.port,
    username: raw.username,
    authMethod: raw.auth_method,
    hasPassword: raw.has_password,
    hasPrivateKey: raw.has_private_key,
    hasPassphrase: raw.has_passphrase,
    shell: raw.shell,
    keepaliveSecs: raw.keepalive_secs,
    testCommand: raw.test_command ?? '',
    updatedAt: raw.updated_at,
  };
}

/** 把检查步骤转换为前端结构。 */
function toCheckStep(raw: RawCheckStep): WebTerminalCheckStep {
  return {
    status: raw.status,
    message: raw.message,
    latencyMs: raw.latency_ms,
    exitStatus: raw.exit_status,
    output: raw.output,
  };
}

/** 把检查报告转换为前端结构。 */
function toCheckReport(raw: RawCheckReport): WebTerminalCheckReport {
  return {
    ok: raw.ok,
    ping: toCheckStep(raw.ping),
    connect: toCheckStep(raw.connect),
    command: toCheckStep(raw.command),
  };
}

/** 把服务端会话结构转换为前端结构。 */
function toSession(raw: RawSession): WebTerminalSession {
  return {
    id: raw.id,
    connectionId: raw.connection_id,
    connectionName: raw.connection_name,
    kind: raw.kind,
    startedAt: raw.started_at,
  };
}

/** 把前端参数转换为服务端请求体。未填写的可选字段不传，由服务端使用缺省值或保持已保存值。 */
function toBody(spec: WebTerminalConnectionSpec) {
  return {
    name: spec.name,
    kind: spec.kind,
    host: spec.host,
    port: spec.port,
    username: spec.username,
    auth_method: spec.authMethod,
    password: spec.password,
    private_key: spec.privateKey,
    passphrase: spec.passphrase,
    shell: spec.shell,
    keepalive_secs: spec.keepaliveSecs,
    test_command: spec.testCommand ?? '',
  };
}

/** 读取全部连接与配置提示。 */
export async function listWebTerminalConnections(): Promise<{
  connections: WebTerminalConnection[];
  warnings: string[];
}> {
  const res = await get<{ ret: number; connections: RawConnection[]; warnings: string[] }>(`${BASE}/connections`);
  return {
    connections: (res.connections ?? []).map(toConnection),
    warnings: res.warnings ?? [],
  };
}

/** 新增连接。 */
export async function createWebTerminalConnection(spec: WebTerminalConnectionSpec): Promise<WebTerminalConnection> {
  const res = await post<{ ret: number; connection: RawConnection }>(`${BASE}/connections`, toBody(spec));
  return toConnection(res.connection);
}

/** 修改连接。 */
export async function updateWebTerminalConnection(
  id: string,
  spec: WebTerminalConnectionSpec,
): Promise<WebTerminalConnection> {
  const res = await put<{ ret: number; connection: RawConnection }>(
    `${BASE}/connections/${encodeURIComponent(id)}`,
    toBody(spec),
  );
  return toConnection(res.connection);
}

/**
 * 检查尚未保存的连接（表单中的内容）。编辑中的连接传入 `id`，留空的密码、私钥、口令沿用已保存的值。
 * 检查会真正发起连接，可能需要十几秒。
 */
export async function checkWebTerminalConnection(
  spec: WebTerminalConnectionSpec,
  id?: string,
): Promise<WebTerminalCheckReport> {
  const res = await post<{ ret: number; report: RawCheckReport }>(`${BASE}/connections/check`, {
    ...toBody(spec),
    id,
  });
  return toCheckReport(res.report);
}

/** 检查已保存的连接，使用其保存的测试命令。 */
export async function checkSavedWebTerminalConnection(id: string): Promise<WebTerminalCheckReport> {
  const res = await post<{ ret: number; report: RawCheckReport }>(
    `${BASE}/connections/${encodeURIComponent(id)}/check`,
    {},
  );
  return toCheckReport(res.report);
}

/** 删除连接（同时关闭该连接正在进行的会话）。 */
export function deleteWebTerminalConnection(id: string): Promise<{ ret: number }> {
  return del<{ ret: number }>(`${BASE}/connections/${encodeURIComponent(id)}`);
}

/** 读取正在进行的会话。 */
export async function listWebTerminalSessions(): Promise<WebTerminalSession[]> {
  const res = await get<{ ret: number; sessions: RawSession[] }>(`${BASE}/sessions`);
  return (res.sessions ?? []).map(toSession);
}

/** 强制关闭一个会话。 */
export function closeWebTerminalSession(id: string): Promise<{ ret: number }> {
  return del<{ ret: number }>(`${BASE}/sessions/${encodeURIComponent(id)}`);
}

/**
 * 终端 WebSocket 的地址。
 * 开发环境配置了后端地址时把 http(s) 换成 ws(s)；生产环境与前端同源，直接使用当前页面的主机。
 */
export function buildWebTerminalWsUrl(): string {
  if (API_BASE_URL) {
    return `${API_BASE_URL.replace(/^http/, 'ws')}${BASE}/ws`;
  }
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${protocol}//${window.location.host}${BASE}/ws`;
}
