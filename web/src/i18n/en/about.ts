/**
 * 英文字典（关于页）：键为中文原文，必须与 pages/About 中 t() 的参数逐字相同。
 * 与其他模块重复的菜单名称（如“总览”“端口转发”）沿用各模块中相同的译文。
 */
const dict: Record<string, string> = {
  网络服务管理后台: 'Network service management console',
  前端版本: 'Frontend',
  后端版本: 'Backend',
  获取失败: 'Failed to load',
  '获取中…': 'Loading…',
  未知: 'Unknown',

  项目价值: 'Project Value',
  '把端口转发、动态域名、文件服务、SSL 证书、IP 访问管理与网络唤醒等常用网络能力，集中到同一个 Web 管理界面中，无需在多个工具和配置文件之间来回切换。':
    'Port forwarding, dynamic DNS, file services, SSL certificate management, IP access control and Wake-on-LAN are gathered in one web console, so there is no need to switch between several tools and configuration files.',
  '配置保存在统一的配置目录（默认 data/config），运行日志也可以直接在页面中查看，便于集中管理与排查问题。服务默认只监听本机回环地址，需要局域网访问时再通过环境变量 WEBSTUDIO_ADDR 调整。':
    'Configuration is kept in one configuration directory (data/config by default), and program logs can be viewed directly in the page, which makes management and troubleshooting easier. The service listens only on the loopback address by default; adjust it with the WEBSTUDIO_ADDR environment variable when LAN access is needed.',
  '管理界面支持中文与英文，并提供明亮、暗色与跟随系统三种主题。':
    'The console supports Chinese and English, with light, dark and follow-system themes.',

  性能与架构: 'Performance & Architecture',
  '后端使用 Rust 编写，基于 Tokio 异步运行时与 Axum Web 框架；端口转发的 TCP、UDP 监听器各自以异步任务运行。':
    'The backend is written in Rust, built on the Tokio async runtime and the Axum web framework; the TCP and UDP port-forwarding listeners each run as an async task.',
  '前端构建产物由后端直接托管，部署时只需启动后端进程，即可通过浏览器访问管理界面。':
    'The frontend build output is served directly by the backend, so deployment only requires starting the backend process to reach the console from a browser.',
  '前端为 Vite 构建的静态资源，页面按路由懒加载，进入某个功能时才加载对应的代码。':
    'The frontend is static assets built with Vite. Pages are lazy-loaded per route, so each feature’s code is loaded only when you open it.',
  '总览页的系统采样在服务端每 2 秒进行一次并保留约 30 分钟的历史样本，页面只增量拉取新样本，不重复传输历史数据。':
    'The overview page samples system metrics on the server every 2 seconds and keeps about 30 minutes of history; the page fetches only new samples and does not re-download history.',
  '本页未给出吞吐量、连接数或资源占用的具体数值。实际表现取决于硬件与网络环境，可在总览页观察自身的运行情况。':
    'This page does not publish throughput, connection-count or resource-usage figures. Actual performance depends on hardware and network conditions; observe the service’s own usage on the Overview page.',

  功能概览: 'Features',
  总览: 'Overview',
  '实时展示系统 CPU、内存与网速，并汇总各功能模块的配置数、启用数与运行数。':
    'Shows live CPU, memory and network speed, and summarizes the configured, enabled and running counts of each module.',
  端口转发: 'Port Forwarding',
  '配置 TCP 与 UDP 转发规则，支持启用与停用，并查看连接数、流量统计与访问日志。':
    'Configure TCP and UDP forwarding rules, enable or disable them, and review connection counts, traffic statistics and access logs.',
  动态域名: 'Dynamic DNS',
  '维护 DDNS 任务与域名记录，支持手动同步、查看同步日志，以及 IP 选择匹配测试。':
    'Manage DDNS tasks and domain records, with manual sync, sync logs and an IP selection match test.',
  SSL证书: 'SSL Certificates',
  '导入 PEM 证书（上传文件或粘贴内容），通过 ACME DNS-01 自动申请与续期，验证记录使用 Cloudflare API 令牌创建。证书目前用于集中管理，尚未接入 TLS 终止。':
    'Import PEM certificates (by uploading files or pasting content), request and renew them automatically via ACME DNS-01, with validation records created using a Cloudflare API token. Certificates are currently managed centrally and are not yet used for TLS termination.',
  文件服务: 'File Services',
  '管理共享目录与用户，提供 WebDAV、FTP 与 DLNA 媒体服务。':
    'Manage shared directories and users, and provide WebDAV, FTP and DLNA media services.',
  IP访问管理: 'IP Access Control',
  '设置白名单或黑名单模式，限制可以访问本服务的来源 IP 地址，并分别维护两类名单。':
    'Set whitelist or blacklist mode to restrict the source IP addresses allowed to access this service, and maintain both lists separately.',
  网络唤醒: 'Wake on LAN',
  '保存设备的网卡 MAC 地址，在局域网内发送魔术包唤醒主机。':
    'Store the MAC address of each device’s network card and send magic packets on the LAN to wake hosts.',
  程序日志: 'Program Logs',
  '查看服务运行日志，便于排查问题。': 'View the service’s runtime logs to help troubleshoot problems.',

  开源协议: 'License',
  '本项目基于 MIT License 开源。你可以免费使用、复制、修改、合并、发布、分发、再授权及销售本软件的副本，但须在所有副本或实质部分中保留版权声明与许可声明。软件按“原样”提供，不附带任何明示或暗示的担保。':
    'This project is open source under the MIT License. You may use, copy, modify, merge, publish, distribute, sublicense and sell copies of the software free of charge, provided that the copyright notice and permission notice are kept in all copies or substantial portions of the software. The software is provided “as is”, without warranty of any kind, express or implied.',
  '完整许可证文本见项目根目录的 LICENSE 文件。': 'The full license text is in the LICENSE file at the project root.',
  'MIT 许可证说明': 'About the MIT License',
};

export default dict;
