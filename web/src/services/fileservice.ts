import { del, get, post, put } from 'utils/request';

/**
 * 文件服务接口的类型与调用封装，与服务端 `server/src/fileservice` 的 JSON 结构保持一致。
 * 页面只通过本文件访问接口，不直接拼接 URL。响应中永远不包含密码。
 */

/** 共享目录：对外的名称与本地绝对路径。 */
export interface Mount {
  /** 目录 id，由服务端生成。 */
  id: string;
  /** 对外名称，客户端访问路径的第一段，字母、数字、下划线、连字符，1-32 位。 */
  name: string;
  /** 本地绝对路径。 */
  path: string;
}

/** 用户对某个共享目录的授权。 */
export interface Grant {
  /** 共享目录 id。 */
  mountId: string;
  /** 是否可写；false 为只读。 */
  writable: boolean;
}

/** 文件服务用户（独立于管理后台账号）。 */
export interface User {
  id: string;
  username: string;
  grants: Grant[];
}

/** WebDAV 服务的设置与运行状态。 */
export interface WebDavStatus {
  /** 是否启用，默认关闭。 */
  enabled: boolean;
  /** 监听 IP，0.0.0.0 表示全部地址。 */
  listenIp: string;
  /** 监听端口，1024-65535。 */
  port: number;
  /** 当前是否正在监听。 */
  running: boolean;
  /** 实际监听地址，未运行时为 null。 */
  addr: string | null;
  /** 最近一次启动失败的原因，正常时为 null。 */
  error: string | null;
}

/** FTP 服务的设置与运行状态。 */
export interface FtpStatus {
  /** 是否启用，默认关闭。 */
  enabled: boolean;
  /** 服务类型：dual（IPv4 与 IPv6）、ipv4、ipv6。 */
  ipVersion: 'dual' | 'ipv4' | 'ipv6';
  /** 控制端口，1024-65535。 */
  port: number;
  /** 被动模式起始端口。 */
  passiveStart: number;
  /** 被动模式结束端口（含）。 */
  passiveEnd: number;
  /** 是否通过 iptables 自动放行端口，仅 Linux 生效。 */
  firewallAutoOpen: boolean;
  /** 被动模式对外通告的 IPv4 地址，空字符串表示使用控制连接的地址。 */
  passiveHost: string;
  /** 当前是否正在监听。 */
  running: boolean;
  /** 实际监听地址，未运行时为 null。 */
  addr: string | null;
  /** 最近一次启动失败的原因，正常时为 null。 */
  error: string | null;
  /** 防火墙是否已由服务放行。 */
  firewallOpen: boolean;
  /** 防火墙自动放行失败的原因，正常或未启用时为 null。 */
  firewallError: string | null;
}

/** DLNA 媒体服务的设置与运行状态。 */
export interface DlnaStatus {
  /** 是否启用，默认关闭。 */
  enabled: boolean;
  /** HTTP 端口，1024-65535，缺省 8200。 */
  port: number;
  /** 设备名称，电视与播放器上显示的名字。 */
  friendlyName: string;
  /** 对外共享的共享目录 id 列表，只读共享。 */
  mountIds: string[];
  /** 当前是否正在运行。 */
  running: boolean;
  /** 实际 HTTP 监听地址，未运行时为 null。 */
  addr: string | null;
  /** 最近一次启动失败的原因，正常时为 null。 */
  error: string | null;
}

/** 文件服务页面需要的全部数据。 */
export interface FileServiceState {
  ret: number;
  webdav: WebDavStatus;
  /** 旧版后端不返回 FTP 字段，前端需判空并提示重启后端。 */
  ftp?: FtpStatus;
  /** 旧版后端不返回 DLNA 字段，前端需判空。 */
  dlna?: DlnaStatus;
  mounts: Mount[];
  users: User[];
  /** 加载配置时发现的问题（如无法解析的条目），非空时页面顶部提示。 */
  warnings: string[];
}

/** WebDAV 设置的请求体。 */
export interface WebDavSpec {
  enabled: boolean;
  listenIp: string;
  port: number;
}

/** FTP 设置的请求体。 */
export type FtpSpec = Omit<FtpStatus, 'running' | 'addr' | 'error' | 'firewallOpen' | 'firewallError'>;

/** 共享目录的请求体。 */
export interface MountSpec {
  name: string;
  path: string;
}

/** 用户的请求体。编辑时密码留空表示不修改。 */
export interface UserSpec {
  username: string;
  password?: string;
  grants: Grant[];
}

const BASE = '/api/fileservice';

/** 读取文件服务全部数据。 */
export function getState(): Promise<FileServiceState> {
  return get<FileServiceState>(`${BASE}/state`);
}

/** 保存 WebDAV 设置，返回最新的 WebDAV 状态（含启动结果）。 */
export function saveWebDav(spec: WebDavSpec): Promise<{ ret: number; webdav: WebDavStatus }> {
  return put<{ ret: number; webdav: WebDavStatus }>(`${BASE}/webdav`, spec);
}

/** DLNA 设置的请求体。 */
export interface DlnaSpec {
  enabled: boolean;
  port: number;
  friendlyName: string;
  mountIds: string[];
}

/** 保存 DLNA 设置，返回最新的 DLNA 状态（含启动结果）。 */
export function saveDlna(spec: DlnaSpec): Promise<{ ret: number; dlna: DlnaStatus }> {
  return put<{ ret: number; dlna: DlnaStatus }>(`${BASE}/dlna`, spec);
}

/** 保存 FTP 设置，返回最新的 FTP 状态（含启动与防火墙结果）。 */
export function saveFtp(spec: FtpSpec): Promise<{ ret: number; ftp: FtpStatus }> {
  return put<{ ret: number; ftp: FtpStatus }>(`${BASE}/ftp`, spec);
}

/** 新增共享目录。 */
export function createMount(spec: MountSpec): Promise<{ ret: number; mount: Mount }> {
  return post<{ ret: number; mount: Mount }>(`${BASE}/mounts`, spec);
}

/** 修改共享目录。 */
export function updateMount(id: string, spec: MountSpec): Promise<{ ret: number; mount: Mount }> {
  return put<{ ret: number; mount: Mount }>(`${BASE}/mounts/${encodeURIComponent(id)}`, spec);
}

/** 删除共享目录，服务端会同时移除用户上对该目录的授权。 */
export function deleteMount(id: string): Promise<{ ret: number }> {
  return del<{ ret: number }>(`${BASE}/mounts/${encodeURIComponent(id)}`);
}

/** 新增用户。 */
export function createUser(spec: UserSpec): Promise<{ ret: number; user: User }> {
  return post<{ ret: number; user: User }>(`${BASE}/users`, spec);
}

/** 修改用户。 */
export function updateUser(id: string, spec: UserSpec): Promise<{ ret: number; user: User }> {
  return put<{ ret: number; user: User }>(`${BASE}/users/${encodeURIComponent(id)}`, spec);
}

/** 删除用户。 */
export function deleteUser(id: string): Promise<{ ret: number }> {
  return del<{ ret: number }>(`${BASE}/users/${encodeURIComponent(id)}`);
}
