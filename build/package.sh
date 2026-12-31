#!/usr/bin/env bash
# WebStudio 自动打包脚本。
#
# 流程：构建前端 web/ -> 运行服务端测试 -> 以 embed-web 特性编译 release 版服务端
#       （web/dist 被预压缩并编译进二进制）-> 生成 build/output/webstudio-<版本>-<系统>-<架构>.tar.gz。
#
# 每次运行都会写日志到 build/output/logs/package-<时间>.log，终端输出与日志内容相同。
#
# 用法（在仓库内任意位置执行）：
#   build/package.sh                 完整打包（发布用，LTO 为 fat，编译较慢）
#   build/package.sh --skip-web      跳过前端构建，直接使用已有的 web/dist
#   build/package.sh --skip-tests    跳过服务端测试
#   build/package.sh --fast          日常验证用：LTO 改为 thin 且并行代码生成，编译明显更快，
#                                    产物体积略大，不要用于正式发布
#   build/package.sh --help          显示本说明
#
# 依赖：node / npm（构建前端）、cargo（编译服务端）、tar、shasum 或 sha256sum。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WEB_DIR="$ROOT/web"
SERVER_DIR="$ROOT/server"
OUT_DIR="$ROOT/build/output"
LOG_DIR="$OUT_DIR/logs"
START_TIME="$(date +%Y%m%d-%H%M%S)"
LOG_FILE="$LOG_DIR/package-${START_TIME}.log"

SKIP_WEB=0
SKIP_TESTS=0
FAST=0
for arg in "$@"; do
  case "$arg" in
    --skip-web) SKIP_WEB=1 ;;
    --skip-tests) SKIP_TESTS=1 ;;
    --fast) FAST=1 ;;
    -h|--help)
      sed -n '2,18p' "$0"
      exit 0
      ;;
    *)
      echo "未知参数: ${arg}（使用 --help 查看用法）" >&2
      exit 2
      ;;
  esac
done

# 先创建日志目录，再把之后的所有输出同时写到终端与日志文件。
mkdir -p "$LOG_DIR"
exec > >(tee -a "$LOG_FILE") 2>&1

log() {
  printf '[%s] %s\n' "$(date +%H:%M:%S)" "$*"
}

# 步骤计时：step_begin 名称 与 step_end 名称 成对使用。
STEP_NAME=""
STEP_START=0
step_begin() {
  STEP_NAME="$1"
  STEP_START=$SECONDS
  printf '\n==> [%s] %s\n' "$(date +%H:%M:%S)" "$STEP_NAME"
}
step_end() {
  printf '<-- %s 完成，用时 %d 秒\n' "$STEP_NAME" $((SECONDS - STEP_START))
}

on_error() {
  local line="$1"
  printf '\n!!! 打包失败：第 %s 行附近出错（步骤：%s）\n' "$line" "${STEP_NAME:-未知}"
  printf '!!! 完整日志：%s\n' "$LOG_FILE"
}
trap 'on_error $LINENO' ERR

# 检查依赖命令是否存在，缺失时尽早退出并给出明确提示。
require() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "缺少命令: $1，请先安装后再打包" >&2
    exit 1
  fi
}

# 输出 SHA-256，macOS 使用 shasum，Linux 使用 sha256sum。
sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

PACKAGE_START=$SECONDS
log "开始打包（参数：skip-web=$SKIP_WEB skip-tests=$SKIP_TESTS fast=${FAST}）"
log "日志文件：$LOG_FILE"
log "仓库目录：$ROOT"

require tar
require cargo
if [ "$SKIP_WEB" -eq 0 ]; then
  require npm
fi
if ! command -v sha256sum >/dev/null 2>&1; then
  require shasum
fi

if [ "$SKIP_WEB" -eq 0 ]; then
  step_begin "构建前端 web/"
  cd "$WEB_DIR"
  # 首次构建或依赖缺失时按 package-lock.json 精确安装，保证与提交的版本一致。
  if [ ! -d node_modules ]; then
    log "node_modules 不存在，执行 npm ci"
    npm ci
  fi
  npm run build
  step_end
else
  log "跳过前端构建（--skip-web）"
fi

# 内嵌资源依赖 web/dist/index.html，缺失时编译出的程序没有页面，因此在这里失败。
if [ ! -f "$WEB_DIR/dist/index.html" ]; then
  echo "缺少 web/dist/index.html，请去掉 --skip-web 重新构建前端" >&2
  exit 1
fi

if [ "$SKIP_TESTS" -eq 0 ]; then
  step_begin "运行服务端测试"
  (cd "$SERVER_DIR" && cargo test --features embed-web --quiet)
  step_end
else
  log "跳过服务端测试（--skip-tests）"
fi

# --fast 通过环境变量覆盖 release 配置，不修改 Cargo.toml；发布时不要使用。
BUILD_ENV=()
if [ "$FAST" -eq 1 ]; then
  BUILD_ENV=(CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16)
  log "--fast：LTO=thin，codegen-units=16（产物仅用于验证）"
fi

step_begin "编译服务端（内嵌前端 web/dist）"
(cd "$SERVER_DIR" && env "${BUILD_ENV[@]}" cargo build --release --features embed-web)
step_end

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

step_begin "生成发布包 $NAME"
rm -rf "$PKG_DIR" "$OUT_DIR/$NAME.tar.gz"
mkdir -p "$PKG_DIR"
cp "$BINARY" "$PKG_DIR/webstudio-server"
cp "$ROOT/build/README.md" "$PKG_DIR/README.md"
tar -czf "$OUT_DIR/$NAME.tar.gz" -C "$OUT_DIR" "$NAME"
step_end

ARCHIVE="$OUT_DIR/$NAME.tar.gz"
printf '\n==> 打包结果\n'
printf '  文件：%s\n' "$ARCHIVE"
printf '  二进制大小：%s 字节\n' "$(wc -c < "$BINARY" | tr -d ' ')"
printf '  压缩包大小：%s 字节\n' "$(wc -c < "$ARCHIVE" | tr -d ' ')"
printf '  SHA-256：%s\n' "$(sha256_of "$ARCHIVE")"
printf '  总用时：%d 秒\n' $((SECONDS - PACKAGE_START))
printf '\n完成。解压后运行 ./webstudio-server 即可，默认监听 127.0.0.1:9409。\n'
printf '日志：%s\n' "$LOG_FILE"
