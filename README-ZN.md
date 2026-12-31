[🇺🇸 English](README.md) | 🇨🇳 **中文**

# WebStudio

WebStudio 是一个自托管的服务器管理面板：Rust（[Axum](https://github.com/tokio-rs/axum)）后端提供 `/api` 接口，React + TDesign 前端负责页面。打包后是**单个可执行文件**，前端页面已编译进程序，分发时只需复制这一个文件即可运行。

## 功能

- **动态域名（DDNS）**：按任务同步 A / AAAA 记录，IP 可通过接口或本机网卡获取，支持阿里云与 Cloudflare。
- **端口转发**：把本机端口转发到目标地址，支持限速与访问日志。
- **Web 服务（反向代理）**：按监听端口与 Host 把 HTTP 请求转发到后端。
- **网络唤醒（WOL）**：向局域网发送魔术包唤醒设备。
- **IP 访问管理**：按黑白名单限制访问来源。
- **Web 终端**：通过浏览器连接本机或远程 SSH / Telnet 会话。
- **文件服务**：共享目录、用户管理与 WebDAV。
- **系统状态**：查看 CPU、内存、磁盘与网络概况。

## 快速开始

### 方式一：发布包（推荐）

```bash
# 在仓库根目录打包（会先构建前端，再把前端编译进服务端）
build/package.sh

# 解压 build/output/ 下生成的 tar.gz，运行解压出的 webstudio-server
./webstudio-server
```

默认只监听 `127.0.0.1:9409`，需要局域网访问时设置 `WEBSTUDIO_ADDR=0.0.0.0:9409`。打包参数与注意事项见 [build/README.md](build/README.md)。

### 方式二：Docker

```bash
build/docker-build.sh          # 构建镜像 webstudio:<版本>
build/docker-run.sh            # 交互式启动容器，推荐 host 网络模式
```

### 方式三：源码开发

```bash
# 后端：默认监听 127.0.0.1:9409
cd server && cargo run

# 前端：开发服务器默认 3003 端口，接口地址见 web/.env.development 中的 VITE_API_BASE_URL
cd web && npm ci && npm run dev
```

## 配置

服务端通过环境变量与 TOML 配置文件工作，完整列表见 [server/README.md](server/README.md)。常用变量：

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `WEBSTUDIO_ADDR` | `127.0.0.1:9409` | 监听地址 |
| `WEBSTUDIO_CONFIG_DIR` | 程序目录下的 `data/config` | TOML 配置目录（`auth.toml`、`ddns.toml` 等） |
| `WEBSTUDIO_LOG_DIR` | 程序目录下的 `data/log` | 运行日志目录 |

## 目录结构

```text
server/   后端（Rust + Axum），提供 /api 并托管前端产物
web/      前端（Vite + React + TypeScript + TDesign React）
build/    打包、Docker 构建与运行脚本
docs/     功能设计与实现说明
```

设计文档：[端口转发](docs/portforward.md)、[Web 服务（反向代理）](docs/webservice.md)、[lucky 功能原理参考](docs/lucky-implementation.md)、[设置页备忘](docs/settings-backlog.md)。

## 开发

- 后端测试：`cd server && cargo test`
- 前端构建与类型检查：`cd web && npm run build && npx tsc --noEmit`
- 修改前端代码后需要重新打包，内嵌的前端资源在编译时写入二进制。

## 许可证

本项目采用 [MIT 许可证](LICENSE) 开源。
