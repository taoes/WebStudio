# lucky 基础功能实现原理

> 源码：<https://github.com/gdy666/lucky>（master，快照提交 `4f2ab33`，2026-10-29）
> 本文基于源码阅读整理，未运行验证。文中路径均相对仓库根目录。
> 仓库同时存在**根目录的包**（`config/`、`ddns/`、`socketproxy/`、`reverseproxy/`、`web/`）和 **`module/` 下的副本**。`main.go` 只引用根目录的包，因此运行时实际执行的是根目录版本；`module/` 是正在进行的模块化重构，逻辑与根目录版本基本一致（`socketproxy` 完全相同，`ddns` 与 `reverseproxy` 只是导入路径与少量细节不同）。阅读和修改时以根目录版本为准。

---

## 1. 整体架构

lucky 是一个单进程的 Go 程序，把几个相互独立的网络功能放在同一进程里，共享一份 JSON 配置，并通过内嵌的 Web 管理后台统一管理。

```mermaid
flowchart TB
    subgraph lucky 进程
        MAIN["main.go<br/>启动编排 / 信号处理"]
        CFG["config<br/>全局配置 + JSON 持久化<br/>ConfigureMutex"]
        WEB["web<br/>gin 管理后台 /api/*<br/>内嵌 Vue 前端"]
        DDNS["ddns<br/>定时 DDNS 服务<br/>+ 各 DNS 服务商适配"]
        PF["config/portforward.go + socketproxy<br/>TCP/UDP 端口转发"]
        RP["config/reverseproxy.go<br/>HTTP(S) 反向代理<br/>每规则一个 http.Server"]
        SAFE["config/safecheck.go<br/>白名单 / 黑名单"]
        SSL["config/sslcertficate.go<br/>证书列表"]
    end
    MAIN --> CFG
    MAIN --> WEB
    MAIN --> DDNS
    MAIN --> PF
    MAIN --> RP
    WEB -- 增删改查 --> CFG
    WEB -- 启停 --> PF
    WEB -- 启停 --> RP
    WEB -- 触发 --> DDNS
    PF --> SAFE
    RP --> SAFE
    RP --> SSL
    DDNS --> CFG
    PF --> CFG
    RP --> CFG
```

| 功能 | 主要代码（根目录） | 运行形态 |
|---|---|---|
| 启动编排、配置加载 | `main.go`、`web.go` | 主 goroutine 等待 SIGINT/SIGTERM |
| 配置模型与持久化 | `config/config.go`、`config/*.go` | 全局结构体 + 互斥锁 + 整文件 JSON |
| 管理后台 | `web/web.go` 及 `web/*.go` | gin，独立 goroutine 监听 HTTP，可选 HTTPS |
| DDNS | `ddns/worker.go`、`ddns/*.go`、`ddnscore.go/` | 定时服务循环，每个任务一个 goroutine |
| 端口转发 | `config/portforward.go`、`socketproxy/` | 每个 (协议, 端口) 一个代理对象 |
| 反向代理 | `config/reverseproxy.go` | 每条规则一个独立 `http.Server` |
| 安全控制 | `config/safecheck.go`、`config/blacklist.go`、`config/whitelist.go` | 按 IP 查列表 |
| 服务化（Windows） | `thirdlib/gdylib/service/`、`module/service/` | 安装为 Windows 服务 |
| 网络唤醒 WOL | `module/wol/` | 发送魔术包 |

---

## 2. 启动流程（`main.go`）

```text
main()
 ├─ flag 解析：-p 管理后台端口（默认 16601），-c 配置文件路径
 ├─ config.InitAppInfo(...)
 ├─ config.Read(-c)                     失败则 LoadDefault()，并尝试把默认配置写回文件
 ├─ config.BlackListInit / WhiteListInit / SSLCertficateListInit
 ├─ socketproxy.SetSafeCheck(config.SafeCheck)   注入安全检查函数（依赖注入，避免包循环引用）
 ├─ web.RunAdminWeb(&BaseConfigure)     启动管理后台（异步，见 web.go:8）
 ├─ config.PortForwardsRuleListInit()   解析所有规则的端口，启动 Enable=true 的规则
 ├─ config.DDNSTaskListConfigureCheck() 校正 DDNS 参数范围
 ├─ if DDNSConfigure.Enable: go ddns.Run(首次延迟, 间隔)
 ├─ reverseproxy.InitReverseProxyServer()  启动 Enable=true 的反向代理规则
 └─ 阻塞等待 SIGINT / SIGTERM
```

要点：

- **依赖注入解耦**：`socketproxy` 不直接依赖 `config`，而是通过 `SetSafeCheck` 注入安全检查函数；反向代理也通过 `init()` 注入 `SafeCheck` 与证书列表函数（`reverseproxy` 包的 `init`）。
- **先管理后台、后业务**：管理后台先起来，业务规则随后启动，所以即使规则启动失败，用户仍能通过后台查看日志和修改配置。
- **无配置文件时的降级**：配置读取失败会加载默认值（管理后台账号 `666/666`，见第 3 节），并把默认配置写回 `-c` 指定的文件。

---

## 3. 配置模型与持久化（`config/`）

### 3.1 配置结构

`config/config.go` 中的 `ProgramConfigure` 是唯一的全局配置对象：

| 字段 | 含义 |
|---|---|
| `BaseConfigure` | 管理后台端口、HTTPS 开关、账号密码、允许外网访问、日志条数上限 |
| `WhiteListConfigure` / `BlackListConfigure` | 白名单、黑名单条目（IP 或网段 + 生效时间） |
| `DDNSConfigure` | DDNS 总开关、首次检查延迟、检查间隔 |
| `DDNSTaskList` | DDNS 任务列表 |
| `PortForwardsRuleList` / `PortForwardsConfigure` | 端口转发规则 / 全局限制 |
| `ReverseProxyRuleList` | 反向代理规则（每条规则含默认子规则与多个域名子规则） |
| `SSLCertficateList` | 证书列表 |
| `WOLDeviceList` | 网络唤醒设备 |

### 3.2 并发模型

- 全局只有一把读写锁 `config.ConfigureMutex`，所有读写都先加锁。
- **读操作返回值拷贝**：例如 `GetPortForwardsRuleList()`、`GetDDNSTaskByKey()` 返回的是元素的副本，调用方拿到的对象与全局配置脱钩，修改副本不会影响配置。
- **写操作的固定套路**：加写锁 → 找到目标元素（按 `TaskKey` / `Key` / `RuleKey` 线性查找）→ 修改 → `config.Save()` 整文件写盘。
- 每条记录的唯一键由 `stringsp.GetRandomString(16)` 生成随机字符串。

### 3.3 持久化

`config.Save()` 把整个 `ProgramConfigure` 用 `json.MarshalIndent` 序列化后整体覆盖写入文件。`configureFileSign` 用于标记配置文件是否存在：文件不存在时拒绝保存（`config/config.go:271` 起）。

> 设计取舍：整文件写入实现简单、配置文件可直接手工编辑或备份；代价是每次改动都全量写盘，配置规模小时可以接受。

### 3.4 安全默认值

- 管理后台默认账号/密码均为 `666`（`config/config.go` 中的 `defaultAdminAccount` / `defaultAdminPassword`）。**部署后务必修改。**
- `LogMaxSize` 等参数在 setter 中做范围裁剪（如日志条数 1024–40960）。

---

## 4. 管理后台（`web/` 与 `web.go`）

### 4.1 运行方式

- `web.go:8` 的 `RunAdminWeb` 通过 `go web.RunAdminWeb(conf)` 异步启动，不阻塞主流程。
- 使用 gin，`gin.SetMode(gin.ReleaseMode)`。
- 前端是 Vue 构建产物，通过 `//go:embed adminviews/dist` 直接打进二进制，由 `ginutils.HandlerStaticFiles` 提供静态文件。
- 中间件顺序：`checkLocalIP`（来源 IP 检查，受 `AllowInternetaccess` 控制）→ gzip → CORS → 静态文件。

### 4.2 鉴权

- `POST /api/login` 校验账号密码后签发 JWT（`github.com/golang-jwt/jwt`，见 `web/web.go:305` 的 `login`）。
- 所有业务接口挂在 `authorized` 分组下，经 `tokenCheck()`（`web/web.go:249`）校验 JWT。
- 登录失败次数用全局计数 `loginErrorCount` 记录，达到 99 次后禁止登录，需重启程序才能恢复（`web/web.go:316`）。

### 4.3 接口分组

| 分组 | 路由前缀 | 说明 |
|---|---|---|
| 端口转发 | `/api/portforward*` | 规则增删改、启停、日志、全局限制 |
| DDNS | `/api/ddns*`、`/api/ddnstasklist` | 任务增删改、启停、全局参数、IP 接口测试、Webhook 测试 |
| 反向代理 | `/api/reverseproxy*` | 规则与子规则的增删改、启停、日志 |
| 白/黑名单 | `/api/whitelist*`、`/api/blacklist*` | 条目查询、刷新、删除 |
| 证书 | `/api/ssl` | 证书增删改查 |
| WOL | `/api/wol/*` | 设备管理、唤醒 |
| 系统 | `/api/info`、`/api/configure`、`/api/logs`、`/api/status` | 配置导入导出、运行日志、状态 |

此外有两个**不经过登录**的端点：

- `GET /wl`（及 `/wl/:url`）：经 `whitelistBasicAuth` 认证后，把请求方 IP 加入白名单。用于动态 IP 的客户端"自助放行"。
- `GET /version`：返回版本号。

### 4.4 HTTP 与 HTTPS

- HTTP 监听 `AdminWebListenPort`（默认 16601）。
- 若开启 `AdminWebListenTLS`，则在 `AdminWebListenHttpsPort` 上用证书列表做 TLS；证书列表为空时只记录日志并放弃 HTTPS，不影响 HTTP。

### 4.5 日志

`web/web.go` 的 `init()` 中执行 `log.SetOutput(io.MultiWriter(logBuffer, os.Stdout))`：标准日志同时写入内存环形缓冲（供后台页面展示）和标准输出。各业务模块的访问日志则是每条规则自己的 `logsbuffer`（见第 6、7 节）。

---

## 5. DDNS（`ddns/` 与 `ddnscore.go/`）

### 5.1 调度模型

```mermaid
sequenceDiagram
    participant M as main
    participant D as ddns.Run
    participant S as Service 循环
    participant T as 单个任务 goroutine
    M->>D: go Run(首次延迟, 间隔)
    D->>D: 等待 FirstCheckDelay 秒（等待网络就绪）
    D->>S: DDNSService.Start()
    loop 每个周期
        S->>S: syncAllDomainsOnce()
        S->>T: 对每个启用任务启动 goroutine（间隔 600ms 错开）
        T->>T: 取 IP → 判断变化 → 逐域名更新 → Webhook
        S->>S: 等待全部任务完成
        S->>S: Timer = Intervals - 本轮耗时
    end
```

关键代码：

- `ddns/worker.go` 的 `Run`：先睡眠首次延迟，再启动服务循环。
- `syncAllDomainsOnce`：
  - 遍历任务，跳过未启用的任务，以及距离上次执行不足 15 秒的任务（防止手动触发与定时触发挨得太近）。
  - 每个任务一个 goroutine，并用 `recover` 兜住 panic，避免单个任务拖垮整个进程。
  - 下一轮定时器时间 = `Intervals − 本轮耗时`，保证周期尽量稳定。
- `syncTaskDomainsOnce`：通过 `Service` 的事件通道接收单任务同步消息（`syncDDNSTask`），用于后台手动同步某一任务。
- 服务循环来自 `thirdlib/gdylib/service/service.go`：一个 goroutine 里 `select` 定时器、停止信号和事件通道；循环 panic 后会自动重启。

参数范围（取自 `module/ddns` 版本的校正逻辑，根目录版本的 setter 与之对应，此处未逐行核对）：

| 参数 | 范围 | 说明 |
|---|---|---|
| `Intervals` | 30–3600 秒 | 全局检查间隔 |
| `FirstCheckDelay` | 0–3600 秒 | 启动后首次检查前的等待 |
| `ForceInterval` | 60–360000 秒 | 任务级强制同步周期 |
| `HttpClientTimeout` | 3–60 秒 | 任务级 HTTP 超时 |

### 5.2 获取公网 IP

`ddnscore.go/taskinfo.go` 中的 IP 获取函数按 `TaskType`（IPv4/IPv6）分派到 `getIpv4Addr` / `getIpv6Addr`，再按 `GetType` 分两条路径：

1. **`netInterface`**：直接读取本机网卡地址，按 `IPReg` 正则过滤。
2. **`url`**（默认）：依次请求 `URL` 列表中的接口（未配置时使用内置列表，IPv4 如 `4.ipw.cn`、IPv6 如 `6.ipw.cn`）：
   - 使用 `tcp4` / `tcp6` 限定协议族，保证拿到的是对应版本地址；
   - 用正则（`Ipv4Reg` / `Ipv6Reg`）从响应体中提取第一个匹配的地址；
   - **同一轮内按 URL 缓存结果**（`ipUrlAddrMap`），每轮开始时 `CleanIPUrlAddrMap()` 清空；
   - 第一个成功的接口即为结果，不做多源比对。

### 5.3 变化检测与更新策略（`ddns/dnscommon.go`）

所有 DNS 适配器共用 `ProviderCommon.addUpdateDomainRecords`，流程如下：

1. 获取当前 IP，并写入任务状态，便于页面展示。
2. **IP 为空**：域名状态置为"暂停同步"，本轮不做任何更新。
3. **强制同步判断**：距离上次同步超过 `ForceInterval − 1` 秒，则即使 IP 没变也强制同步。
4. **IP 有变化**：所有域名都要同步。
5. **IP 没变化**：只重试状态不是"成功 / 无需更新"的域名（上次失败的会被重试），其余域名跳过，减少 API 调用。
6. **可选的 DNS 预检**（`ResolverDoaminCheck`）：先用配置的 DNS 服务器解析域名，若已经是目标 IP 则直接标记成功，不调用服务商 API。
7. 对剩余域名调用适配器自己的 `createUpdateDomainFunc`。

域名状态取值（`ddnscore.go/domain.go`）：`域名IP和公网IP一致`、`成功`、`失败`、`停止同步`、`暂停同步`、`等待更新`。

### 5.4 DNS 适配器

根目录 `ddns/dns.go` 定义了统一接口：

```go
type DNS interface {
    Init(task *ddnscore.DDNSTaskInfo)   // 绑定任务，读取 TTL 等参数
    AddUpdateDomainRecords() string     // 执行一轮更新，返回本轮公网 IP
}
```

`ddns/worker.go` 的 `syncDDNSTask` 用 `switch task.DNS.Name` 选择实现：

| `DNS.Name` | 实现 | 说明 |
|---|---|---|
| `alidns` | `ddns/alidns.go` | 阿里云 DNS |
| `dnspod` | `ddns/dnspod.go` | DNSPod |
| `cloudflare` | `ddns/cloudflare.go` | Cloudflare（使用 token） |
| `huaweicloud` | `ddns/huawei.go` | 华为云 |
| `baiducloud` | `ddns/baidu.go` | 百度云 |
| `porkbun` | `ddns/porkbun.go` | Porkbun |
| `callback` | `ddns/callback.go` | 自定义 HTTP 回调，最通用的扩展方式 |

以阿里云为例，`createUpdateDomain` 的逻辑是"先查后改，没有则建"：

1. `DescribeSubDomainRecords` 查询子域名记录；
2. 有记录：取第一条（或参数指定的 `RecordId`），若值已等于当前 IP 则直接标记无需更新，否则 `UpdateDomainRecord`；
3. 无记录：`AddDomainRecord`；
4. TTL 默认 600 秒。

`callback` 适配器不绑定具体服务商，而是把 URL、Method、Headers、RequestBody 中的占位符替换后发出 HTTP 请求（`ddns/callback.go:73` 起）：

| 占位符 | 替换为 |
|---|---|
| `#{ip}` | 当前公网 IP |
| `#{domain}` | 完整域名 |
| `#{recordType}` | `A` / `AAAA` |
| `#{ttl}` | TTL |
| `#{自定义键}` | 域名自定义参数（见 5.5） |

返回内容若配置了 `CallbackSuccessContent`，还要检查响应体是否包含指定文本，才算成功。

### 5.5 域名与自定义参数

- 域名以 `子域名.主域名` 字符串形式保存，`@` 表示根域名（`ddnscore.go/domain.go`）。
- `Domain.CustomParams` 是一个 **URL 查询串**（如 `RecordId=xxx&Line=default`），`GetCustomParams()` 解析后传给适配器，用于指定具体记录 ID、线路等服务商特有参数。这是把"服务商差异"留在查询串里、而不是为每个服务商建字段的做法。

### 5.6 Webhook

任务执行完成后（`ddns/worker.go` 的 `syncDDNSTask` 调用 `ExecWebhook`），若开启 `WebhookEnable` 且本轮确有域名尝试更新，则请求 `WebhookURL`，同样支持占位符替换，结果记录到任务状态里（`ddnscore.go/webhook.go`）。`WebhookCallOnGetIPfail` 控制获取 IP 失败时是否也触发。

### 5.7 任务状态

`ddnscore.go/taskstate.go` 中的 `DDNSTaskState` 保存运行时状态：当前 IP、各域名状态与时间、上次同步时间（`LastSyncTime`）、上次执行时间（`LastWorkTime`）以及更新历史。状态存放在内存里（`ddnscore.go/cache.go` 的任务映射），与持久化的配置分开。

---

## 6. 端口转发（`config/portforward.go` 与 `socketproxy/`）

### 6.1 规则到代理对象的映射

一条 `PortForwardsRule` 含：监听地址 `ListenAddress`、监听端口列表 `ListenPorts`、目标地址列表 `TargetAddressList`、目标端口列表 `TargetPorts`、协议列表 `ForwardTypes`（如 `tcp`、`udp`、`tcp4`、`tcp6`）。

`InitProxyList()`（`config/portforward.go:141`）做的事：

1. 解析两组端口字符串（支持 `80,443` 与 `1000-1010` 之类的写法），要求两组个数相同；
2. 对每个协议 × 每个端口，调用 `socketproxy.CreateProxy` 创建一个代理对象，放进 `ReverseProxyList`。

因此一条规则的代理数量 = 协议数 × 端口数，全局会用 `PortForwardsLimit` 限制总数。

### 6.2 TCP 转发（`socketproxy/tcpproxy.go`）

```text
StartProxy
 ├─ net.Listen(协议, 监听地址)
 └─ go accept 循环
      ├─ CheckConnectionsLimit()     全局 TCP 连接数 + 单代理连接数
      ├─ SafeCheck(客户端IP)          白/黑名单
      ├─ connMap 记录连接，计数 +1
      └─ go handle(conn)
            ├─ net.Dial(目标地址)     目标地址按轮询选择
            └─ relayData：两个 goroutine 双向 io.Copy，任一方向结束即关闭两端
```

- **连接数限制**：全局上限 `TCPPortforwardMaxConnections`（默认 1024，后台可调到 4096）；单代理上限 `SingleProxyMaxTCPConnections`（默认 256）。超限直接关闭新连接。
- **多目标轮询**：`GetTargetAddress()` 用 `targetAddressIndex` 对目标列表取模，实现简单的轮询负载分发（没有健康检查）。
- **缓冲区复用**：`socketproxy/baseproxyconf.go` 的 `copyBuffer` 从 `thirdlib/gdylib/pool` 获取缓冲区，减少 GC 压力。
- **停止**：`StopProxy` 关闭监听 socket，并关闭 `connMap` 中所有存量连接。

### 6.3 UDP 转发（`socketproxy/udpproxy.go`）

UDP 没有连接，程序要自己维护"客户端地址 → 目标连接"的会话表：

```text
StartProxy
 ├─ net.ListenUDP
 ├─ 读协程 ListenHandler × N     N = 1（普通）或 CPU 核数（性能模式）
 │     读到数据包 → 按 remoteAddr 哈希分发到 relayChs[i % N]
 ├─ Forwarder × N                从 relayChs 取包
 │     查 targetConnectSessions[客户端地址]
 │       不存在 → 检查协程数限制 → 新建到目标的 UDP 连接 → 启动 handlerDataFromTargetAddress
 │     转发数据到目标
 ├─ handlerDataFromTargetAddress  从目标连接读回包 → replyCh
 ├─ replyDataToRemotAddress      从 replyCh 取包 → 用监听 socket 回写给客户端
 └─ CheckTargetUDPConnectSessions 每秒扫描，30 秒无流量的会话关闭
```

- **会话保持**：普通 UDP 以客户端地址为键保存会话，`targetConnectSessions` 是 `sync.Map`。
- **一次性模式**：目标端口为 53（DNS）或开启 `UDPShortMode` 时，每个客户端地址只读一次回包后立即关闭目标连接，避免 DNS 这类短交互长期占用会话。
- **性能模式**：开启 `UDPProxyPerformanceMode` 后，读协程和转发协程数等于 CPU 核数，靠多个 `relayChs` 分散负载。
- **协程总量限制**：全局 `UDPReadTargetDataMaxgoroutineCount` 与单代理 `SingleProxyMaxUDPReadTargetDatagoroutineCount` 限制"读目标回包协程"的数量，超限时丢弃新会话的包（并打印警告）。
- **包大小**：`UDPPackageSize` 默认 1500，上限 65507。

### 6.4 安全检查与日志

- 每个新连接（TCP）或每个新源地址（UDP）都会调用 `SafeCheck(模式, IP)`，模式来自规则的 `SafeMode`（`whitelist` 或 `blacklist`）。见第 8 节。
- 每条规则有自己的 logrus 实例（`config/portforward.go` 的 `GetLogrus`），日志写入 `logsbuffer`，由后台"日志"页按规则 Key 读取；可选输出到控制台。

---

## 7. 反向代理（`config/reverseproxy.go`）

### 7.1 模型

- 一条 `ReverseProxyRule` 对应**一个独立的 `http.Server`**，监听自己的 `Network` + `Addr`（可以是 HTTP，也可以开启 TLS）。
- 规则内部有一个 **默认子规则**（`DefaultProxy`）和若干 **域名子规则**（`ProxyList`，每个含 `Domains` 列表）。
- 运行时用 `domainsMap` 把域名映射到子规则；请求的 `Host` 没有命中时，回落到默认子规则。
- 服务实例保存在全局 `ReverseProxyServerStore`（`sync.Map`）中，按 `RuleKey` 查找，用于启停。

### 7.2 启动（`ServerStart`，`config/reverseproxy.go:366`）

1. 加全局锁，检查该规则是否已启动（防止重复启动）；
2. 用 gin 建立路由 `Any("/*proxyPath", ReverseProxyHandler)`；
3. 若 `EnableTLS`，从证书列表加载证书，否则普通 HTTP；
4. `net.Listen` 监听，`go server.Serve(ln)`，并等待 300ms 以捕获立即失败的错误（如端口被占用）；
5. 成功后把 `server` 存入 `ReverseProxyServerStore`。

停止时（`ServerStop`）关闭对应 `http.Server` 并从存储中删除。

### 7.3 请求处理（`ReverseProxyHandler`，`config/reverseproxy.go:243`）

按顺序执行以下检查，任一不通过即中止（并写入该子规则的访问日志）：

1. **选子规则**：按 `Host` 的主机名找到域名子规则，没有则用默认子规则；
2. **客户端 IP 检查**：`checkupClientIP`，按子规则的 IP 模式（白名单/黑名单）判断；客户端 IP 通过 `ClientIP()` 获取，若配置了可信代理 CIDR，会校验 `X-Forwarded-For` 等头；
3. **User-Agent 检查**：`checkupUserAgent`，同样支持白名单/黑名单模式；
4. **Basic Auth**：若启用则校验用户名密码；
5. **自定义 robots.txt**：若启用，直接返回配置的内容；
6. **后端地址**：取子规则的 `Location`（后端 URL）；为空时返回错误；
7. **转发**：`HandlerReverseProxy`（`config/reverseproxy.go:155`）用 `httputil.NewSingleHostReverseProxy` 构造反向代理，在 `Director` 中：
   - 把 `req.Host` 改为原始请求的 Host（保持虚拟主机语义，后端能看到用户访问的域名）；
   - 把 `req.URL.Host` 改为后端地址。

### 7.4 HTTPS 与证书

- 证书来自 `SSLCertficateList`，只使用"有效"的证书（`GetValidSSLCertficateList`）。
- 证书列表为空但开启了 TLS 时，记录日志并以普通 HTTP 服务，不会因为证书缺失而无法启动。

---

## 8. 白名单与黑名单（`config/safecheck.go`、`config/whitelist.go`、`config/blacklist.go`）

`SafeCheck(mode, ip)` 是端口转发与（部分）反向代理共用的入口：

| 模式 | 未命中任何条目 | 命中条目 |
|---|---|---|
| `whitelist` | **拒绝** | 条目的生效时间在未来 → 放行；已过该时间 → 拒绝 |
| `blacklist` | **放行** | 条目的生效时间在未来 → 拒绝；已过该时间 → 放行 |
| 其他（包括空） | **拒绝** | — |

- 条目的 `EffectiveTime` 是字符串形式的时间（`2006-01-02 15:04:05`），按本地时区解析；解析失败时白名单拒绝、黑名单拒绝。
- `Contains(ip)` 支持单个 IP 与网段匹配。
- 每次检查都在读锁下遍历列表，条目少时开销可忽略。

> 注意：`SafeMode` 为空时直接拒绝所有连接（`default` 分支返回 `false`），因此新建规则必须明确选择模式。

---

## 9. 其他模块（简述）

- **SSL 证书**（`config/sslcertficate.go`）：维护证书列表，供反向代理与管理后台 HTTPS 使用。
- **网络唤醒 WOL**（`module/wol/`、`web/wol.go`）：保存设备列表（MAC、广播 IP 等），向指定广播地址发送魔术包唤醒设备，可配置重复次数。
- **Windows 服务**（`module/service/service.go`）：借助 `kardianos/service` 把程序安装为 Windows 服务，服务启动后延迟 2 秒调用 `startFunc`。其他系统不支持安装服务（`GetService` 直接报错）。
- **通用库**（`thirdlib/gdylib/`）：`logsbuffer`（内存环形日志）、`pool`（字节切片池）、`httputils`（自定义 HTTP 客户端，支持 tcp4/tcp6 与代理）、`netinterfaces`（网卡地址读取）、`service`（带定时器与事件通道的服务循环）等。

---

## 10. 代码观察（阅读时发现，尚未在运行环境验证）

1. **`EnablePortForwardsRuleByKey` 索引错误**（`config/portforward.go:398` 起）：查找规则时遍历的是 `programConfigure.DDNSTaskList` 的长度，却用下标去访问 `PortForwardsRuleList`。当 DDNS 任务数多于端口转发规则时会**越界 panic**；当目标规则下标超过 DDNS 任务数时则**找不到规则**，返回"key查找失败"。修复方向：遍历 `PortForwardsRuleList`。
2. **默认管理员账号 `666/666`**（`config/config.go`）：未修改时管理后台可直接登录，建议首次部署即修改，或把 `AllowInternetaccess` 保持关闭。
3. **`SafeMode` 空值即全部拒绝**（`config/safecheck.go` 的 `default` 分支）：这是安全侧的合理默认，但意味着通过 API 直接创建规则而不带模式时，规则会"看似启动成功却无法连接"，排查时容易误判。
4. **双份代码并存**：根目录包与 `module/` 下的副本逻辑相近，但只有根目录版本参与编译运行。修改功能时需确认改的是哪一份，否则改动不会生效。`module/reverseproxy/proxy.go` 与根目录 `reverseproxy/proxy.go` 之间已有差异（约 37 行 diff）。
5. **DDNS 的 IP 来源单点依赖**：`url` 模式只取第一个成功返回的接口结果，不做多源交叉校验；接口返回异常文本时，正则可能匹配到无关的 IP 字符串。
6. **整文件写盘**：每次配置变更都全量写入 JSON，并发修改依赖全局锁保证内存一致性；配置文件在程序运行期间被外部改动，会在下一次保存时被覆盖。

---

## 11. 关键数据流小结

| 场景 | 入口 | 核心函数 | 外部依赖 |
|---|---|---|---|
| 公网 IP 变化后更新域名 | `ddns.Run` 定时循环 | `syncDDNSTask` → `addUpdateDomainRecords` → `createUpdateDomain` | 公网 IP 查询接口、DNS 服务商 API |
| 客户端访问转发端口 | `TCPProxy.accept` / `UDPProxy.ListenHandler` | `SafeCheck` → `handle` / `Forwarder` | 目标主机 |
| 访问反向代理域名 | `http.Server` → `ReverseProxyHandler` | 子规则选择 → 访问控制 → `HandlerReverseProxy` | 后端 HTTP 服务 |
| 后台修改配置 | `web` 的 `/api/*` | `config` 的 CRUD 函数 → `Save()` | 配置文件 |

---

## 附：阅读路线建议

1. `main.go`：先看启动顺序，理解各子系统的依赖关系；
2. `config/config.go`：理解全局配置与锁；
3. `ddns/worker.go` → `ddns/dnscommon.go` → `ddns/alidns.go`：DDNS 从调度到具体服务商的完整链路；
4. `config/portforward.go` → `socketproxy/tcpproxy.go` → `socketproxy/udpproxy.go`：端口转发；
5. `config/reverseproxy.go`：反向代理的请求处理链；
6. `web/web.go`：路由表与鉴权，对照后台页面理解每个操作对应的接口。
