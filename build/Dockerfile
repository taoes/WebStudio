# WebStudio 镜像构建文件。
#
# 构建上下文必须是仓库根目录（build/docker-build.sh 与 build/docker-compose.yml 已经按此设置）。
#
# 三个阶段：
#   web     ：用 Node 构建前端，产物为 web/dist；
#   server  ：用 Rust 以 embed-web 特性编译服务端，前端在 build.rs 中预先压缩并内嵌进二进制；
#   runtime ：只包含最终二进制与运行所需的少量系统工具，以非 root 用户运行。

ARG NODE_IMAGE=node:22-bookworm-slim
ARG RUST_IMAGE=rust:1-bookworm
ARG RUNTIME_IMAGE=debian:bookworm-slim

# ---------- 阶段一：前端 ----------
FROM ${NODE_IMAGE} AS web
WORKDIR /src/web
# 先复制依赖清单并安装，依赖没有变化时可以复用缓存层。
COPY web/package.json web/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY web/ ./
RUN npm run build

# ---------- 阶段二：服务端 ----------
FROM ${RUST_IMAGE} AS server
# cmake：aws-lc-sys（rustls 的加密后端）在部分平台编译时需要它。
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY server/ ./server/
# server/build.rs 读取 ../web/dist，因此前端产物放在同级目录。
COPY --from=web /src/web/dist ./web/dist
WORKDIR /src/server
# 编译产物位于缓存挂载的 target 目录中，因此在同一条 RUN 内复制出来，否则镜像层里拿不到它。
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/server/target \
    cargo build --release --features embed-web \
 && cp target/release/webstudio-server /usr/local/bin/webstudio-server

# ---------- 阶段三：运行时 ----------
FROM ${RUNTIME_IMAGE} AS runtime
# ca-certificates：HTTPS 请求（如 ACME 证书签发、DDNS 同步）需要系统根证书。
# iputils-ping：Web 终端的连通性检查通过 ping 命令完成。
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates iputils-ping \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --system --gid 10001 webstudio \
 && useradd --system --uid 10001 --gid webstudio --home-dir /data --shell /usr/sbin/nologin webstudio \
 && mkdir -p /data/config /data/log \
 && chown -R webstudio:webstudio /data

COPY --from=server /usr/local/bin/webstudio-server /usr/local/bin/webstudio-server

# 容器内必须监听 0.0.0.0，否则端口映射无法访问；配置与日志写入 /data，便于挂载持久化。
ENV WEBSTUDIO_ADDR=0.0.0.0:9409 \
    WEBSTUDIO_CONFIG_DIR=/data/config \
    WEBSTUDIO_LOG_DIR=/data/log

VOLUME ["/data"]
USER webstudio
WORKDIR /data
EXPOSE 9409
ENTRYPOINT ["/usr/local/bin/webstudio-server"]
