#!/usr/bin/env bash
# 构建 WebStudio Docker 镜像（使用 build/Dockerfile，构建上下文为仓库根目录）。
#
# 用法：build/docker-build.sh [选项]
#   --tag IMAGE:TAG     镜像名与标签，默认 webstudio:<版本>（版本取自 server/Cargo.toml）
#   --platform PLATFORM 目标平台，如 linux/amd64、linux/arm64；默认与宿主机一致。
#                       跨架构构建依赖 QEMU 模拟，速度很慢，建议在目标架构的机器上构建。
#   --no-cache          不使用构建缓存
#   --save              构建后把镜像导出为 build/output/<镜像名>.tar.gz，便于离线导入
#   -h, --help          显示用法
#
# 导入离线镜像：gunzip -c build/output/<文件>.tar.gz | docker load
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="$ROOT/build/output"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/server/Cargo.toml" | head -n 1)"

TAG="webstudio:${VERSION}"
PLATFORM=""
NO_CACHE=0
SAVE=0

while [ $# -gt 0 ]; do
  case "$1" in
    --tag) TAG="${2:?--tag 需要参数}"; shift ;;
    --platform) PLATFORM="${2:?--platform 需要参数}"; shift ;;
    --no-cache) NO_CACHE=1 ;;
    --save) SAVE=1 ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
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

args=(build -f "$ROOT/build/Dockerfile" -t "$TAG")
[ -n "$PLATFORM" ] && args+=(--platform "$PLATFORM")
[ "$NO_CACHE" -eq 1 ] && args+=(--no-cache)
args+=("$ROOT")

printf '\n==> 构建镜像 %s\n' "$TAG"
DOCKER_BUILDKIT=1 docker "${args[@]}"

if [ "$SAVE" -eq 1 ]; then
  mkdir -p "$OUT_DIR"
  # 文件名中的 : 与 / 替换为 -，避免路径问题。
  FILE="$OUT_DIR/$(echo "$TAG" | tr ':/' '--').tar.gz"
  printf '\n==> 导出镜像到 %s\n' "$FILE"
  docker save "$TAG" | gzip > "$FILE"
  echo "完成: $FILE"
fi

echo "完成: 镜像 $TAG 已构建。运行：build/docker-run.sh --image $TAG"
