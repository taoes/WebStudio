# 端口转发：规划与实现范围

> 参考：[lucky-implementation.md](./lucky-implementation.md) 第 6 节（lucky 端口转发原理）与用户提供的 lucky 管理后台截图（规则列表、简易/定制模式新增弹窗、设置页）。
> 配置文件：`portforward.toml`，位于配置目录下（与 `auth.toml`、`server.toml` 同级）。

## 1. 目标

在 WebStudio 后端实现 TCP / UDP 端口转发，并提供管理页面完成规则的增删改查、启停与设置。在不引入大型第三方依赖、控制实现成本的前提下，尽量覆盖 lucky 截图中的能力。

## 2. 能力对照与取舍

| 能力 | lucky | 本期 | 说明 |
|---|---|---|---|
| TCP 转发（tcp4 / tcp6） | 有 | **有** | `tokio` 原生实现，双向中继 |
| UDP 转发（udp4 / udp6） | 有 | **有** | 按客户端地址维护会话，空闲 30 秒回收（与 lucky 一致） |
| 转发类型多选、全选 | 有 | **有** | 每个类型独立监听 socket，IPv6 使用仅 IPv6 模式绑定 |
| 监听端口列表与区间（`80,22,20000-20010`） | 有 | **有** | 解析后展开为一对一的监听/目标端口 |
| 目标端口：单端口或与监听数量一致的列表 | 有 | **有** | 目标为单端口时，多个监听端口都转发到该端口 |
| 监听地址（指定网卡/IP） | 有 | **有** | 地址族必须与转发类型匹配，否则校验失败 |
| 目标地址（IP 或域名） | 有 | **有** | 连接时再解析域名 |
| 规则启用开关、全局总开关 | 有 | **有** | 全局关闭时所有规则停止监听，配置保留 |
| IP 黑名单 / 白名单（IP 或 CIDR） | 有 | **有** | 白名单为空时全部拒绝，与 lucky 的安全默认一致 |
| 单规则 TCP 最大连接数 | 有 | **有** | 默认 256，范围 1–1024 |
| 全局 TCP 最大并发连接数 / UDP 最大会话数 | 有 | **有** | 设置页可改，立即生效 |
| 单 IP TCP 并发连接数限制 | 有 | **有** | 设置页可开关 |
| 规则限速（所有连接共享）/ 单连接限速 | 有 | **有（仅 TCP）** | 令牌桶实现，单位 KB/s，0 表示不限速 |
| 自身转发检测 | 有 | **基础版** | 目标为回环/本机地址且端口是本规则监听端口时拒绝，可关闭 |
| 访问日志（每规则保留最近 N 条） | 有 | **有（仅内存）** | 默认 128 条，0 表示不保存；重启后清空 |
| 流量统计与当前连接数 | 有 | **有** | 列表页展示上行、下行、TCP 连接数、UDP 会话数 |
| 多目标轮询 | 有 | 暂不做 | 截图未涉及，后续按需增加 |
| 防火墙自动放行 | 有 | **暂不做** | 需要按平台调用 iptables / nftables / ufw / netsh，成本高，列入后续 |
| TLS 终端、源/访问端流加密 | 有 | **暂不做** | 需要证书管理与加密协议，成本高，列入后续 |
| 日志输出到终端、日志级别 | 有 | 暂不做 | 可直接用 `tracing`，成本低，后续补充 |
| 访问日志持久化 | 无 | 暂不做 | 避免频繁写盘，仅内存保留 |

截图中的「IP 过滤模式」「监听地址」「防火墙自动放行」「禁用自身转发检测」等字段，本期前端按上表处理：防火墙自动放行与 TLS / 加密相关开关不展示，避免给出"开了但不生效"的误导。

## 3. 配置文件 `portforward.toml`

文件由服务端在首次启动时写入默认值。结构如下：

```toml
[settings]
enabled = true                  # 全局开关
max_listeners = 128             # 全局端口转发数量上限（各规则「转发类型数 × 端口数」之和）
max_tcp_connections = 1024      # 全局 TCP 最大并发连接数
max_udp_sessions = 1024         # 全局 UDP 最大会话数
per_ip_limit_enabled = true     # 是否开启单 IP TCP 并发限制
per_ip_max_connections = 50     # 单 IP 最大并发 TCP 连接数

[rules]
list = [
  { id = "18f3a2b0c1d", name = "Web 前端", enabled = true, mode = "simple",
    networks = ["tcp4", "udp4"], listen_addr = "", listen_ports = "18888",
    target_host = "192.168.6.236", target_port = "8080",
    ip_filter_mode = "blacklist", ip_filter_list = [],
    max_tcp_connections = 256, rate_limit_rule_kbps = 0, rate_limit_conn_kbps = 0,
    disable_self_check = false, access_log_max = 128 },
]
```

字段说明：

- `networks`：`tcp4` / `tcp6` / `udp4` / `udp6`，至少选一个。
- `listen_addr`：为空表示监听全部地址（IPv4 为 `0.0.0.0`，IPv6 为 `::`）。
- `listen_ports` / `target_port`：端口文本，支持单端口与区间。
- `ip_filter_mode`：`blacklist` 或 `whitelist`；`ip_filter_list` 为 IP 或 CIDR 数组。
- `rate_limit_rule_kbps` / `rate_limit_conn_kbps`：0 表示不限速。
- `mode`：`simple` 或 `custom`，只影响前端展示，后端不区分。

## 4. 模块划分与依赖方向

所有代码位于 `server/src/portforward/`，内部按"纯数据 → 基础组件 → 数据面 → 控制面"分层，依赖只能向下指向更基础的模块，同级之间不互相引用：

| 模块 | 职责 | 依赖 |
|---|---|---|
| `model.rs` | 配置结构、端口解析、规则校验（纯函数，无 IO） | `filter` |
| `filter.rs` | IP 黑白名单与 CIDR 匹配 | 无 |
| `stats.rs` | 流量计数、当前连接数、访问日志环形缓冲 | 无 |
| `limit.rs` | 令牌桶限速、并发名额、单 IP 计数、全局设置快照 | `model` |
| `net.rs` | socket2 封装：创建监听 socket | 无 |
| `runtime.rs` | 单条规则的运行期上下文 `RuleContext` | `filter`、`limit`、`stats`、`model` |
| `tcp.rs` | TCP 监听、接入检查、双向中继 | `runtime`、`net`、`limit`、`stats` |
| `udp.rs` | UDP 会话表与回包 | `runtime`、`net`、`limit`、`stats` |
| `store.rs` | `portforward.toml` 读写 | `model`、`config`（底层 IO API） |
| `error.rs` | 模块错误类型 | `config` |
| `manager.rs` | 规则与设置的增删改查、启停、状态汇总 | 以上全部 |
| `api/portforward.rs`（外部） | HTTP 接口，只调用 `PortForwardManager` 的公开方法 | `portforward`、`api::auth`（仅校验登录） |

约束：

- `portforward` 不依赖 `api` 与 `auth`，登录校验放在 `api` 层。
- `tcp.rs` 与 `udp.rs` 互不引用，也不直接访问配置文件或管理器。
- 配置读写只通过 `store.rs`，其他模块拿不到 `ConfigStore`。

## 5. 接口清单（`/api/portforward`，均需登录）

| 方法 | 路径 | 说明 | 请求体 | 响应 |
|---|---|---|---|---|
| GET | `/settings` | 读取全局设置 | — | `{ret, settings}` |
| PUT | `/settings` | 保存全局设置 | Settings | `{ret, settings}` |
| GET | `/rules` | 规则列表（含运行状态与统计） | — | `{ret, list}` |
| POST | `/rules` | 新增规则 | RuleSpec | `{ret, rule}` |
| PUT | `/rules/{id}` | 修改规则（会重启该规则） | RuleSpec | `{ret, rule}` |
| DELETE | `/rules/{id}` | 删除规则 | — | `{ret}` |
| POST | `/rules/{id}/enabled` | 启用或停用规则 | `{enabled}` | `{ret, rule}` |
| GET | `/rules/{id}/logs` | 访问日志（最新在前） | — | `{ret, list}` |

错误沿用 WebStudio 约定：HTTP 状态码与 `ret` 相同，`msg` 为提示。参数不合法返回 400，规则不存在返回 404。

## 6. 前端页面

路由 `/portforward/rules`（规则列表）与 `/portforward/settings`（设置）替换原占位页，与 lucky 菜单结构保持一致。

- 规则列表：表格展示协议、名称、启用开关、监听、目标、上行/下行流量、TCP 连接数、UDP 会话数、操作（编辑、日志、删除）；顶部「添加转发规则」。
- 新增/编辑弹窗：「简易模式」只展示名称、转发类型、监听端口、目标地址、目标端口；「定制模式」增加监听地址、IP 过滤、连接数与限速、自身转发检测、访问日志条数。
- 设置页：全局开关、全局端口数量上限、全局 TCP/UDP 上限、单 IP 限制。

## 7. 验证计划

1. `cargo test`：端口解析、CIDR 匹配、规则校验、令牌桶、TOML 往返，以及 TCP/UDP 端到端转发（本机回环）。
2. `cargo clippy`、`npm run build`（`web/`）、`tsc --noEmit`。
3. 启动服务，通过 curl 完成规则增删改、停用、日志查询，并用 `nc` / Python 验证 TCP、UDP 实际转发。
4. 浏览器验证页面：新增、编辑、启停、删除、设置保存。

## 8. 后续

- 防火墙自动放行（按平台实现，需要 root 权限，单独评估）。
- TLS 与流加密（需要证书管理模块，建议与反向代理一起设计）。
- 访问日志持久化与日志级别。
- 多目标轮询与健康检查。

## 9. 实现结果与验证

已完成（与第 2 节一致）：

- 后端 `server/src/portforward/`：配置模型与校验、IP 过滤、限速与并发计数、统计与访问日志、TCP / UDP 数据面、`portforward.toml` 读写、管理器、HTTP 接口。
- 前端 `web/src/pages/PortForward/`：规则列表（每 5 秒刷新）、新增/编辑弹窗（简易/定制模式）、访问日志弹窗、设置页；菜单路由已替换占位页。

验证结果：

- `cargo test`：77 个测试通过，覆盖端口解析、映射、校验、CIDR 匹配、令牌桶、计数、TOML 往返，以及 TCP 端到端转发、停用释放端口、端口占用、修改后重新监听（回归测试）。
- `cargo clippy --all-targets`：无警告。
- `tsc --noEmit`、`vite build`：通过。
- 独立实例（临时配置目录，端口 9410）的端到端脚本：TCP 与 UDP 经转发端口收发数据一致；自身转发与端口/目标数量不一致被 400 拒绝；停用后端口释放；全局开关关闭后规则停止；删除与 404 正确。
- 浏览器：新增规则、运行状态与流量显示、访问日志弹窗、编辑为定制模式并保存、设置页显示。
- 限速：512 KB/s 下 200 KB 往返耗时 0.39 秒，符合预期。

本轮修复的问题：修改运行中的规则时，旧监听尚未释放端口即重新绑定，报"地址已被占用"，规则进入错误状态。现在对同一规则的重新绑定做最多约 2 秒的有限重试。

未验证的部分：IP 黑白名单、单 IP 并发限制、连接数上限在集成层面只有单元测试覆盖，没有做多客户端的压力验证。
