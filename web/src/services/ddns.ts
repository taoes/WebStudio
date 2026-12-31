import { del, get, post, put } from 'utils/request';

/**
 * 动态域名（DDNS）接口的类型与调用封装，与服务端 `server/src/ddns` 的 JSON 结构保持一致。
 * 页面只通过本文件访问接口，不直接拼接 URL。
 */

/** 任务的操作模式，仅影响界面展示，保存的是完整配置。 */
export type TaskMode = 'simple' | 'custom';
/** DNS 服务商：阿里云使用 AccessKey，Cloudflare 只使用 API 令牌。 */
export type ProviderKind = 'aliyun' | 'cloudflare';
/** 记录类型。 */
export type RecordType = 'A' | 'AAAA';
/** IP 获取方式。 */
export type IpMode = 'url' | 'nic';
/** DNS 接口调用使用的网络类型。 */
export type ApiNetwork = 'tcp' | 'tcp4' | 'tcp6';
/** 同步状态，与服务端 `RecordState` 一一对应。 */
export type RecordState = 'synced' | 'unchanged' | 'failed' | 'paused' | 'waiting';
/** Webhook 最近结果。 */
export type WebhookState = 'none' | 'success' | 'failed' | 'skipped';
/** 同步日志的触发来源：定时检测、任务手动同步、单域名手动执行。 */
export type LogTrigger = 'auto' | 'manual' | 'domain';

/** 单个协议族的 IP 获取设置。 */
export interface IpSetting {
  /** 获取方式。 */
  mode: IpMode;
  /** 网卡名，mode 为 nic 时使用。 */
  nic: string;
  /** 地址选择规则：空为第一个可用地址；正整数为第 n 个；其他为正则。 */
  selector: string;
  /** 查询接口列表，mode 为 url 时使用，留空使用内置接口。 */
  urls: string[];
}

/** 记录中的一个域名，每个域名有独立的同步开关。 */
export interface DomainSpec {
  /** 域名，可写相对名、@ 或完整域名。 */
  name: string;
  /** 是否参与同步。 */
  sync_enabled: boolean;
}

/** 单条解析记录的配置。 */
export interface RecordSpec {
  /** 备注。 */
  remark: string;
  /** 域名列表。 */
  domains: DomainSpec[];
  /** 记录类型。 */
  record_type: RecordType;
  /** 记录内容模板，如 {ipv6Addr}。 */
  content: string;
  /** TTL（秒），0 表示自动。 */
  ttl: number;
  /** 线路，留空为默认线路。 */
  line: string;
}

/** Webhook 设置。 */
export interface WebhookSetting {
  /** 本任务是否启用。 */
  enabled: boolean;
  /** 模板变量缺失时是否跳过。 */
  ignore_missing_var: boolean;
  /** 请求地址模板。 */
  url: string;
  /** 请求方法。 */
  method: string;
  /** 请求头，每行 `名称: 值`。 */
  headers: string;
  /** 请求体模板。 */
  body: string;
  /** 失败重试次数，0~10。 */
  retries: number;
  /** 是否跳过返回内容检测。 */
  skip_success_check: boolean;
  /** 成功标识文本。 */
  success_keyword: string;
}

/** 任务的可编辑配置，新增与修改接口的请求体。 */
export interface TaskSpec {
  /** 任务名称。 */
  name: string;
  /** 任务开关。 */
  enabled: boolean;
  /** 调试模式。 */
  debug: boolean;
  /** 操作模式。 */
  mode: TaskMode;
  /** 托管服务商。 */
  provider: ProviderKind;
  /** 主域名，如 example.com。 */
  zone: string;
  /** AccessKey ID，Cloudflare 不使用。 */
  access_key_id: string;
  /** AccessKey Secret；Cloudflare 时为 API 令牌。 */
  access_key_secret: string;
  /** 强制同步周期（秒）。 */
  force_sync_secs: number;
  /** 首次执行延迟（秒）。 */
  first_delay_secs: number;
  /** 检测周期（秒）。 */
  check_interval_secs: number;
  /** DNS 接口调用使用的网络类型。 */
  api_network: ApiNetwork;
  /** DNS 接口调用代理，留空不使用。 */
  api_proxy: string;
  /** IPv4 获取设置。 */
  ipv4: IpSetting;
  /** IPv6 获取设置。 */
  ipv6: IpSetting;
  /** 解析记录列表。 */
  records: RecordSpec[];
  /** Webhook 设置。 */
  webhook: WebhookSetting;
}

/** 单个域名的运行状态。 */
export interface RecordStatus {
  /** 完整域名。 */
  fqdn: string;
  /** 记录类型。 */
  record_type: RecordType;
  /** 最近一次渲染出的记录值。 */
  value: string;
  /** 同步状态。 */
  state: RecordState;
  /** 说明信息。 */
  message: string;
  /** 更新时间（Unix 秒）。 */
  updated_at: number;
}

/** 任务的运行状态。 */
export interface TaskStatus {
  /** 最近获取到的 IPv4。 */
  ipv4: string;
  /** 最近获取到的 IPv6。 */
  ipv6: string;
  /** 最近一次调用服务商接口的时间（Unix 秒），0 表示从未同步。 */
  last_sync_time: number;
  /** 最近一次执行的时间（Unix 秒）。 */
  last_work_time: number;
  /** 最近一次执行的错误说明。 */
  last_error: string;
  /** 各域名状态。 */
  records: RecordStatus[];
  /** Webhook 最近结果。 */
  webhook_state: WebhookState;
  /** Webhook 结果说明。 */
  webhook_message: string;
}

/** 任务视图：配置、是否运行中、运行状态。 */
export interface TaskView extends TaskSpec {
  /** 任务 id。 */
  id: string;
  /** 定时循环是否在运行（即已启用）。 */
  running: boolean;
  /** 运行状态。 */
  status: TaskStatus;
  /** 配置校验错误，为 null 表示配置有效；无效的任务不会启动，需修正或删除。 */
  config_error: string | null;
}

/** 全局设置。 */
export interface DdnsSettings {
  /** 全局 Webhook 开关。 */
  webhook_enabled: boolean;
}

/** 一个空白的 IP 获取设置。 */
export const defaultIpSetting: IpSetting = { mode: 'url', nic: '', selector: '', urls: [] };

/** 一条默认解析记录：AAAA，内容为 {ipv6Addr}，自动 TTL，默认线路，暂无域名。 */
export const defaultRecord: RecordSpec = {
  remark: '',
  domains: [],
  record_type: 'AAAA',
  content: '{ipv6Addr}',
  ttl: 0,
  line: '',
};

/** Webhook 的默认设置：不启用，POST，跳过返回内容检测。 */
export const defaultWebhook: WebhookSetting = {
  enabled: false,
  ignore_missing_var: false,
  url: '',
  method: 'POST',
  headers: '',
  body: '',
  retries: 0,
  skip_success_check: true,
  success_keyword: '',
};

/** 新建任务时的默认配置，与服务端默认值一致。 */
export const defaultTaskSpec: TaskSpec = {
  name: '',
  enabled: true,
  debug: false,
  mode: 'simple',
  provider: 'aliyun',
  zone: '',
  access_key_id: '',
  access_key_secret: '',
  force_sync_secs: 3600,
  first_delay_secs: 16,
  check_interval_secs: 36,
  api_network: 'tcp',
  api_proxy: '',
  ipv4: { ...defaultIpSetting },
  ipv6: { ...defaultIpSetting },
  records: [],
  webhook: { ...defaultWebhook },
};

/** 任务列表与加载配置时发现的问题（如无法解析的任务），问题非空时界面需提示用户修正 ddns.toml。 */
export interface TaskListResult {
  /** 全部任务。 */
  list: TaskView[];
  /** 配置问题提示，为空表示正常。 */
  warnings: string[];
}

/** 获取任务列表。 */
export async function listTasks(): Promise<TaskListResult> {
  const res = await get<{ list: TaskView[]; warnings?: string[] }>('/api/ddns/tasks');
  return { list: res.list, warnings: res.warnings ?? [] };
}

/** 新增任务，返回新任务的视图。 */
export async function createTask(spec: TaskSpec): Promise<TaskView> {
  const res = await post<{ task: TaskView }>('/api/ddns/tasks', spec);
  return res.task;
}

/** 修改任务，返回更新后的视图。 */
export async function updateTask(id: string, spec: TaskSpec): Promise<TaskView> {
  const res = await put<{ task: TaskView }>(`/api/ddns/tasks/${id}`, spec);
  return res.task;
}

/** 删除任务。 */
export async function deleteTask(id: string): Promise<void> {
  await del(`/api/ddns/tasks/${id}`);
}

/** 启用或停用任务，返回更新后的视图。 */
export async function setTaskEnabled(id: string, enabled: boolean): Promise<TaskView> {
  const res = await post<{ task: TaskView }>(`/api/ddns/tasks/${id}/enabled`, { enabled });
  return res.task;
}

/** 手动触发一次同步。同步在后台执行，结果通过任务列表的状态查看。 */
export async function triggerTask(id: string): Promise<void> {
  await post(`/api/ddns/tasks/${id}/sync`);
}

/** 同步日志中的一条域名结果。 */
export interface SyncLogRecord {
  /** 完整域名。 */
  fqdn: string;
  /** 记录类型。 */
  record_type: RecordType;
  /** 记录值。 */
  value: string;
  /** 同步状态。 */
  state: RecordState;
  /** 说明。 */
  message: string;
  /** 时间（Unix 秒）。 */
  updated_at: number;
}

/** 一条同步日志。 */
export interface SyncLog {
  /** 执行时间（Unix 秒）。 */
  time: number;
  /** 触发来源。 */
  trigger: LogTrigger;
  /** 本次 IPv4。 */
  ipv4: string;
  /** 本次 IPv6。 */
  ipv6: string;
  /** 调用了服务商接口的域名结果。 */
  records: SyncLogRecord[];
  /** 错误说明，成功时为空。 */
  error: string;
  /** Webhook 结果。 */
  webhook_state: WebhookState;
  /** Webhook 说明。 */
  webhook_message: string;
}

/** 域名定位：记录下标与域名文本，与服务端 `DomainTarget` 一致。 */
export interface DomainRef {
  /** 记录下标，对应任务的 records 数组。 */
  record: number;
  /** 域名文本，与配置中的完全一致。 */
  name: string;
}

/**
 * 按主域名把配置中的域名文本展开为完整域名，与服务端 `resolved_names` 的规则一致：
 * `@` 或主域名本身为根域名；以主域名为后缀的视为完整域名；其余视为相对名。
 */
export function resolveFqdn(name: string, zone: string): string {
  const root = zone.trim().replace(/\.+$/, '').toLowerCase();
  const value = name.trim().replace(/\.+$/, '').toLowerCase();
  if (value === '@' || value === root) {
    return root;
  }
  if (value.endsWith(`.${root}`)) {
    return value;
  }
  return `${value}.${root}`;
}

/** 获取任务的同步日志，最新的在前。 */
export async function getTaskLogs(id: string): Promise<SyncLog[]> {
  const res = await get<{ logs: SyncLog[] }>(`/api/ddns/tasks/${id}/logs`);
  return res.logs;
}

/** 设置单个域名的同步开关，返回更新后的任务。 */
export async function setDomainEnabled(id: string, ref: DomainRef, enabled: boolean): Promise<TaskView> {
  const res = await put<{ task: TaskView }>(`/api/ddns/tasks/${id}/domains/enabled`, { ...ref, enabled });
  return res.task;
}

/** 从任务中删除单个域名，返回更新后的任务。 */
export async function removeDomain(id: string, ref: DomainRef): Promise<TaskView> {
  const res = await post<{ task: TaskView }>(`/api/ddns/tasks/${id}/domains/remove`, ref);
  return res.task;
}

/** 立即执行单个域名的同步，在后台完成。 */
export async function syncDomain(id: string, ref: DomainRef): Promise<void> {
  await post(`/api/ddns/tasks/${id}/domains/sync`, ref);
}

/** 读取全局设置。 */
export async function getSettings(): Promise<DdnsSettings> {
  const res = await get<{ settings: DdnsSettings }>('/api/ddns/settings');
  return res.settings;
}

/** 保存全局设置。 */
export async function saveSettings(settings: DdnsSettings): Promise<DdnsSettings> {
  const res = await put<{ settings: DdnsSettings }>('/api/ddns/settings', settings);
  return res.settings;
}

/** 探测 IP：按给定设置获取一次公网 IP，用于配置时验证。 */
export async function testIp(ipv6: boolean, setting: IpSetting): Promise<string> {
  const res = await post<{ ip: string }>('/api/ddns/ip-test', { ipv6, setting });
  return res.ip;
}

/** 列出本机网卡名（已去重、按名称排序），供网卡名称下拉框选择。 */
export async function listNicNames(): Promise<string[]> {
  const res = await get<{ list: string[] }>('/api/ddns/nic-names');
  return res.list;
}

/** 网卡可选项：addresses 按序号顺序（第 1 个为下标 0），prefixes 为按网段前缀生成的正则。 */
export interface NicAddressOptions {
  /** 网卡上可用于公网的地址，顺序即序号顺序。 */
  addresses: string[];
  /** 按网段前缀生成的正则（IPv4 前三段、IPv6 前四段），可直接作为选择规则保存。 */
  prefixes: string[];
}

/**
 * 列出网卡上的可选地址与前缀正则。
 * 网卡名为空或网卡不存在时两者都为空数组，界面据此只保留“第一个可用地址”选项。
 */
export async function listNicAddresses(ipv6: boolean, nic: string): Promise<NicAddressOptions> {
  const res = await post<{ list: string[]; prefixes: string[] }>('/api/ddns/nic-addresses', { ipv6, nic });
  return { addresses: res.list, prefixes: res.prefixes };
}
