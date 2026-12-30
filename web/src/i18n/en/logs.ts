/**
 * 英文字典（logs）。键为中文原文，值为英文译文。
 */
const dict: Record<string, string> = {
  // 程序日志页（pages/Logs/index.tsx）
  '程序日志': 'Program Logs',
  '刷新': 'Refresh',
  '日志类型': 'Log Type',
  '端口转发访问日志': 'Port forwarding access log',
  '动态域名同步日志': 'DDNS sync log',
  '动态域名 · 同步日志': 'DDNS · Sync Log',
  '尚未配置动态域名任务，或暂无同步记录': 'No DDNS tasks configured, or no sync records yet',
  '端口转发 · 访问日志': 'Port Forwarding · Access Log',
  '暂无访问记录': 'No access records',
  '尚未配置端口转发规则': 'No port forwarding rules configured',
  '转发规则': 'Forwarding Rules',
  '请选择转发规则': 'Select a rule',
  '暂无转发规则': 'No rules yet',
  '关键词过滤，例如地址、结果、错误': 'Filter by keyword, e.g. address, result, error',
  '匹配 {matched} / {total} 条': 'Matched {matched} / {total}',
  '读取访问日志失败': 'Failed to load access logs',
  '读取同步日志失败': 'Failed to load sync logs',
  '读取日志失败': 'Failed to load logs',
  '{name}：{error}': '{name}: {error}',
  '；': '; ',
  // 表格列标题
  '时间': 'Time',
  '协议': 'Protocol',
  '客户端': 'Client',
  '目标': 'Target',
  '上行': 'Upload',
  '下行': 'Download',
  '耗时(ms)': 'Duration (ms)',
  '结果': 'Result',
  '任务': 'Task',
  '来源': 'Source',
  '获取到的 IP': 'Detected IP',
  '域名结果': 'Results',
  '错误': 'Error',
  'IPv4：': 'IPv4: ',
  'IPv6：': 'IPv6: ',
};

export default dict;
