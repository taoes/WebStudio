/**
 * 网络唤醒页面共用的输入校验。服务端仍会做最终校验，这里只为表单给出即时提示。
 */

/** 设备名称最多字符数，与服务端 `MAX_NAME_CHARS` 一致。 */
export const NAME_MAX_LENGTH = 32;

/** 端口的取值范围。 */
export const PORT_MIN = 1;
export const PORT_MAX = 65535;
/** 端口缺省值，与服务端 `DEFAULT_PORT` 一致。 */
export const PORT_DEFAULT = 9;

/** 重复次数的取值范围，与服务端 `MAX_REPEAT` 一致。 */
export const REPEAT_MIN = 1;
export const REPEAT_MAX = 10;
/** 重复次数缺省值，与服务端 `DEFAULT_REPEAT` 一致。 */
export const REPEAT_DEFAULT = 5;

/** 把文本拆分为记录：空白、英文或中文的逗号与分号都可以作为分隔符。 */
export function splitTokens(text: string): string[] {
  return text.split(/[\s,，;；]+/).filter((token) => token.length > 0);
}

/** 是否为合法的 MAC 地址（分隔符可以是 `:` 或 `-`，每段两位十六进制）。 */
export function isValidMac(text: string): boolean {
  return /^([0-9a-f]{2}[:-]){5}[0-9a-f]{2}$/i.test(text);
}

/** 是否为合法的 IPv4 地址。 */
export function isValidIpv4(text: string): boolean {
  const parts = text.split('.');
  return parts.length === 4 && parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255);
}
