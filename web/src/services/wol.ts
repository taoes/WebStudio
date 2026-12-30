import { del, get, post, put } from 'utils/request';

/**
 * 网络唤醒接口的类型与调用封装，与服务端 `server/src/wol` 的 JSON 结构保持一致。
 * 接口字段在服务端为 snake_case，这里在 service 层转换为 camelCase。
 */

/** 一个网络唤醒设备。 */
export interface WolDevice {
  /** 设备 id，由服务端生成。 */
  id: string;
  /** 设备名称，服务端在留空时已使用第一个 MAC 地址补全。 */
  name: string;
  /** 网卡 MAC 地址列表，小写冒号格式，如 ea:75:7a:03:5b:c3。 */
  macs: string[];
  /** 广播地址列表（IPv4）。为空表示使用本机所有广播地址。 */
  broadcastIps: string[];
  /** 发送魔术包的 UDP 端口。 */
  port: number;
  /** 每个 MAC 的发送轮数。 */
  repeat: number;
  /** 最后修改时间（Unix 秒）。 */
  updatedAt: number;
}

/** 新增或修改设备的请求参数，MAC 与广播地址以原始文本提交，由服务端拆分与校验。 */
export interface WolDeviceSpec {
  /** 设备名称，可留空。 */
  name: string;
  /** 网卡 MAC 地址文本，可用空格、逗号、分号或换行分隔。 */
  macs: string;
  /** 广播地址文本，可留空。 */
  broadcastIps: string;
  /** 端口，留空时由服务端使用 9。 */
  port?: number;
  /** 重复次数，留空时由服务端使用 5。 */
  repeat?: number;
}

/** 唤醒结果。 */
export interface WolWakeResult {
  /** 实际发送到的广播地址。 */
  targets: string[];
}

/** 服务端返回的设备原始结构。 */
interface RawDevice {
  id: string;
  name: string;
  macs: string[];
  broadcast_ips: string[];
  port: number;
  repeat: number;
  updated_at: number;
}

const BASE = '/api/wol/devices';

/** 把服务端设备结构转换为前端结构。 */
function toDevice(raw: RawDevice): WolDevice {
  return {
    id: raw.id,
    name: raw.name,
    macs: raw.macs ?? [],
    broadcastIps: raw.broadcast_ips ?? [],
    port: raw.port,
    repeat: raw.repeat,
    updatedAt: raw.updated_at,
  };
}

/** 把前端参数转换为服务端请求体。端口与重复次数为空时不传，由服务端使用缺省值。 */
function toBody(spec: WolDeviceSpec) {
  return {
    name: spec.name,
    macs: spec.macs,
    broadcast_ips: spec.broadcastIps,
    port: spec.port,
    repeat: spec.repeat,
  };
}

/** 读取全部设备与配置提示。 */
export async function listWolDevices(): Promise<{ devices: WolDevice[]; warnings: string[] }> {
  const res = await get<{ ret: number; devices: RawDevice[]; warnings: string[] }>(BASE);
  return {
    devices: (res.devices ?? []).map(toDevice),
    warnings: res.warnings ?? [],
  };
}

/** 新增设备。 */
export async function createWolDevice(spec: WolDeviceSpec): Promise<WolDevice> {
  const res = await post<{ ret: number; device: RawDevice }>(BASE, toBody(spec));
  return toDevice(res.device);
}

/** 修改设备。 */
export async function updateWolDevice(id: string, spec: WolDeviceSpec): Promise<WolDevice> {
  const res = await put<{ ret: number; device: RawDevice }>(`${BASE}/${encodeURIComponent(id)}`, toBody(spec));
  return toDevice(res.device);
}

/** 删除设备。 */
export function deleteWolDevice(id: string): Promise<{ ret: number }> {
  return del<{ ret: number }>(`${BASE}/${encodeURIComponent(id)}`);
}

/** 向设备发送唤醒包。服务端找不到匹配的广播地址时返回错误，信息来自服务端 msg。 */
export async function wakeWolDevice(id: string): Promise<WolWakeResult> {
  const res = await post<{ ret: number; targets: string[] }>(`${BASE}/${encodeURIComponent(id)}/wake`, {});
  return { targets: res.targets ?? [] };
}
