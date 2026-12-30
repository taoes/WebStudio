import type { LogResult, Network, RunStatus } from 'services/portforward';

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

/** 运行状态的展示文字与标签颜色。 */
export const STATUS_TEXT: Record<RunStatus, { text: string; theme: 'success' | 'default' | 'danger' }> = {
  running: { text: '运行中', theme: 'success' },
  stopped: { text: '已停止', theme: 'default' },
  error: { text: '错误', theme: 'danger' },
};

/** 访问日志结果的展示文字。 */
export const LOG_RESULT_TEXT: Record<LogResult, string> = {
  ok: '正常',
  rejected_ip: 'IP 被过滤',
  rejected_limit: '超出连接上限',
  connect_failed: '连接目标失败',
};

/** 把 Unix 秒格式化为本地时间字符串。 */
export function formatTime(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toLocaleString();
}
