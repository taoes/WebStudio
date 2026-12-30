/**
 * 总览页的数值格式化。
 * 口径与截图保持一致：内存、流量按 1024 进制；速率的 KB/s 按 1024 换算，Kbps 按 1000 换算（bit）。
 */

const KB = 1024;
const MB = KB * 1024;
const GB = MB * 1024;

/** 字节数格式化为 GB / MB / KB 文本，保留两位小数。 */
export function formatBytes(bytes: number): string {
  if (bytes >= GB) {
    return `${(bytes / GB).toFixed(2)} GB`;
  }
  if (bytes >= MB) {
    return `${(bytes / MB).toFixed(2)} MB`;
  }
  return `${(bytes / KB).toFixed(2)} KB`;
}

/** 速率（字节/秒）格式化为主显示（KB/s）与副显示（Kbps）两部分。 */
export function formatRate(bps: number): { value: string; sub: string } {
  return {
    value: (bps / KB).toFixed(2),
    sub: `${((bps * 8) / 1000).toFixed(2)} Kbps`,
  };
}

/** 字节/秒换算为 Mbps，用于网速趋势图的纵轴。 */
export function toMbps(bps: number): number {
  return (bps * 8) / 1_000_000;
}

/** 百分比保留两位小数，如 6.77。 */
export function formatPercent(value: number): string {
  return value.toFixed(2);
}

/** Unix 毫秒格式化为本地时间 `YYYY-MM-DD HH:mm:ss`；0 或非法值显示占位符。 */
export function formatDateTime(ms: number): string {
  if (!ms) {
    return '—';
  }
  const date = new Date(ms);
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(
    date.getMinutes(),
  )}:${pad(date.getSeconds())}`;
}
