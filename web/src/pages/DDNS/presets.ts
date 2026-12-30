import type { WebhookSetting } from 'services/ddns';

/**
 * Webhook 常见服务商的预设。选择后填充请求方法、请求头与请求体，接口地址需要用户自己填写（含访问令牌）。
 * 预设中的 {变量} 由服务端在发送时替换，例如 {ipv6Addr}、{domains}、{time}。
 */
export interface WebhookPreset {
  /** 预设名称。 */
  label: string;
  /** 填充的设置片段。 */
  values: Pick<WebhookSetting, 'method' | 'headers' | 'body' | 'skip_success_check' | 'success_keyword'>;
}

/** 预设列表。 */
export const WEBHOOK_PRESETS: WebhookPreset[] = [
  {
    label: '钉钉机器人（Markdown）',
    values: {
      method: 'POST',
      headers: 'Content-Type: application/json',
      // 请求体中的换行用 JSON 转义写法，保证发送出去的是合法 JSON。
      body: [
        '{',
        '  "msgtype": "markdown",',
        '  "markdown": {',
        '    "title": "DDNS 域名同步反馈",',
        '    "text": "### DDNS 域名同步反馈\\n\\n- 任务：{taskName}\\n- 域名：{domains}\\n- IPv4：{ipv4Addr}\\n- IPv6：{ipv6Addr}\\n- 时间：{time}"',
        '  }',
        '}',
      ].join('\n'),
      skip_success_check: false,
      success_keyword: 'errcode":0',
    },
  },
  {
    label: '通用 JSON',
    values: {
      method: 'POST',
      headers: 'Content-Type: application/json',
      body: '{"task":"{taskName}","domains":"{domains}","ipv4":"{ipv4Addr}","ipv6":"{ipv6Addr}","time":"{time}"}',
      skip_success_check: true,
      success_keyword: '',
    },
  },
];
