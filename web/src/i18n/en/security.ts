/**
 * 英文字典（安全相关）：SSL 证书与 IP 访问管理页面。
 * 键为中文原文（必须与代码中 t() 的参数逐字相同），值为英文译文。
 */
const dict: Record<string, string> = {
  // 菜单与页面标题（白名单列表、黑名单列表、SSL证书 等与 common 共用）
  'IP访问管理': 'IP Access Control',
  '访问设置': 'Access Settings',

  // SSL 证书：列表
  '证书用于为 WebStudio 启用 HTTPS。ACME 证书通过 Cloudflare DNS-01 验证自动申请，并可按设置自动续期。':
    'Certificates enable HTTPS for WebStudio. ACME certificates are issued and renewed automatically through Cloudflare DNS-01 validation.',
  '证书目录中存在 {n} 处问题（已跳过），请检查对应文件：': '{n} problem(s) found in the certificate directory (skipped). Please check the files:',
  '暂无证书，点击「添加证书」开始配置': 'No certificates yet. Click "Add Certificate" to start',
  '添加证书': 'Add Certificate',
  '添加方式': 'Method',
  '有效期': 'Validity',
  '已过期': 'Expired',
  '即将过期': 'Expiring soon',
  '重新申请': 'Re-issue',
  '导出': 'Export',
  '导出失败': 'Export failed',
  '只有状态为“已就绪”的证书可以导出': 'Only certificates with status "Ready" can be exported',
  '重新申请失败': 'Re-issue failed',
  '已开始重新申请，请稍候': 'Re-issue started, please wait',
  '删除证书': 'Delete Certificate',
  '确认删除证书「{name}」？删除后不可恢复，使用该证书的服务将无法继续使用它。':
    'Delete certificate "{name}"? This cannot be undone, and services using it will no longer be able to use it.',
  '证书已删除': 'Certificate deleted',
  '读取证书列表失败': 'Failed to load certificates',
  '已就绪': 'Ready',
  '申请中': 'Issuing',
  'ACME': 'ACME',
  '文件': 'File',
  '粘贴': 'Paste',
  '自定义': 'Custom',
  '自签证书（仅测试）': 'Self-signed (test only)',
  "Let's Encrypt": "Let's Encrypt",
  "Let's Encrypt（测试环境）": "Let's Encrypt (staging)",

  // SSL 证书：添加弹窗
  '证书备注': 'Remark',
  '可选，留空时使用第一个域名作为备注': 'Optional. Leave blank to use the first domain as the remark',
  '选择要上传的证书文件': 'Choose Certificate File',
  '选择要上传的Key文件': 'Choose Key File',
  '证书（PEM）': 'Certificate (PEM)',
  '私钥（PEM）': 'Private Key (PEM)',
  '证书颁发机构': 'Certificate Authority',
  "Let's Encrypt（测试环境，证书不受信任）": "Let's Encrypt (staging, certificates are not trusted)",
  '自签证书（仅测试，不会被浏览器信任）': 'Self-signed (test only, browsers will not trust it)',
  'ACME 目录 URL': 'ACME Directory URL',
  '例如 https://acme.example.com/directory': 'e.g. https://acme.example.com/directory',
  'EAB 认证': 'EAB Authentication',
  'ZeroSSL 需要 EAB 凭据，请开启并填写下方的 Key ID 与 HMAC Key':
    'ZeroSSL requires EAB credentials. Enable EAB and fill in the Key ID and HMAC Key below.',
  '验证方式': 'Validation',
  '创建令牌 -> 编辑区域 DNS（使用模板）': 'Create a token -> Edit zone DNS (use the template)',
  '注意！全局 token 是无法使用的': 'Warning! Global API keys cannot be used',
  '域名/IP列表': 'Domains / IPs',
  '一行一条域名，支持通配符域名，例如 *.abc.com': 'One domain per line. Wildcards are supported, e.g. *.abc.com',
  '自签证书允许填写 IP': 'Self-signed certificates accept IP addresses',
  '电子邮箱': 'Email',
  '留空表示使用 ACME 预设客户端邮箱': 'Leave blank to use the default ACME client email',
  '算法选择': 'Key Algorithm',
  '自动续期': 'Auto Renew',
  '请选择要上传的证书文件与 Key 文件': 'Please select the certificate file and key file to upload',
  '请填写证书（PEM）与私钥（PEM）': 'Please enter the certificate (PEM) and private key (PEM)',
  '请至少填写一个域名或 IP': 'Please enter at least one domain or IP',
  '请填写正确的 ACME 目录 URL，以 http:// 或 https:// 开头': 'Enter a valid ACME directory URL starting with http:// or https://',
  '开启 EAB 认证时需填写 EAB Key ID 与 EAB HMAC Key': 'EAB Key ID and EAB HMAC Key are required when EAB is enabled',
  '请填写 Cloudflare Token': 'Please enter the Cloudflare Token',
  '读取文件失败，请重新选择': 'Failed to read the file, please select it again',
  '已开始申请，请稍候': 'Request started, please wait',
  '证书已添加': 'Certificate added',
  '添加失败': 'Failed to add',

  // IP 访问管理：访问设置
  '限制可以访问 WebStudio 服务的客户端 IP。服务端始终放行回环地址（127.0.0.0/8、::1），避免锁死本机。':
    'Restricts which client IPs can access WebStudio. Loopback addresses (127.0.0.0/8, ::1) are always allowed so the local machine cannot be locked out.',
  '访问模式': 'Access Mode',
  '关闭': 'Off',
  '白名单模式': 'Whitelist mode',
  '黑名单模式': 'Blacklist mode',
  '白名单模式：只有白名单内的 IP 可以访问本服务': 'Whitelist mode: only IPs in the whitelist can access this service',
  '黑名单模式：黑名单内的 IP 被拒绝访问本服务': 'Blacklist mode: IPs in the blacklist are denied access to this service',
  '当前访问 IP': 'Current Client IP',
  '切换为白名单前请确认当前 IP 已在白名单中，否则会被拒之门外。':
    'Before switching to whitelist mode, make sure your current IP is in the whitelist, otherwise you will be locked out.',
  '访问设置已保存': 'Access settings saved',
  '读取 IP 访问设置失败': 'Failed to load IP access settings',

  // IP 访问管理：名单
  '当前访问模式：{mode}': 'Current access mode: {mode}',
  '当前访问 IP：{ip}': 'Current client IP: {ip}',
  '当前模式未启用本名单，请在「访问设置」中切换模式后生效':
    'This list is not active in the current mode. Switch the mode in "Access Settings" to apply it.',
  'IP 或网段支持 IPv4 与 IPv6，例如 192.168.1.10 或 10.0.0.0/8。':
    'IP or CIDR supports IPv4 and IPv6, e.g. 192.168.1.10 or 10.0.0.0/8.',
  'IP 或网段': 'IP or CIDR',
  '暂无规则，点击「添加」开始配置': 'No rules yet. Click "Add" to start',
  '添加白名单': 'Add to Whitelist',
  '添加黑名单': 'Add to Blacklist',
  '编辑规则': 'Edit Rule',
  '示例 192.168.1.10 或 10.0.0.0/8，支持 IPv6': 'e.g. 192.168.1.10 or 10.0.0.0/8, IPv6 supported',
  '请填写 IP 或网段': 'Please enter an IP or CIDR',
  '请输入正确的 IP 地址或网段，例如 192.168.1.10 或 10.0.0.0/8':
    'Enter a valid IP address or CIDR, e.g. 192.168.1.10 or 10.0.0.0/8',
  '可选，最多 64 个字': 'Optional, up to 64 characters',
  '确认删除规则「{ip}」？': 'Delete rule "{ip}"?',
};

export default dict;
