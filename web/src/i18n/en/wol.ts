/**
 * 英文字典（网络唤醒）：网络唤醒设备列表与添加设备弹窗。
 * 键为中文原文（必须与代码中 t() 的参数逐字相同），值为英文译文。
 * 与 common 等文件重复的键（如 刷新、编辑、删除、取消）以 common 为准，这里不重复维护。
 */
const dict: Record<string, string> = {
  添加设备: 'Add Device',
  编辑设备: 'Edit Device',
  设备已添加: 'Device added',
  设备已保存: 'Device saved',
  设备已删除: 'Device deleted',
  暂无设备: 'No devices',
  '点击「添加设备」，填写网卡 MAC 地址后即可唤醒': 'Click "Add Device" and enter the NIC MAC address to wake it up.',
  '确认删除设备「{name}」？': 'Delete device "{name}"?',
  唤醒: 'Wake',
  '唤醒包已发送到：{targets}': 'Wake packet sent to: {targets}',
  发送唤醒包失败: 'Failed to send wake packet',
  读取设备列表失败: 'Failed to load devices',
  '广播地址：{ips}': 'Broadcast: {ips}',
  本机所有广播地址: 'All local broadcast addresses',
  '端口 {port}': 'Port {port}',
  '重复 {repeat} 次': 'Repeat {repeat}×',

  设备名称: 'Device Name',
  '可选，留空时使用第一个 MAC 地址': 'Optional. Defaults to the first MAC address if empty.',
  网卡MAC: 'NIC MAC',
  '每行一个，支持用空格、逗号或分号分隔，例如 ea:75:7a:03:5b:c3':
    'One per line; separate with spaces, commas or semicolons, e.g. ea:75:7a:03:5b:c3',
  魔术包广播地址: 'Magic Packet Broadcast',
  '可选。留空时向本机所有广播地址发送；填写时只发送到与本机网段匹配的地址':
    'Optional. If empty, sent to all local broadcast addresses; if set, only sent to addresses in a matching local subnet.',
  端口: 'Port',
  '魔术包发送的 UDP 端口，常用 9 或 7': 'UDP port for the magic packet, commonly 9 or 7',
  重复次数: 'Repeat Count',
  '每个 MAC 的发送轮数，每轮之间间隔约 100 毫秒': 'Sending rounds per MAC, about 100 ms apart',

  '设备名称不能超过 {max} 个字符': 'Device name must be at most {max} characters',
  '请填写至少一个网卡 MAC 地址': 'Enter at least one NIC MAC address',
  'MAC 地址格式不正确：{mac}': 'Invalid MAC address: {mac}',
  '广播地址不是合法的 IPv4 地址：{ip}': 'Invalid IPv4 broadcast address: {ip}',
  '端口必须在 {min} 到 {max} 之间': 'Port must be between {min} and {max}',
  '重复次数必须在 {min} 到 {max} 之间': 'Repeat count must be between {min} and {max}',
};

export default dict;
