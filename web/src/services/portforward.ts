import { del, get, post, put } from 'utils/request';

/**
 * 端口转发接口的类型与调用封装，与服务端 `server/src/portforward` 的 JSON 结构保持一致。
 * 页面只通过本文件访问接口，不直接拼接 URL。
 */

/** 转发类型：协议加地址族。 */
export type Network = 'tcp4' | 'tcp6' | 'udp4' | 'udp6';

/** 规则编辑模式，仅影响前端展示。 */
export type RuleMode = 'simple' | 'custom';

/** IP 过滤模式：黑名单或白名单。 */
export type IpFilterMode = 'blacklist' | 'whitelist';

/** 规则运行状态。 */
export type RunStatus = 'running' | 'stopped' | 'error';

/** 访问日志的处理结果。 */
export type LogResult = 'ok' | 'rejected_ip' | 'rejected_limit' | 'connect_failed';

/** 规则的可编辑内容，新增与修改接口的请求体。 */
export interface RuleSpec {
  /** 规则名称，可留空。 */
  name: string;
  /** 是否启用。 */
  enabled: boolean;
  /** 编辑模式。 */
  mode: RuleMode;
  /** 转发类型，至少一个。 */
  networks: Network[];
  /** 监听地址，留空表示全部地址。 */
  listen_addr: string;
  /** 监听端口，支持区间，例如 80,22,20000-20010。 */
  listen_ports: string;
  /** 目标地址，IP 或域名。 */
  target_host: string;
  /** 目标端口，单端口或与监听端口数量一致的列表。 */
  target_port: string;
  /** IP 过滤模式。 */
  ip_filter_mode: IpFilterMode;
  /** IP 过滤列表，每项为 IP 或 CIDR。 */
  ip_filter_list: string[];
  /** 单规则 TCP 最大并发连接数。 */
  max_tcp_connections: number;
  /** 规则级限速，KB/s，0 表示不限速。 */
  rate_limit_rule_kbps: number;
  /** 单连接限速，KB/s，0 表示不限速。 */
  rate_limit_conn_kbps: number;
  /** 是否禁用自身转发检测。 */
  disable_self_check: boolean;
  /** 访问日志保留条数，0 表示不保存。 */
  access_log_max: number;
}

/** 规则视图：配置加运行状态与统计，列表与单条接口返回的结构。 */
export interface RuleView extends RuleSpec {
  /** 规则 id。 */
  id: string;
  /** 运行状态。 */
  status: RunStatus;
  /** 启动失败时的错误信息。 */
  error: string | null;
  /** 当前监听 socket 数量。 */
  listeners: number;
  /** 上行累计字节数。 */
  upload_bytes: number;
  /** 下行累计字节数。 */
  download_bytes: number;
  /** 当前活跃 TCP 连接数。 */
  tcp_connections: number;
  /** 当前活跃 UDP 会话数。 */
  udp_sessions: number;
}

/** 全局设置，对应 portforward.toml 的 settings 段。 */
export interface Settings {
  /** 全局开关。 */
  enabled: boolean;
  /** 全局端口转发数量上限。 */
  max_listeners: number;
  /** 全局 TCP 最大并发连接数。 */
  max_tcp_connections: number;
  /** 全局 UDP 最大会话数。 */
  max_udp_sessions: number;
  /** 是否开启单 IP TCP 并发限制。 */
  per_ip_limit_enabled: boolean;
  /** 单 IP 最大并发 TCP 连接数。 */
  per_ip_max_connections: number;
}

/** 访问日志条目。 */
export interface AccessLog {
  /** 时间，Unix 秒。 */
  time: number;
  /** 协议，tcp 或 udp。 */
  protocol: 'tcp' | 'udp';
  /** 客户端地址。 */
  client: string;
  /** 目标地址。 */
  target: string;
  /** 上行字节数。 */
  upload: number;
  /** 下行字节数。 */
  download: number;
  /** 持续时间，毫秒。 */
  duration_ms: number;
  /** 处理结果。 */
  result: LogResult;
}

/** 规则的默认值，与服务端 `RuleSpec::default` 一致，新增弹窗以此为初始状态。 */
export const defaultRuleSpec: RuleSpec = {
  name: '',
  enabled: true,
  mode: 'simple',
  networks: [],
  listen_addr: '',
  listen_ports: '',
  target_host: '',
  target_port: '',
  ip_filter_mode: 'blacklist',
  ip_filter_list: [],
  max_tcp_connections: 256,
  rate_limit_rule_kbps: 0,
  rate_limit_conn_kbps: 0,
  disable_self_check: false,
  access_log_max: 128,
};

/** 规则列表与加载配置时发现的问题（如无法解析的规则），问题非空时界面需提示用户修正 portforward.toml。 */
export interface RuleListResult {
  /** 全部规则。 */
  list: RuleView[];
  /** 配置问题提示，为空表示正常。 */
  warnings: string[];
}

/** 列出全部规则。 */
export async function listRules(): Promise<RuleListResult> {
  const res = await get<{ list: RuleView[]; warnings?: string[] }>('/api/portforward/rules');
  return { list: res.list, warnings: res.warnings ?? [] };
}

/** 新增规则。 */
export async function createRule(spec: RuleSpec): Promise<RuleView> {
  const res = await post<{ rule: RuleView }>('/api/portforward/rules', spec);
  return res.rule;
}

/** 修改规则。 */
export async function updateRule(id: string, spec: RuleSpec): Promise<RuleView> {
  const res = await put<{ rule: RuleView }>(`/api/portforward/rules/${id}`, spec);
  return res.rule;
}

/** 删除规则。 */
export async function deleteRule(id: string): Promise<void> {
  await del(`/api/portforward/rules/${id}`);
}

/** 启用或停用规则。 */
export async function setRuleEnabled(id: string, enabled: boolean): Promise<RuleView> {
  const res = await post<{ rule: RuleView }>(`/api/portforward/rules/${id}/enabled`, { enabled });
  return res.rule;
}

/** 读取规则的访问日志，最新的在前。 */
export async function listRuleLogs(id: string): Promise<AccessLog[]> {
  const res = await get<{ list: AccessLog[] }>(`/api/portforward/rules/${id}/logs`);
  return res.list;
}

/** 读取全局设置。 */
export async function getSettings(): Promise<Settings> {
  const res = await get<{ settings: Settings }>('/api/portforward/settings');
  return res.settings;
}

/** 保存全局设置。 */
export async function saveSettings(settings: Settings): Promise<Settings> {
  const res = await put<{ settings: Settings }>('/api/portforward/settings', settings);
  return res.settings;
}
