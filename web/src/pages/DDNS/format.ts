import type { LogTrigger, RecordState, WebhookState } from 'services/ddns';
import { t } from 'i18n';

/**
 * 同步日志触发来源的展示文字与标签颜色。
 * 以函数形式提供：文字需要在调用时翻译，模块加载时求值会固定为当时的语言。
 */
export const getLogTriggerText = (): Record<LogTrigger, { text: string; theme: 'primary' | 'success' | 'warning' }> => ({
  auto: { text: t('定时检测'), theme: 'primary' },
  manual: { text: t('手动同步'), theme: 'success' },
  domain: { text: t('单域名执行'), theme: 'warning' },
});

/** 域名同步状态的展示文字与标签颜色，同样在调用时翻译。 */
export const getRecordStateText = (): Record<RecordState, { text: string; theme: 'success' | 'primary' | 'danger' | 'warning' | 'default' }> => ({
  synced: { text: t('已更新'), theme: 'success' },
  unchanged: { text: t('无需更新'), theme: 'primary' },
  failed: { text: t('失败'), theme: 'danger' },
  paused: { text: t('暂停'), theme: 'warning' },
  waiting: { text: t('等待更新'), theme: 'default' },
});

/** Webhook 最近结果的展示文字与标签颜色，同样在调用时翻译；none 不显示标签，故为 null。 */
export const getWebhookStateText = (): Record<WebhookState, { text: string; theme: 'success' | 'danger' | 'warning' | 'default' } | null> => ({
  none: null,
  success: { text: t('Webhook 成功'), theme: 'success' },
  failed: { text: t('Webhook 失败'), theme: 'danger' },
  skipped: { text: t('Webhook 已跳过'), theme: 'warning' },
});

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
