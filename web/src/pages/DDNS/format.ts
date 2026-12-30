import type { LogTrigger, RecordState, WebhookState } from 'services/ddns';

/** 同步日志触发来源的展示文字与标签颜色。 */
export const LOG_TRIGGER_TEXT: Record<LogTrigger, { text: string; theme: 'primary' | 'success' | 'warning' }> = {
  auto: { text: '定时检测', theme: 'primary' },
  manual: { text: '手动同步', theme: 'success' },
  domain: { text: '单域名执行', theme: 'warning' },
};

/** 域名同步状态的展示文字与标签颜色。 */
export const RECORD_STATE_TEXT: Record<RecordState, { text: string; theme: 'success' | 'primary' | 'danger' | 'warning' | 'default' }> = {
  synced: { text: '已更新', theme: 'success' },
  unchanged: { text: '无需更新', theme: 'primary' },
  failed: { text: '失败', theme: 'danger' },
  paused: { text: '暂停', theme: 'warning' },
  waiting: { text: '等待更新', theme: 'default' },
};

/** Webhook 最近结果的展示文字与标签颜色。 */
export const WEBHOOK_STATE_TEXT: Record<WebhookState, { text: string; theme: 'success' | 'danger' | 'warning' | 'default' } | null> = {
  none: null,
  success: { text: 'Webhook 成功', theme: 'success' },
  failed: { text: 'Webhook 失败', theme: 'danger' },
  skipped: { text: 'Webhook 已跳过', theme: 'warning' },
};

/** 把 Unix 秒格式化为本地时间，0 或缺失时显示占位符。 */
export function formatUnix(seconds: number): string {
  if (!seconds) {
    return '—';
  }
  const date = new Date(seconds * 1000);
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(
    date.getMinutes(),
  )}:${pad(date.getSeconds())}`;
}

/** 判断模板是否引用了某个变量。 */
export function referencesVar(text: string, name: string): boolean {
  return text.includes(`{${name}}`);
}
