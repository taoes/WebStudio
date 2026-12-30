import { del, get, post, put } from 'utils/request';

/**
 * IP 访问管理接口的类型与调用封装，与服务端 `server/src/ipaccess` 的 JSON 结构保持一致。
 * 接口字段在服务端为 snake_case，这里在 service 层转换为 camelCase。
 */

/**
 * 访问模式：
 * - off：不限制；
 * - whitelist：只允许白名单内的 IP 访问；
 * - blacklist：拒绝黑名单内的 IP 访问。
 * 服务端始终放行回环地址（127.0.0.0/8、::1），避免锁死本机。
 */
export type IpAccessMode = 'off' | 'whitelist' | 'blacklist';

/** 名单种类，与接口路径中的 kind 一致。 */
export type IpRuleKind = 'whitelist' | 'blacklist';

/** 名单中的一条规则。 */
export interface IpRule {
  /** 规则 id，由服务端生成。 */
  id: string;
  /** IP 地址或网段，支持 IPv4 与 IPv6，例如 192.168.1.10 或 10.0.0.0/8。 */
  ip: string;
  /** 备注，可为空字符串。 */
  remark: string;
}

/** IP 访问管理页面需要的全部数据。 */
export interface IpAccessState {
  /** 当前访问模式。 */
  mode: IpAccessMode;
  /** 白名单规则。 */
  whitelist: IpRule[];
  /** 黑名单规则。 */
  blacklist: IpRule[];
  /** 当前请求方的客户端 IP，仅作参考展示。 */
  clientIp: string;
}

/** 新增或修改规则的请求参数。 */
export interface IpRuleSpec {
  /** IP 地址或网段。 */
  ip: string;
  /** 备注。 */
  remark: string;
}

const BASE = '/api/ipaccess';

/** 读取访问模式、两个名单与当前客户端 IP。 */
export async function getIpAccess(): Promise<IpAccessState> {
  const res = await get<{
    ret: number;
    mode: IpAccessMode;
    whitelist: IpRule[];
    blacklist: IpRule[];
    client_ip: string;
  }>(BASE);
  return {
    mode: res.mode ?? 'off',
    whitelist: res.whitelist ?? [],
    blacklist: res.blacklist ?? [],
    clientIp: res.client_ip ?? '',
  };
}

/** 修改访问模式。服务端会校验防锁死规则，失败时错误信息来自服务端 msg。 */
export function setIpAccessMode(mode: IpAccessMode): Promise<{ ret: number; mode: IpAccessMode }> {
  return put<{ ret: number; mode: IpAccessMode }>(`${BASE}/mode`, { mode });
}

/** 新增一条白名单或黑名单规则。 */
export function addIpRule(kind: IpRuleKind, spec: IpRuleSpec): Promise<{ ret: number; rule: IpRule }> {
  return post<{ ret: number; rule: IpRule }>(`${BASE}/${kind}`, spec);
}

/** 修改一条白名单或黑名单规则。 */
export function updateIpRule(kind: IpRuleKind, id: string, spec: IpRuleSpec): Promise<{ ret: number; rule: IpRule }> {
  return put<{ ret: number; rule: IpRule }>(`${BASE}/${kind}/${encodeURIComponent(id)}`, spec);
}

/** 删除一条白名单或黑名单规则。 */
export function deleteIpRule(kind: IpRuleKind, id: string): Promise<{ ret: number }> {
  return del<{ ret: number }>(`${BASE}/${kind}/${encodeURIComponent(id)}`);
}
