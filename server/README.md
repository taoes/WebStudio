# WebStudio 服务端（server）

基于 Rust + [Axum](https://github.com/tokio-rs/axum) 的 Web 服务：提供 `/api` 接口，并托管 `web/` 构建出的前端页面（SPA）。

## 运行

```bash
# 1. 先构建前端（产物输出到 web/dist）
cd ../web && npm run build

# 2. 启动后端（默认监听 127.0.0.1:9409）
cd ../server && cargo run
```

## 环境变量

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `WEBSTUDIO_ADDR` | `127.0.0.1:9409` | 监听地址，设为 `0.0.0.0:9409` 才能被外部访问 |
| `WEBSTUDIO_WEB_DIR` | `../web/dist` | 前端构建产物目录 |
| `WEBSTUDIO_CONFIG_DIR` | 程序所在目录下的 `data/config` | TOML 配置文件目录（`auth.toml`、`ddns.toml` 等） |
| `WEBSTUDIO_LOG_DIR` | 程序所在目录下的 `data/log` | 运行日志目录（动态域名同步日志等，重启后仍保留） |
| `WEBSTUDIO_CORS_ORIGINS` | `http://localhost:3003,http://127.0.0.1:3003` | 允许跨域访问 `/api` 的前端来源（逗号分隔）。开发时前端直连后端需要；生产环境前端与后端同源，无需设置 |
| `RUST_LOG` | `webstudio_server=info,tower_http=info` | 日志级别 |

`cargo run` 时程序位于 `target/debug/`，因此默认目录为 `target/debug/data/config/` 与 `target/debug/data/log/`。发布部署时把可执行文件与 `data/` 放在同一目录即可。

### 旧版本配置迁移

旧版本的默认配置目录是 `config/webstudio/`。使用默认配置目录时，若新目录 `data/config/` 中还没有 `auth.toml`，启动时会把旧目录中已有的 `server.toml`、`auth.toml`、`portforward.toml`、`ddns.toml` 复制到新目录，不覆盖已有文件，旧目录原样保留。显式设置 `WEBSTUDIO_CONFIG_DIR` 时不做迁移。

### 配置问题的处理

配置文件中的问题不会阻止服务启动，而是在对应页面顶部给出提示：

- 单个任务或规则无法解析（如缺少必填字段、旧版本格式）：跳过该项，原始内容保留在文件中，保存其他项时也不会被删除。修正文件后重启服务生效。
- 任务或规则的配置校验失败（如未填写记录名）：保留在列表中但不会启动，可直接在页面编辑修正。
- `settings` 段无法解析：使用默认设置，保存设置时以新值覆盖。
- `tasks.list` / `rules.list` 不是数组：本次不加载任何项，且拒绝保存，避免覆盖手工编辑的内容。
- `*.toml` 本身不是合法 TOML：启动失败，因为无法安全地保留文件内容，需先修正语法。

## 登录授权

- 默认账号：`admin` / `admin`，首次启动时自动创建到 `auth.toml`。
- 密码以 argon2id 哈希保存，哈希中包含随机盐，文件中没有明文密码。
- 登录后返回 JWT（HS256，有效期 12 小时）。`auth.toml` 的 `[session]` 中只保存**当前唯一有效**的 token：新登录会使旧 token 立即失效，登出会清空它。
- `auth.toml` 权限为 `0600`，其中包含 JWT 签名密钥与会话 token。

> 默认密码是公开的，部署前应通过修改密码接口更换。

接口：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| `POST` | `/api/auth/login` | 请求体 `{"username","password"}`，成功返回 `{"ret":0,"token","username"}`，失败 401 |
| `POST` | `/api/auth/logout` | 需携带 token，清空会话 |
| `GET` | `/api/auth/me` | 需携带 token，返回 `{"ret":0,"username"}` |
| `POST` | `/api/auth/password` | 需携带 token，请求体 `{"old_password","new_password"}`，成功返回 `{"ret":0}` |

修改密码的规则：

- 必须先登录，且提供正确的原密码，否则原密码错误返回 400（`原密码错误`），未登录返回 401。
- 新密码长度 6 到 128 个字符，不能为纯空白，不能与原密码相同，不合规返回 400 并给出提示。
- 成功后新密码哈希写入 `auth.toml`，**会话被清空**：当前 token 以及此前的所有 token 都失效，需要用新密码重新登录。

```bash
# 1. 登录拿到 token
TOKEN=$(curl -s -X POST http://127.0.0.1:9409/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"username":"admin","password":"admin"}' | sed -E 's/.*"token":"([^"]+)".*/\1/')

# 2. 修改密码
curl -X POST http://127.0.0.1:9409/api/auth/password \
  -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' \
  -d '{"old_password":"admin","new_password":"a-new-password"}'
```

若忘记密码，可删除 `auth.toml` 后重启，服务会重新生成默认账号 `admin` / `admin`（同时清空所有会话）。

token 通过请求头 `Authorization: Bearer <token>` 传递。

```bash
curl -X POST http://127.0.0.1:9409/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"username":"admin","password":"admin"}'
```

## 配置模块（内部 Rust API）

`src/config` 提供 TOML 配置文件的底层读写，供服务内部复用，**不是对外的 HTTP 接口**。

```rust
// 读取：文件、段或键不存在时返回 default；权限不足或 TOML 非法时返回错误
let port = store.get(ConfigModule::Server, "web", &["port"], Value::Integer(9409))?;

// 写入：自动创建缺失的段与子表，保留文件中的其他内容
store.set(ConfigModule::Server, "web", &["host"], Value::String("0.0.0.0".into()))?;
```

- `ConfigModule`：模块枚举，每个变体对应配置目录下的一个文件（如 `Server` → `server.toml`）。
- `section`：TOML 段名，即 `[section]`。
- `keys`：段内的键路径，`["cert", "path"]` 对应 `[section.cert]` 下的 `path`；为空时返回整个段。
- 写入采用临时文件加重命名，写入中途失败不会留下半截文件，并保留原文件的权限位。
- 只读文件、只读目录写入会返回 `WritePermissionDenied`；无读取权限返回 `ReadPermissionDenied`。

## 接口

- `GET /api/health`：健康检查，无需登录，返回 `{"ret":0,"status":"ok","version":"..."}`。
- `/api/auth/*`：登录授权，见上文。
- `/api/portforward/*`：端口转发，全部需要登录，见下文。
- `/api/ddns/*`：动态域名，全部需要登录，见下文。
- 其他未知 `/api/*` 返回 `{"ret":404,"msg":"接口不存在"}`。

### 端口转发

配置保存在配置目录的 `portforward.toml`（`[settings]` 全局设置、`[rules].list` 规则列表），首次启动自动写入默认值。设计与能力范围见 `docs/portforward.md`。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/portforward/settings` | 读取全局设置 |
| PUT | `/api/portforward/settings` | 保存全局设置，立即对新连接生效 |
| GET | `/api/portforward/rules` | 规则列表，含运行状态与累计流量（累计值保存在 `data/log/portforward/{id}.stats.json`，约每 10 秒写盘一次，重启后保留）；`warnings` 为配置问题提示 |
| POST | `/api/portforward/rules` | 新增规则 |
| PUT | `/api/portforward/rules/{id}` | 修改规则，规则会重新监听 |
| DELETE | `/api/portforward/rules/{id}` | 删除规则 |
| POST | `/api/portforward/rules/{id}/enabled` | 启用或停用，请求体 `{"enabled": true}` |
| GET | `/api/portforward/rules/{id}/logs` | 访问日志，最新在前；每条实时追加到 `data/log/portforward/{id}.access.jsonl`，重启后保留最近“访问日志保留条数”条，文件超过两倍上限时自动截断 |

规则请求体示例（`networks` 可选 `tcp4`、`tcp6`、`udp4`、`udp6`）：

```bash
curl -X POST http://127.0.0.1:9409/api/portforward/rules \
  -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"name":"Web","networks":["tcp4","udp4"],"listen_ports":"18888","target_host":"192.168.6.236","target_port":"8080"}'
```

支持的能力：TCP / UDP 转发、端口区间、监听地址、域名目标、IP 黑白名单（IP 或 CIDR）、单规则与全局连接数上限、单 IP 并发限制、规则级与单连接限速（TCP）、访问日志、流量统计。未实现：防火墙自动放行、TLS 与流加密、多目标轮询。

### 动态域名

配置保存在配置目录的 `ddns.toml`（`[settings]` 全局设置、`[tasks].list` 任务列表），首次启动时若文件不存在则不生成，保存后写入。设计与分层见 `docs/ddns.md`。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/ddns/settings` | 读取全局设置（全局 Webhook 开关） |
| PUT | `/api/ddns/settings` | 保存全局设置 |
| GET | `/api/ddns/tasks` | 任务列表，含运行状态、IP 与各域名的同步结果；`warnings` 为配置问题提示 |
| GET | `/api/ddns/tasks/{id}/logs` | 同步日志，最新在前；保存在 `data/log/ddns/{id}.jsonl`，重启后保留，最多 200 条 |
| PUT | `/api/ddns/tasks/{id}/domains/enabled` | 域名级同步开关，请求体 `{"record","name","enabled"}` |
| POST | `/api/ddns/tasks/{id}/domains/remove` | 删除域名，请求体 `{"record","name"}`，删除最后一个域名时同时删除该记录 |
| POST | `/api/ddns/tasks/{id}/domains/sync` | 域名级手动执行，请求体 `{"record","name"}` |
| POST | `/api/ddns/tasks` | 新增任务，请求体为任务配置 |
| PUT | `/api/ddns/tasks/{id}` | 修改任务，状态会重置并重新调度 |
| DELETE | `/api/ddns/tasks/{id}` | 删除任务 |
| POST | `/api/ddns/tasks/{id}/enabled` | 启用或停用，请求体 `{"enabled": true}` |
| POST | `/api/ddns/tasks/{id}/sync` | 手动同步，同一任务 15 秒内只能触发一次 |
| POST | `/api/ddns/ip-test` | IP 选择匹配测试，请求体 `{"ipv6": false, "setting": {...}}`，返回探测到的 IP |

任务请求体示例（阿里云，模板引用 `{ipv6Addr}` 时自动启用 IPv6 获取）：

```bash
curl -X POST http://127.0.0.1:9409/api/ddns/tasks \
  -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"name":"家庭宽带","zone":"example.com","provider":"aliyun","access_key_id":"...","access_key_secret":"...","records":[{"names":"web\napi","record_type":"AAAA","content":"{ipv6Addr}"}]}'
```

已实现：阿里云解析（签名、查询、新增、更新，同值跳过）、IP 通过接口或网卡获取、变更检测与强制同步、Webhook（`{变量}` 模板、重试、成功检测）。未实现：Cloudflare 等其他服务商。阿里云接口尚未用真实凭证验证。

接口约定与前端 `src/utils/request.ts` 一致：成功时 `ret` 为 0，失败时 HTTP 状态码与 `ret` 相同，并返回 `msg`。

## 测试

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

## 目录说明

- `src/main.rs`：入口，初始化日志、加载配置、启动服务与优雅关闭。
- `src/auth/mod.rs`：登录授权（默认账号、加盐哈希、JWT、单 token 会话）。
- `src/api/auth.rs`：登录、登出、当前用户接口。
- `src/config/runtime.rs`：从环境变量读取运行配置，空白值视为未设置。
- `src/config/store.rs`：TOML 配置文件读写（`ConfigStore`）。
- `src/config/error.rs`：配置模块的错误类型。
- `src/config/mod.rs`：配置模块枚举 `ConfigModule` 与对外导出。
- `src/app.rs`：路由装配（`/api` 与前端静态资源）。
- `src/api/mod.rs`：`/api` 接口实现的公共部分（统一错误、健康检查）。
- `src/api/portforward.rs`：端口转发接口，只调用 `portforward` 模块的公开方法。
- `src/portforward/`：端口转发模块，分层说明见 `mod.rs` 文档注释；`manager.rs` 为控制面，`tcp.rs` / `udp.rs` 为数据面，`model.rs` 为配置模型与校验。
- `src/ssl/`：SSL 证书管理，导入（上传/粘贴）、自签证书（仅测试）与 ACME 自动申请续期（Let's Encrypt、ZeroSSL、测试环境、自定义目录，DNS-01 经 Cloudflare 验证）；证书存于 `ssl.toml`，权限 0600；ACME 账户凭据随证书记录保存在 `acme.account` 中，续期时复用，不再每次新建。可导出 ZIP（`GET /api/ssl/certs/{id}/export`，含私钥，仅已就绪证书可导出）。接口见 `api/ssl.rs`。
- `src/ipaccess/`：IP 访问管理，白名单 / 黑名单模式限制可访问本服务的来源 IP；规则存于 `ipaccess.toml`，回环地址始终放行，修改时拒绝把当前访问 IP 拒之门外。中间件与接口见 `api/ipaccess.rs`。
- `src/netutil/ip_filter.rs`：IP 与网段的黑白名单判断，端口转发与 IP 访问管理共用。
