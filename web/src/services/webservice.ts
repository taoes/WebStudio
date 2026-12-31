import { del, get, post, put } from 'utils/request';

/**
 * Web 服务（反向代理）规则的类型与接口封装，与服务端 `server/src/webservice` 的 JSON 结构保持一致。
 * 字段名与契约文档 webservice-api-contract.md 一一对应（snake_case）。
 * 页面只通过本文件访问接口，不直接拼接 URL。
 */

/** 编辑模式，仅影响界面展示，后端不区分。 */
export type RuleMode = 'simple' | 'custom';

/** IP 过滤模式：禁用、白名单或黑名单。 */
export type IpFilterMode = 'disabled' | 'whitelist' | 'blacklist';

/** 规则运行状态。 */
export type RunStatus = 'running' | 'stopped' | 'error';

/** 服务类型，目前只有反向代理一种。 */
export type ServiceType = 'reverse_proxy';

/**
 * 限速设置，单位 KB/s，0 表示不限速。
 * 当前版本仅保存这些设置，尚未生效（界面标注“暂未生效”）。
 */
export interface RateLimit {
  /** 规则级发送限速。 */
  rule_send_kbps: number;
  /** 规则级接收限速。 */
  rule_recv_kbps: number;
  /** 单连接发送限速。 */
  conn_send_kbps: number;
  /** 单连接接收限速。 */
  conn_recv_kbps: number;
  /** 单 IP 发送限速。 */
  ip_send_kbps: number;
  /** 单 IP 接收限速。 */
  ip_recv_kbps: number;
  /** 单 IP 最大连接数，0 表示不限。 */
  ip_max_conns: number;
}

/** 子规则（含默认规则）的可编辑内容。 */
export interface SubRuleSpec {
  /** 子规则 id；新建时可为空串，由服务端分配。 */
  id: string;
  /** 子规则名称，可留空。 */
  name: string;
  /** 子规则开关。 */
  enabled: boolean;
  /** 分组名，空串表示未分组。 */
  group: string;
  /** 服务类型。 */
  service_type: ServiceType;
  /** 前端地址（域名），每项一个，支持 *.example.com；默认规则忽略此项。 */
  frontend_addrs: string[];
  /** 后端地址，每项一个 http(s)://主机:端口，多个时轮询。 */
  backend_addrs: string[];
  /** CorazaWAF 选项，暂未生效。 */
  corazawaf: string;
  /** 忽略后端 TLS 证书校验。 */
  ignore_backend_tls_verify: boolean;
  /** 使用目标地址作为 Host 请求头。 */
  use_target_host: boolean;
  /** 自动反代重定向：改写后端返回的 Location。 */
  auto_redirect: boolean;
  /** 记录访问日志。 */
  access_log: boolean;
  /** 基本认证，凭证来自规则的全局认证设置。 */
  basic_auth: boolean;
  /** 网页认证，暂未生效。 */
  web_auth: boolean;
  /** “万事大吉”开关，含义待确认，仅保存。 */
  all_good: boolean;
}

/** Web 服务规则的可编辑内容，新增与修改接口的请求体。 */
export interface RuleSpec {
  /** 规则名称，可留空。 */
  name: string;
  /** 规则开关。 */
  enabled: boolean;
  /** 操作模式。 */
  mode: RuleMode;
  /** 监听 IPv4。 */
  listen_ipv4: boolean;
  /** 监听 IPv6。 */
  listen_ipv6: boolean;
  /** 监听地址（定制模式），空串表示全部地址。 */
  listen_addr: string;
  /** 监听端口，1–65535。 */
  listen_port: number;
  /** 规则级 IP 过滤模式。 */
  ip_filter_mode: IpFilterMode;
  /** 规则级 IP 过滤列表，每项为 IP 或 CIDR。 */
  ip_filter_list: string[];
  /** 防火墙自动放行，暂未生效。 */
  firewall_auto_release: boolean;
  /** TLS 开关，暂未生效。 */
  tls_enabled: boolean;
  /** CorazaWAF 选项，暂未生效。 */
  corazawaf: string;
  /** 最大请求头大小（KB），32–10240，暂未生效。 */
  max_header_kb: number;
  /** 单 IP 连续 404 限制，0 表示不限。 */
  max_404_per_ip: number;
  /** 规则全局认证设置，每项为 “用户名:密码”。 */
  auth_lines: string[];
  /** 允许所有第三方用户，暂未生效。 */
  allow_all_third_party: boolean;
  /** 允许的第三方账户，暂未生效。 */
  third_party_accounts: string[];
  /** 允许第三方登录跳过二次验证，暂未生效。 */
  allow_third_party_skip_2fa: boolean;
  /** 单 IP Coraza 拦截次数限制，暂未生效。 */
  coraza_block_limit_per_ip: number;
  /** 限速设置，暂未生效。 */
  rate_limit: RateLimit;
  /** 子规则列表。 */
  sub_rules: SubRuleSpec[];
  /** 默认规则：未匹配到任何前端域名时使用；后端地址为空表示未设置。 */
  default_rule: SubRuleSpec;
}

/** 规则运行统计。 */
export interface RuleStats {
  /** 累计上行字节数（请求体）。 */
  upload_bytes: number;
  /** 累计下行字节数（响应体）。 */
  download_bytes: number;
  /** 累计请求数。 */
  requests: number;
  /** 当前处理中的请求数，近似“连接数”。 */
  active: number;
}

/** 规则视图：配置加运行状态与统计，列表与单条接口返回的结构。 */
export interface RuleView extends RuleSpec {
  /** 规则 id。 */
  id: string;
  /** 运行状态。 */
  status: RunStatus;
  /** 启动失败时的原因，面向用户。 */
  error: string;
  /** 运行统计。 */
  stats: RuleStats;
}

/** 访问日志条目，最新的在前。 */
export interface AccessLog {
  /** 时间，Unix 秒。 */
  time: number;
  /** 客户端 IP。 */
  client_ip: string;
  /** 请求方法。 */
  method: string;
  /** 请求的 Host。 */
  host: string;
  /** 请求路径（含查询串）。 */
  path: string;
  /** 响应状态码。 */
  status: number;
  /** 转发的后端地址，未转发时为空串。 */
  backend: string;
  /** 耗时，毫秒。 */
  duration_ms: number;
  /** 所属规则 id。 */
  rule_id: string;
  /** 命中的子规则 id。 */
  sub_rule_id: string;
  /** 命中的子规则名称。 */
  sub_rule_name: string;
}

/** 规则列表与加载配置时发现的问题，问题非空时界面需提示用户修正 webservice.toml。 */
export interface RuleListResult {
  /** 全部规则，顺序即列表顺序。 */
  list: RuleView[];
  /** 配置问题提示，为空表示正常。 */
  warnings: string[];
}

/** 空子规则的默认值，与服务端默认值一致。 */
export const defaultSubRuleSpec: SubRuleSpec = {
  id: '',
  name: '',
  enabled: true,
  group: '',
  service_type: 'reverse_proxy',
  frontend_addrs: [],
  backend_addrs: [],
  corazawaf: 'none',
  ignore_backend_tls_verify: true,
  use_target_host: false,
  auto_redirect: false,
  access_log: true,
  basic_auth: false,
  web_auth: false,
  all_good: false,
};

/**
 * 规则的默认值，新增弹窗以此为初始状态。
 * 默认关闭：新建的服务列表不会自动监听端口，需用户手动开启；与服务端 RuleSpec 的默认值一致。
 */
export const defaultRuleSpec: RuleSpec = {
  name: '',
  enabled: false,
  mode: 'simple',
  listen_ipv4: false,
  listen_ipv6: true,
  listen_addr: '',
  listen_port: 16666,
  ip_filter_mode: 'disabled',
  ip_filter_list: [],
  firewall_auto_release: true,
  tls_enabled: false,
  corazawaf: 'none',
  max_header_kb: 32,
  max_404_per_ip: 0,
  auth_lines: [],
  allow_all_third_party: false,
  third_party_accounts: [],
  allow_third_party_skip_2fa: false,
  coraza_block_limit_per_ip: 0,
  rate_limit: {
    rule_send_kbps: 0,
    rule_recv_kbps: 0,
    conn_send_kbps: 0,
    conn_recv_kbps: 0,
    ip_send_kbps: 0,
    ip_recv_kbps: 0,
    ip_max_conns: 0,
  },
  sub_rules: [],
  default_rule: { ...defaultSubRuleSpec },
};

/** 列出全部规则。 */
export async function listRules(): Promise<RuleListResult> {
  const res = await get<{ list: RuleView[]; warnings?: string[] }>('/api/webservice/rules');
  return { list: res.list, warnings: res.warnings ?? [] };
}

/** 新增规则。 */
export async function createRule(spec: RuleSpec): Promise<RuleView> {
  const res = await post<{ rule: RuleView }>('/api/webservice/rules', spec);
  return res.rule;
}

/** 修改规则。 */
export async function updateRule(id: string, spec: RuleSpec): Promise<RuleView> {
  const res = await put<{ rule: RuleView }>(`/api/webservice/rules/${id}`, spec);
  return res.rule;
}

/** 删除规则。 */
export async function deleteRule(id: string): Promise<void> {
  await del(`/api/webservice/rules/${id}`);
}

/** 启用或停用规则。 */
export async function setRuleEnabled(id: string, enabled: boolean): Promise<RuleView> {
  const res = await post<{ rule: RuleView }>(`/api/webservice/rules/${id}/enabled`, { enabled });
  return res.rule;
}

/** 按给定 id 顺序保存规则排列，返回排序后的列表。 */
export async function reorderRules(ids: string[]): Promise<RuleView[]> {
  const res = await put<{ list: RuleView[] }>('/api/webservice/rules/order', { ids });
  return res.list;
}

/** 读取单条规则的访问日志，最新的在前。 */
export async function listRuleLogs(id: string): Promise<AccessLog[]> {
  const res = await get<{ list: AccessLog[] }>(`/api/webservice/rules/${id}/logs`);
  return res.list;
}

/** 读取全部规则合并后的访问日志（“运行日志”），最新的在前。 */
export async function listAllLogs(): Promise<AccessLog[]> {
  const res = await get<{ list: AccessLog[] }>('/api/webservice/logs');
  return res.list;
}

/** 读取分组列表，顺序与添加顺序一致。分组只是名称列表，保存在服务配置中。 */
export async function listGroups(): Promise<string[]> {
  const res = await get<{ list: string[] }>('/api/webservice/groups');
  return res.list;
}

/** 新增分组，返回最新的分组列表。名称不能为空、不能超过 32 个字符，且不能重名。 */
export async function createGroup(name: string): Promise<string[]> {
  const res = await post<{ list: string[] }>('/api/webservice/groups', { name });
  return res.list;
}

/** 重命名分组，已关联该分组的规则同步改名，返回最新的分组列表。 */
export async function renameGroup(oldName: string, name: string): Promise<string[]> {
  const res = await put<{ list: string[] }>('/api/webservice/groups', { old_name: oldName, name });
  return res.list;
}

/** 删除分组，已关联该分组的规则改为未分组（规则本身保留），返回最新的分组列表。 */
export async function removeGroup(name: string): Promise<string[]> {
  const res = await post<{ list: string[] }>('/api/webservice/groups/remove', { name });
  return res.list;
}
