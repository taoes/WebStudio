import type { LogResult, Network, RunStatus } from 'services/portforward';
import { t } from 'i18n';

/**
 * 把字节数格式化为人类可读的字符串，例如 `1.23 MB`。
 * 1024 为进制，与服务端限速按 KB = 1024 字节的口径一致。
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 B';
  }
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${value.toFixed(index === 0 ? 0 : 2)} ${units[index]}`;
}

/** 转发类型的展示文字，与 lucky 界面保持一致。 */
export const NETWORK_OPTIONS: { label: string; value: Network }[] = [
  { label: 'tcp4', value: 'tcp4' },
  { label: 'tcp6', value: 'tcp6' },
  { label: 'udp4', value: 'udp4' },
  { label: 'udp6', value: 'udp6' },
];

/**
 * 运行状态的展示文字与标签颜色。
 * text 用 getter 实现：每次读取时才调用 t()，切换语言后重新渲染即可显示当前语言的译文。
 */
export const STATUS_TEXT: Record<RunStatus, { text: string; theme: 'success' | 'default' | 'danger' }> = {
  running: { get text() { return t('运行中'); }, theme: 'success' },
  stopped: { get text() { return t('已停止'); }, theme: 'default' },
  error: { get text() { return t('错误'); }, theme: 'danger' },
};

/**
 * 访问日志结果的展示文字。使用 getter 保持原有的对象用法不变（如 Logs 页直接按键取值），
 * 同时保证每次读取都按当前语言翻译。
 */
export const LOG_RESULT_TEXT: Record<LogResult, string> = {
  get ok() { return t('正常'); },
  get rejected_ip() { return t('IP 被过滤'); },
  get rejected_limit() { return t('超出连接上限'); },
  get connect_failed() { return t('连接目标失败'); },
};

/**
 * 把 Unix 秒格式化为本地时间 `YYYY-MM-DD HH:mm:ss`（24 小时制）。
 * 不使用 toLocaleString：它的结果随浏览器语言变化（如英文下为 12 小时制），日志列表需要固定格式。
 */
export function formatTime(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(
    date.getMinutes(),
  )}:${pad(date.getSeconds())}`;
}
