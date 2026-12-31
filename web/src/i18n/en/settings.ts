/**
 * 英文字典（设置页与顶栏用户名）：键为中文原文，必须与代码中 t() 的参数逐字相同。
 * “系统管理员”是默认管理员账号 admin 的显示名称，顶栏用户名与设置页共用此译文。
 */
const dict: Record<string, string> = {
  界面设置: 'Interface',
  界面语言: 'Interface Language',
  侧边导航: 'Side Navigation',
  顶部导航: 'Top Navigation',
  混合导航: 'Mixed Navigation',
  语言: 'Language',
  '切换后立即生效，并记住本次选择。': 'Takes effect immediately and your choice is remembered.',
  系统管理员: 'Admin',
  通知设置: 'Notification Settings',
  启用通知: 'Enable Notifications',
  'Webhook 地址': 'Webhook URL',
  请求方法: 'Method',
  请求头: 'Headers',
  '每行一个，格式为 Key: Value': 'One per line, in the format Key: Value',
  请求体模板: 'Body Template',
  '可用变量：{event} 事件类型、{message} 事件内容、{time} 发生时间':
    'Variables: {event} event type, {message} event content, {time} time of occurrence',
  重试次数: 'Retries',
  '发送失败后的重试次数，最多 10 次': 'Number of retries after a failed send, up to 10',
  发送测试: 'Send Test',
};

export default dict;
