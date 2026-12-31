#!/usr/bin/env bash
# 使用 docker run 启动 WebStudio 容器（与 build/docker-compose.yml 效果相同，适合不使用 compose 的场景）。
#
# 用法：build/docker-run.sh [选项]
#   --image IMAGE      镜像，默认 webstudio:<版本>（与 docker-build.sh 默认值一致）
#   --name NAME        容器名，默认 webstudio。同名容器会先被删除再启动，数据卷不受影响。
#   --port PORT        宿主机端口，映射到容器内 9409，默认 9409
#   --data-dir DIR     宿主机数据目录，挂载到容器 /data（配置、账号、日志）。
#                      默认使用命名卷 webstudio-data，数据由 Docker 管理。
#                      使用目录时，容器以 uid 10001 运行，需要先执行：
#                        sudo chown -R 10001:10001 DIR
#   --host-network     使用宿主机网络（仅 Linux 有效）。服务直接监听宿主机 9409，--port 不再生效。
#   -h, --help         显示用法
#
# 启动后访问：http://127.0.0.1:<端口>
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/server/Cargo.toml" | head -n 1)"

IMAGE="webstudio:${VERSION}"
NAME="webstudio"
PORT="9409"
DATA_DIR=""
HOST_NETWORK=0

while [ $# -gt 0 ]; do
  case "$1" in
    --image) IMAGE="${2:?--image 需要参数}"; shift ;;
    --name) NAME="${2:?--name 需要参数}"; shift ;;
    --port) PORT="${2:?--port 需要参数}"; shift ;;
    --data-dir) DATA_DIR="${2:?--data-dir 需要参数}"; shift ;;
    --host-network) HOST_NETWORK=1 ;;
    -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "未知参数: $1（使用 --help 查看用法）" >&2; exit 2 ;;
  esac
  shift
done

if ! command -v docker >/dev/null 2>&1; then
  echo "缺少 docker 命令，请先安装 Docker" >&2
  exit 1
fi
if ! docker info >/dev/null 2>&1; then
  echo "无法连接 Docker 守护进程，请确认 Docker 已启动" >&2
  exit 1
fi
if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
  echo "本地没有镜像 $IMAGE，请先执行 build/docker-build.sh" >&2
  exit 1
fi

# 只删除同名容器（即本脚本之前启动的实例），数据卷保持不动。
if docker container inspect "$NAME" >/dev/null 2>&1; then
  echo "删除旧容器 $NAME（数据卷不受影响）"
  docker rm -f "$NAME" >/dev/null
fi

args=(run -d --name "$NAME" --restart unless-stopped --init)
if [ "$HOST_NETWORK" -eq 1 ]; then
  args+=(--network host)
else
  args+=(-p "${PORT}:9409")
fi
if [ -n "$DATA_DIR" ]; then
  mkdir -p "$DATA_DIR"
  args+=(-v "$(cd "$DATA_DIR" && pwd):/data")
else
  args+=(-v webstudio-data:/data)
fi
args+=("$IMAGE")

docker "${args[@]}" >/dev/null
if [ "$HOST_NETWORK" -eq 1 ]; then
  echo "容器 $NAME 已启动（宿主机网络），访问：http://127.0.0.1:9409"
else
  echo "容器 $NAME 已启动，访问：http://127.0.0.1:${PORT}"
fi
echo "查看日志：docker logs -f $NAME"
