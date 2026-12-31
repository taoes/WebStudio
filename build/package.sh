#!/usr/bin/env bash
# WebStudio 自动打包脚本。
#
# 流程：构建前端 web/ -> 运行服务端测试 -> 以 embed-web 特性编译 release 版服务端
#       （web/dist 被编译进二进制）-> 生成 build/output/webstudio-<版本>-<系统>-<架构>.tar.gz。
#
# 用法（在仓库根目录或任意位置执行均可）：
#   build/package.sh                 完整打包
#   build/package.sh --skip-web      跳过前端构建，直接使用已有的 web/dist
#   build/package.sh --skip-tests    跳过服务端测试
#
# 依赖：node / npm（构建前端）、cargo（编译服务端）、tar。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WEB_DIR="$ROOT/web"
SERVER_DIR="$ROOT/server"
OUT_DIR="$ROOT/build/output"

SKIP_WEB=0
SKIP_TESTS=0
for arg in "$@"; do
  case "$arg" in
    --skip-web) SKIP_WEB=1 ;;
    --skip-tests) SKIP_TESTS=1 ;;
    -h|--help)
      sed -n '2,12p' "$0"
      exit 0
      ;;
    *)
      echo "未知参数: $arg（使用 --help 查看用法）" >&2
      exit 2
      ;;
  esac
done

# 检查依赖命令是否存在，缺失时尽早退出并给出明确提示。
require() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "缺少命令: $1，请先安装后再打包" >&2
    exit 1
  fi
}

log() {
  printf '\n==> %s\n' "$*"
}

require tar
require cargo
if [ "$SKIP_WEB" -eq 0 ]; then
  require npm
fi

if [ "$SKIP_WEB" -eq 0 ]; then
  log "构建前端 web/"
  cd "$WEB_DIR"
  # 首次构建或依赖缺失时按 package-lock.json 精确安装，保证与提交的版本一致。
  if [ ! -d node_modules ]; then
    npm ci
  fi
  npm run build
fi

# 内嵌资源依赖 web/dist/index.html，缺失时编译出的程序没有页面，因此在这里失败。
if [ ! -f "$WEB_DIR/dist/index.html" ]; then
  echo "缺少 web/dist/index.html，请去掉 --skip-web 重新构建前端" >&2
  exit 1
fi

if [ "$SKIP_TESTS" -eq 0 ]; then
  log "运行服务端测试"
  (cd "$SERVER_DIR" && cargo test --features embed-web --quiet)
fi

log "编译服务端（内嵌前端 web/dist）"
(cd "$SERVER_DIR" && cargo build --release --features embed-web)

BINARY="$SERVER_DIR/target/release/webstudio-server"
if [ ! -x "$BINARY" ]; then
  echo "未找到编译产物: $BINARY" >&2
  exit 1
fi

# 版本号取自 server/Cargo.toml 的 package.version；系统与架构用于区分发布包。
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$SERVER_DIR/Cargo.toml" | head -n 1)"
OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"
NAME="webstudio-${VERSION}-${OS}-${ARCH}"
PKG_DIR="$OUT_DIR/$NAME"

log "生成发布包 $NAME"
rm -rf "$PKG_DIR" "$OUT_DIR/$NAME.tar.gz"
mkdir -p "$PKG_DIR"
cp "$BINARY" "$PKG_DIR/webstudio-server"
cp "$ROOT/build/README.md" "$PKG_DIR/README.md"
tar -czf "$OUT_DIR/$NAME.tar.gz" -C "$OUT_DIR" "$NAME"

echo "完成: $OUT_DIR/$NAME.tar.gz"
echo "解压后直接运行 ./webstudio-server 即可，默认监听 127.0.0.1:9409。"
