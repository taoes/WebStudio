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
| `WEBSTUDIO_CONFIG_DIR` | 程序所在目录下的 `config/webstudio` | TOML 配置文件目录（`auth.toml` 等） |
| `RUST_LOG` | `webstudio_server=info,tower_http=info` | 日志级别 |

`cargo run` 时程序位于 `target/debug/`，因此配置默认在 `target/debug/config/webstudio/`。发布部署时把可执行文件与 `config/webstudio/` 放在同一目录即可。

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
- 其他未知 `/api/*` 返回 `{"ret":404,"msg":"接口不存在"}`。

### 端口转发

配置保存在配置目录的 `portforward.toml`（`[settings]` 全局设置、`[rules].list` 规则列表），首次启动自动写入默认值。设计与能力范围见 `docs/portforward.md`。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/portforward/settings` | 读取全局设置 |
| PUT | `/api/portforward/settings` | 保存全局设置，立即对新连接生效 |
| GET | `/api/portforward/rules` | 规则列表，含运行状态与流量统计 |
| POST | `/api/portforward/rules` | 新增规则 |
| PUT | `/api/portforward/rules/{id}` | 修改规则，规则会重新监听 |
| DELETE | `/api/portforward/rules/{id}` | 删除规则 |
| POST | `/api/portforward/rules/{id}/enabled` | 启用或停用，请求体 `{"enabled": true}` |
| GET | `/api/portforward/rules/{id}/logs` | 访问日志，最新在前，仅保存在内存中 |

规则请求体示例（`networks` 可选 `tcp4`、`tcp6`、`udp4`、`udp6`）：

```bash
curl -X POST http://127.0.0.1:9409/api/portforward/rules \
  -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"name":"Web","networks":["tcp4","udp4"],"listen_ports":"18888","target_host":"192.168.6.236","target_port":"8080"}'
```

支持的能力：TCP / UDP 转发、端口区间、监听地址、域名目标、IP 黑白名单（IP 或 CIDR）、单规则与全局连接数上限、单 IP 并发限制、规则级与单连接限速（TCP）、访问日志、流量统计。未实现：防火墙自动放行、TLS 与流加密、多目标轮询。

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
