/**
 * 英文字典（文件服务）：共享目录、用户列表、WebDAV 页面及菜单文字。
 * 键为中文原文（必须与代码中 t() 的参数逐字相同），值为英文译文。
 */
const dict: Record<string, string> = {
  // 菜单与页面标题
  '文件服务': 'File Services',
  '共享目录': 'Shared Folders',
  '用户列表': 'Users',
  'FTP': 'FTP',
  'DLNA': 'DLNA',
  'WebDAV': 'WebDAV',
  '添加共享目录': 'Add Shared Folder',
  '编辑共享目录': 'Edit Shared Folder',
  '添加用户': 'Add User',
  '编辑用户': 'Edit User',
  '共享目录是 WebDAV、FTP、DLNA 等服务共用的文件来源，修改后即时生效。':
    'Shared folders are the file sources used by WebDAV, FTP and DLNA. Changes take effect immediately.',
  '文件服务账号与管理后台账号相互独立，密码仅以哈希形式保存。':
    'File service accounts are independent from admin accounts. Passwords are stored as hashes only.',
  '默认关闭。WebDAV 使用文件服务用户的账号与共享目录授权登录；公网访问请通过 HTTPS 反向代理，避免密码明文传输。':
    'Disabled by default. WebDAV logs in with file service accounts and the folders granted to them. For public access, use an HTTPS reverse proxy to avoid sending passwords in plain text.',

  // 表单
  '名称只能包含字母、数字、下划线和连字符，长度 1-32 位': 'The name may only contain letters, digits, underscores and hyphens, 1-32 characters',
  '本地路径必须是绝对路径': 'The local path must be an absolute path',
  '客户端访问时使用的路径名，例如 movies，字母、数字、下划线和连字符，1-32 位':
    'Path name used by clients, e.g. movies. Letters, digits, underscores and hyphens, 1-32 characters',
  '服务器上的绝对路径，例如 /volume1/media': 'Absolute path on the server, e.g. /volume1/media',
  '用户名只能包含字母、数字、点、下划线和连字符，长度 1-32 位':
    'The username may only contain letters, digits, dots, underscores and hyphens, 1-32 characters',
  '新增用户必须设置密码': 'A password is required for new users',
  '留空表示不修改密码': 'Leave blank to keep the current password',
  '不修改请留空': 'Leave blank to keep',
  '授权目录': 'Granted Folders',
  '只有勾选的共享目录可被该用户访问；可写开关关闭时为只读':
    'Only checked folders are accessible to this user. When "Writable" is off, access is read-only',
  '暂无共享目录，请先在「共享目录」中添加': 'No shared folders yet. Add one in "Shared Folders" first',
  '可写': 'Writable',
  '只读': 'Read-only',
  '未授权': 'No access',
  '监听 IP': 'Listen IP',
  '监听 IP 格式不正确，例如 0.0.0.0': 'Invalid listen IP, e.g. 0.0.0.0',
  '0.0.0.0 表示全部地址；没有特殊需求无需修改': '0.0.0.0 means all addresses. No change needed unless required',
  '端口': 'Port',
  '端口范围为 1024-65535': 'Port range is 1024-65535',
  '建议范围 1024-65535': 'Recommended range 1024-65535',
  '运行中': 'Running',
  '未启动': 'Not started',
  '运行状态': 'Status',
  '启用': 'Enabled',
  '密码': 'Password',
  '用户名': 'Username',
  '本地路径': 'Local Path',
  '名称': 'Name',
  '搜索名称或路径': 'Search name or path',
  '搜索用户名': 'Search username',
  '暂无共享目录，点击「添加共享目录」开始配置': 'No shared folders yet. Click "Add Shared Folder" to start',
  '暂无文件服务用户，点击「添加用户」开始配置': 'No file service users yet. Click "Add User" to start',
  '确认删除共享目录「{name}」？相关用户的授权会一并移除。':
    'Delete shared folder "{name}"? Grants to this folder will also be removed from users.',
  '确认删除用户「{name}」？': 'Delete user "{name}"?',

  // 操作结果
  '共享目录已保存': 'Shared folder saved',
  '共享目录已添加': 'Shared folder added',
  '共享目录已删除': 'Shared folder deleted',
  '用户已保存': 'User saved',
  '用户已添加': 'User added',
  '用户已删除': 'User deleted',
  'WebDAV 设置已保存': 'WebDAV settings saved',
  '读取文件服务配置失败': 'Failed to load file service settings',
  '保存设置失败': 'Failed to save settings',
  '操作': 'Actions',
  'fileservice.toml 存在 {n} 处问题（已跳过，原始内容保留在文件中），请修正后重启服务：':
    'fileservice.toml has {n} issue(s). They were skipped and the original content is kept in the file. Fix them and restart the service:',
  // FTP 页面
  'FTP 服务开关': 'FTP Service',
  '服务类型': 'IP Version',
  '监听端口': 'Control Port',
  '建议端口设置范围(1024-65535)': 'Recommended port range: 1024-65535',
  '被动模式起始端口': 'Passive Port Start',
  '被动模式终止端口': 'Passive Port End',
  '防火墙自动放行': 'Auto Open Firewall',
  '仅支持 Linux iptables / ip6tables 环境；如未能成功放行请手动操作': 'Linux iptables / ip6tables only. If opening fails, open the ports manually.',
  '显示更多设置参数': 'Show Advanced Settings',
  '被动模式对外地址': 'Passive Advertised Address',
  'NAT 或多网卡时填写对外 IPv4 地址；留空使用控制连接的本地地址': 'Set the public IPv4 address behind NAT or with multiple NICs. Leave empty to use the control connection address.',
  '被动模式对外地址需为 IPv4 地址，或留空': 'The passive advertised address must be an IPv4 address or empty',
  '被动模式结束端口不能小于起始端口': 'Passive end port must not be smaller than the start port',
  '控制端口不能位于被动模式端口段内': 'The control port must not be inside the passive port range',
  'FTP 设置已保存': 'FTP settings saved',
  '防火墙状态': 'Firewall',
  '已放行': 'Opened',
  '未放行': 'Not opened',
  '默认关闭。FTP 使用文件服务用户的账号与共享目录授权登录，密码以明文传输，公网请优先使用 WebDAV over HTTPS。':
    'Off by default. FTP uses file service accounts and shared folder grants. Passwords are sent in plain text; for public access prefer WebDAV over HTTPS.',
  '后端未返回 FTP 设置，当前运行的 WebStudio 服务版本可能较旧。请重新编译并重启后端，然后刷新页面。':
    'The backend did not return FTP settings; the running WebStudio server may be outdated. Rebuild and restart the backend, then refresh the page.',
  // DLNA 页面
  '设备名称': 'Device Name',
  '电视或播放器上显示的名称': 'Name shown on TVs and players',
  'HTTP 端口': 'HTTP Port',
  '建议范围 1024-65535，缺省 8200': 'Recommended range 1024-65535, default 8200',
  '勾选后才会对外提供；修改目录列表后需要保存': 'Only checked folders are served. Save after changing the list.',
  '设备名称需为 1-64 个字符': 'Device name must be 1-64 characters',
  'DLNA 设置已保存': 'DLNA settings saved',
  '默认关闭。DLNA 没有登录认证，局域网内任何设备都可以浏览并播放下方选中的目录，请只在可信网络中开启。共享内容只读。':
    'Off by default. DLNA has no login. Any device on the LAN can browse and play the selected folders, so enable it only on trusted networks. Shared content is read-only.',
  '后端未返回 DLNA 设置，当前运行的 WebStudio 服务版本可能较旧。请重新编译并重启后端，然后刷新页面。':
    'The backend did not return DLNA settings; the running WebStudio server may be outdated. Rebuild and restart the backend, then refresh the page.',
  '协议服务': 'Protocols',
  'SMB 支持尚未实现，当前仅保留入口。': 'SMB support is not implemented yet. This tab is a placeholder.',
};

export default dict;
