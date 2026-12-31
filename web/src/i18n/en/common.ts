/**
 * 英文字典（通用）：布局、顶栏、侧栏菜单与路由标题、登录、修改密码、404 与占位页、请求错误。
 * 键为中文原文（必须与代码中 t() 的参数逐字相同），值为英文译文。
 */
const dict: Record<string, string> = {
  // 侧栏与顶栏菜单（路由标题）
  '总览': 'Overview',
  '程序日志': 'Program Logs',
  '端口转发': 'Port Forwarding',
  '转发规则': 'Forwarding Rules',
  '转发设置': 'Forwarding Settings',
  '反向代理': 'Reverse Proxy',
  'Web 服务': 'Web Service',
  '服务列表': 'Service List',
  '动态域名': 'Dynamic DNS',
  '域名列表': 'Domain List',
  '域名设置': 'Domain Settings',
  '内网穿透': 'Tunneling',
  'STUN': 'STUN',
  'Cloudflare Tunnel': 'Cloudflare Tunnel',
  'FRP': 'FRP',
  '网络唤醒': 'Wake on LAN',
  '网络唤醒设备列表': 'WoL Devices',
  '网络唤醒设置': 'WoL Settings',
  '安全相关': 'Security',
  'IP过滤设置': 'IP Filter Settings',
  '白名单设置': 'Whitelist Settings',
  '白名单列表': 'Whitelist',
  '黑名单列表': 'Blacklist',
  'SSL证书': 'SSL Certificates',
  '系统设置': 'System Settings',
  '复制': 'Copy',
  '已复制': 'Copied',
  '复制失败': 'Copy failed',
  '在新标签页打开': 'Open in new tab',
  '无法直接打开': 'Cannot open directly',
  '开关': 'Switch',
  '关于': 'About',
  '修改密码': 'Change Password',

  // 布局与顶栏
  '极速服务，安全护航': 'Fast service, secure guard',
  '代码仓库': 'Repository',
  '帮助文档': 'Documentation',
  '未登录': 'Not signed in',
  '个人中心': 'Profile',
  '退出登录': 'Sign out',
  '页面设置': 'Page settings',
  '请输入搜索内容': 'Search',
  'WebStudio © {year}': 'WebStudio © {year}',

  // 页面设置抽屉
  '页面配置': 'Page Settings',
  '主题模式': 'Theme',
  '明亮': 'Light',
  '黑暗': 'Dark',
  '跟随系统': 'System',
  '菜单主题': 'Menu Theme',
  '跟随主题': 'Follow theme',
  '主题色': 'Theme Color',
  '导航布局': 'Navigation Layout',
  '元素开关': 'Visibility',
  '显示 Header': 'Show Header',
  '显示 Breadcrumbs': 'Show Breadcrumbs',
  '显示 Footer': 'Show Footer',

  // 登录页
  '欢迎登录': 'Welcome back',
  'WebStudio 管理后台': 'WebStudio Admin',
  '请输入用户名': 'Please enter a username',
  '请输入密码': 'Please enter a password',
  '显示密码': 'Show password',
  '隐藏密码': 'Hide password',
  '记住账号': 'Remember username',
  '登录': 'Sign in',
  '登录成功': 'Signed in',
  '登录失败': 'Sign-in failed',

  // 修改密码
  '原密码': 'Current password',
  '新密码': 'New password',
  '确认新密码': 'Confirm new password',
  '请输入原密码': 'Enter your current password',
  '请输入新密码': 'Enter a new password',
  '请再次输入新密码': 'Enter the new password again',
  '再次输入新密码': 'Enter the new password again',
  '{min} 到 {max} 个字符': '{min} to {max} characters',
  '新密码至少 {n} 位': 'New password must be at least {n} characters',
  '新密码不能超过 {n} 位': 'New password must be at most {n} characters',
  '两次输入的新密码不一致': 'The two new passwords do not match',
  '新密码不能与原密码相同': 'The new password must differ from the current one',
  '确认修改': 'Save changes',
  '密码已修改，请使用新密码重新登录': 'Password changed. Please sign in again with the new password.',
  '修改密码失败': 'Failed to change password',

  // 404 与占位页
  '页面不存在': 'Page not found',
  '你访问的页面不存在，请从左侧菜单选择功能。': 'The page you requested does not exist. Choose a feature from the left menu.',
  '该功能尚未实现，对应 lucky 管理后台页面': 'This feature is not implemented yet. See the lucky admin page',
  '。': '.',

  // 接口请求
  '请求失败': 'Request failed',
  '网络请求失败': 'Network request failed',
};

export default dict;
