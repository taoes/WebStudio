# WebStudio 打包与运行说明

本目录包含自动打包脚本 `package.sh`，以及本说明文档。脚本会先构建前端，再把前端产物（`web/dist`）编译进 Rust 服务端，最终生成**单个可执行文件**的发布包，分发时只需复制这一个程序即可运行。

## 一、打包（二进制）

在仓库中执行：

```bash
build/package.sh
```

脚本依次完成以下步骤，任何一步失败都会立即退出：

1. **构建前端**：在 `web/` 下执行 `npm run build`（首次或缺少 `node_modules` 时先执行 `npm ci`，按 `package-lock.json` 精确安装依赖）。
2. **运行服务端测试**：`cargo test --features embed-web`。
3. **编译服务端**：`cargo build --release --features embed-web`，`web/dist` 被内嵌进二进制。
4. **生成发布包**：输出到 `build/output/`，包括解压目录和压缩包。

发布包命名格式为 `webstudio-<版本>-<系统>-<架构>.tar.gz`，例如 `webstudio-0.1.0-darwin-arm64.tar.gz`。版本号取自 `server/Cargo.toml`。

### 打包参数

| 参数 | 作用 |
| --- | --- |
| `--skip-web` | 不重新构建前端，直接使用已有的 `web/dist`。要求 `web/dist/index.html` 存在，否则退出。 |
| `--skip-tests` | 跳过服务端测试，加快打包速度。正式发布前建议保留测试。 |
| `-h`, `--help` | 显示脚本用法。 |

### 依赖

- `node` 与 `npm`：构建前端（使用 `--skip-web` 时不需要）。
- `cargo`：Rust 工具链，编译服务端。
- `tar`：生成压缩包。

脚本面向 macOS 与 Linux，Windows 请在 WSL 或 Git Bash 中运行。

### 注意事项

- 内嵌的前端资源在**编译时**写入二进制。修改前端代码后，需要重新运行 `build/package.sh`，已发布的程序不会自动更新页面。
- 开发时不需要打包：直接启动后端即可，前端从 `web/dist` 磁盘目录读取（见下文 `WEBSTUDIO_WEB_DIR`）。

### 体积优化

- 服务端 release 配置见 `server/Cargo.toml` 的 `[profile.release]`：`opt-level = "s"`、`lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`。编译时间变长，二进制明显变小。
- 前端资源在编译服务端时由 `server/build.rs` 预压缩：文本类资源只嵌入 brotli（`.br`）与 gzip（`.gz`）两份副本，运行时按 `Accept-Encoding` 选择；图片等原样嵌入。

## 二、Docker

镜像由 `build/Dockerfile` 构建，三个阶段：Node 构建前端、Rust 以 `embed-web` 编译服务端、运行时镜像只包含最终二进制（基于 `debian:bookworm-slim`，以 uid 10001 非 root 运行，配置与日志位于 `/data`）。构建上下文为仓库根目录，`.dockerignore` 排除了 `target`、`node_modules`、`web/dist` 等目录。

| 脚本 / 文件 | 作用 |
| --- | --- |
| `build/docker-build.sh` | 构建镜像。`--tag`、`--platform`、`--no-cache`，`--save` 导出为 `build/output/*.tar.gz`。 |
| `build/docker-run.sh` | 交互式用 `docker run` 启动，逐项询问网络模式、端口、监听地址与数据挂载方式，每项都有默认值；推荐 `host` 网络模式。`--yes` 跳过询问，`--dry-run` 只打印命令。 |
| `build/docker-compose.yml` | compose 配置，数据保存在命名卷 `webstudio-data`，端口由 `WEBSTUDIO_PORT` 控制（默认 9409）。 |

```bash
# 构建并用 compose 启动
docker compose -f build/docker-compose.yml up -d --build

# 或者构建后交互式启动（推荐）
build/docker-build.sh
build/docker-run.sh

# 非交互：host 网络、宿主机目录挂载
build/docker-run.sh --yes --network host --data-dir ~/webstudio-data
```

`docker-run.sh` 的询问顺序：

1. **网络模式**：`1) host`（推荐，默认）局域网设备可直接访问，WOL 唤醒与端口转发可用；`2) bridge` 通过端口映射访问。
2. **镜像、容器名、服务端口、监听地址**：监听地址 `0.0.0.0` 允许局域网访问，`127.0.0.1` 仅本机。
3. **数据挂载**：`1) 宿主机目录`（推荐，默认 `~/webstudio-data`）保存配置、账号与日志，便于备份与迁移；`2) 命名卷 webstudio-data`。选择宿主机目录时，脚本会创建目录，并在 Linux 上检查属主；属主不是 uid 10001 时询问是否执行 `sudo chown -R 10001:10001`。

注意事项：

- 容器内的「本机终端」与系统监控是容器本身，不是宿主机。
- 推荐 host 网络模式。Linux 上 host 模式即宿主机网络。macOS 上（kiri 或 Docker Desktop）host 网络共享的是 Docker 虚拟机网络，因此 `docker-run.sh` 会在 host 模式下同时添加 `-p 地址:端口:端口`，把端口从 macOS 转发进去；这是 kiri 的要求。compose 文件默认仍使用端口映射，需要 host 模式时改为 `network_mode: host`（macOS 上还需同时添加 `ports`）。
- 使用宿主机目录时，容器以 uid 10001 运行，Linux 上需要目录属主为 10001（脚本会检查并询问）。
- 首次启动会创建默认账号 `admin / admin`，请尽快修改密码。

## 三、运行

解压发布包后，直接运行服务端：

```bash
tar -xzf webstudio-0.1.0-darwin-arm64.tar.gz
cd webstudio-0.1.0-darwin-arm64
./webstudio-server
```

默认监听 `http://127.0.0.1:9409`，只允许本机访问。需要局域网访问时，通过环境变量修改监听地址：

```bash
WEBSTUDIO_ADDR=0.0.0.0:9409 ./webstudio-server
```

监听到非本机地址后，请先在程序内配置好访问控制（IP 访问规则），再对外开放。

## 四、环境变量

所有变量都是可选的。未设置或只包含空白时，使用下表中的默认值。

| 变量 | 默认值 | 作用 |
| --- | --- | --- |
| `WEBSTUDIO_ADDR` | `127.0.0.1:9409` | HTTP 服务的监听地址，格式为 `IP:端口`。默认只监听本机回环地址；设为 `0.0.0.0:端口` 时接受所有网卡的连接。地址格式错误时程序直接启动失败。 |
| `WEBSTUDIO_WEB_DIR` | 未设置 | 前端资源来源。**未设置**时：发布包使用内嵌的前端；开发构建（未启用 `embed-web`）使用仓库内的 `web/dist`。**设置为目录**时：始终从该目录读取前端，目录中必须包含 `index.html`。可以用它替换前端而无需重新编译。 |
| `WEBSTUDIO_CONFIG_DIR` | 程序所在目录下的 `data/config` | 配置文件（TOML 格式）的保存目录，包含账号、密码哈希、JWT 密钥与各模块规则。**请勿泄露或提交到代码仓库**。显式设置时不会从旧版配置目录迁移。 |
| `WEBSTUDIO_LOG_DIR` | 程序所在目录下的 `data/log` | 运行日志目录，如动态域名的同步日志等，按模块分子目录保存。 |
| `WEBSTUDIO_CORS_ORIGINS` | `http://localhost:3003,http://127.0.0.1:3003` | 允许跨域访问 `/api` 的前端来源（完整的 Origin，含协议与端口），多个用英文逗号分隔。生产环境前端与后端同源，无需设置；仅在前端开发服务器直连后端时才需要。 |
| `RUST_LOG` | `webstudio_server=info,tower_http=info` | 日志级别过滤，使用标准的 `tracing` 过滤语法。例如 `RUST_LOG=webstudio_server=debug` 可以查看更详细的日志。 |

### 配置目录与旧版本迁移

使用默认配置目录时，如果程序所在目录下存在旧版本的 `config/webstudio`，而新目录 `data/config` 尚无配置，程序启动时会把旧配置复制到新目录，避免账号与规则被重置。显式设置 `WEBSTUDIO_CONFIG_DIR` 后不做此迁移。

### 示例

```bash
# 局域网访问，并把配置和日志放到指定目录
WEBSTUDIO_ADDR=0.0.0.0:9409 \
WEBSTUDIO_CONFIG_DIR=/var/lib/webstudio/config \
WEBSTUDIO_LOG_DIR=/var/log/webstudio \
./webstudio-server

# 使用磁盘上的前端目录（例如替换为自定义页面）
WEBSTUDIO_WEB_DIR=/opt/webstudio/dist ./webstudio-server
```
