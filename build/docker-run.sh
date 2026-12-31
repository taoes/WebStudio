#!/usr/bin/env bash
# 交互式启动 WebStudio 容器（docker run）。
#
# 直接运行会逐项询问，每项都有默认值，直接回车即可。推荐使用 host 网络模式。
#
# 用法：build/docker-run.sh [选项]
#   --image IMAGE          镜像（默认 webstudio:<版本>，与 docker-build.sh 一致）
#   --name NAME            容器名（默认 webstudio）
#   --network host|bridge  网络模式（默认 host，推荐）
#                          host：容器直接使用宿主机网络，局域网设备可访问，WOL 广播可用
#                          bridge：独立网络，通过端口映射访问
#   --port PORT            服务端口（默认 9409）
#   --bind ADDR            监听地址（默认 0.0.0.0，局域网可访问；填 127.0.0.1 仅本机可访问）
#   --data-dir DIR         宿主机数据目录（默认使用命名卷 webstudio-data）
#   --yes                  不询问，未指定的选项全部使用默认值
#   --dry-run              只打印 docker run 命令，不实际启动
#   -h, --help             显示用法
#
# 注意：脚本只会删除同名容器（即之前由本脚本启动的实例），数据卷与数据目录不受影响。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/server/Cargo.toml" | head -n 1)"
DEFAULT_IMAGE="webstudio:${VERSION}"

# 以下变量为空表示未指定，会在之后询问或取默认值。
IMAGE=""
NAME=""
NETWORK=""
PORT=""
BIND=""
DATA_DIR=""
ASSUME_YES=0
DRY_RUN=0

while [ $# -gt 0 ]; do
  case "$1" in
    --image) IMAGE="${2:?--image 需要参数}"; shift ;;
    --name) NAME="${2:?--name 需要参数}"; shift ;;
    --network) NETWORK="${2:?--network 需要参数}"; shift ;;
    --port) PORT="${2:?--port 需要参数}"; shift ;;
    --bind) BIND="${2:?--bind 需要参数}"; shift ;;
    --data-dir) DATA_DIR="${2:?--data-dir 需要参数}"; shift ;;
    --yes) ASSUME_YES=1 ;;
    --dry-run) DRY_RUN=1 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "未知参数: $1（使用 --help 查看用法）" >&2; exit 2 ;;
  esac
  shift
done

# 只有在终端中运行且没有 --yes 时才交互询问；脚本管道或 CI 中运行时使用默认值。
INTERACTIVE=0
if [ "$ASSUME_YES" -eq 0 ] && [ -t 0 ]; then
  INTERACTIVE=1
fi

# 询问一项设置并写入变量：ask 变量名 提示 默认值。直接回车使用默认值。
ask() {
  local answer
  read -r -p "$2 [$3]: " answer
  printf -v "$1" '%s' "${answer:-$3}"
}

# 解析一项设置：已通过参数指定则直接使用；否则交互询问或取默认值。
resolve() {
  local value="${!1}"
  if [ -n "$value" ]; then
    return 0
  fi
  if [ "$INTERACTIVE" -eq 1 ]; then
    ask "$1" "$2" "$3"
  else
    printf -v "$1" '%s' "$3"
  fi
}

# 网络模式菜单。host 为推荐项，并写明各自的适用场景。
ask_network() {
  echo "网络模式：" >&2
  echo "  1) host    宿主机网络（推荐）：局域网设备可直接访问，WOL 唤醒与端口转发可用" >&2
  echo "  2) bridge  端口映射：容器使用独立网络，只能通过映射的端口访问" >&2
  local answer
  read -r -p "请选择 [1]: " answer
  case "${answer:-1}" in
    1|host) NETWORK=host ;;
    2|bridge) NETWORK=bridge ;;
    *) echo "无效选择: $answer" >&2; exit 2 ;;
  esac
}

if [ -z "$NETWORK" ]; then
  if [ "$INTERACTIVE" -eq 1 ]; then
    ask_network
  else
    NETWORK=host
  fi
fi

resolve IMAGE "镜像" "$DEFAULT_IMAGE"
resolve NAME "容器名" "webstudio"
resolve PORT "服务端口" "9409"
resolve BIND "监听地址（0.0.0.0 允许局域网访问，127.0.0.1 仅本机）" "0.0.0.0"
# 挂载方式：宿主机目录便于备份与迁移（推荐）；命名卷由 Docker 管理。
if [ -z "$DATA_DIR" ] && [ "$INTERACTIVE" -eq 1 ]; then
  echo "数据挂载方式：" >&2
  echo "  1) 宿主机目录（推荐）：配置、账号与日志保存在指定目录，便于备份与迁移" >&2
  echo "  2) 命名卷 webstudio-data：由 Docker 管理，无法直接查看文件" >&2
  read -r -p "请选择 [1]: " answer
  case "${answer:-1}" in
    1|dir) ask DATA_DIR "宿主机目录" "$HOME/webstudio-data" ;;
    2|volume) DATA_DIR="" ;;
    *) echo "无效选择: $answer" >&2; exit 2 ;;
  esac
fi
# 统一为绝对路径（~ 展开为主目录），Docker 要求挂载源为绝对路径。
if [ -n "$DATA_DIR" ]; then
  DATA_DIR="${DATA_DIR/#\~/$HOME}"
  case "$DATA_DIR" in
    /*) ;;
    *) DATA_DIR="$PWD/$DATA_DIR" ;;
  esac
fi

case "$NETWORK" in
  host|bridge) ;;
  *) echo "网络模式只能是 host 或 bridge，当前为: $NETWORK" >&2; exit 2 ;;
esac
if ! [[ "$PORT" =~ ^[0-9]+$ ]] || [ "$PORT" -lt 1 ] || [ "$PORT" -gt 65535 ]; then
  echo "端口必须是 1-65535 之间的数字，当前为: $PORT" >&2
  exit 2
fi

if ! command -v docker >/dev/null 2>&1; then
  echo "缺少 docker 命令，请先安装 Docker" >&2
  exit 1
fi
if ! docker info >/dev/null 2>&1; then
  echo "无法连接 Docker 守护进程，请确认 Docker 已启动" >&2
  exit 1
fi
if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
  echo "本地没有镜像 ${IMAGE}，请先执行 build/docker-build.sh" >&2
  exit 1
fi

# 准备宿主机数据目录：创建目录，并确认容器用户（uid 10001）可以写入。
# Linux 上 bind mount 不会修正属主，属主不对时容器无法写入配置；Docker Desktop 的文件共享会处理权限，无需修改。
prepare_data_dir() {
  mkdir -p "$DATA_DIR"
  local owner
  owner="$(stat -c %u "$DATA_DIR" 2>/dev/null || echo unknown)"
  if [ "$owner" = "10001" ] || [ "$(uname -s)" = "Darwin" ]; then
    return 0
  fi
  echo "提示：数据目录 $DATA_DIR 的属主是 uid ${owner}，容器用户 uid 10001 可能无法写入。" >&2
  if [ "$INTERACTIVE" -eq 1 ]; then
    read -r -p "是否执行 sudo chown -R 10001:10001 ${DATA_DIR}？[Y/n]: " answer
    case "${answer:-Y}" in
      y|Y|yes|YES) sudo chown -R 10001:10001 "$DATA_DIR" ;;
      *) echo "已跳过，之后请手动执行：sudo chown -R 10001:10001 $DATA_DIR" >&2 ;;
    esac
  else
    echo "请执行：sudo chown -R 10001:10001 $DATA_DIR" >&2
  fi
}

# 汇总设置并提示风险。
echo
echo "即将启动："
echo "  镜像      $IMAGE"
echo "  容器名    $NAME"
if [ "$NETWORK" = host ]; then
  if [ "$(uname -s)" = Darwin ]; then
    echo "  网络模式  host（宿主机网络，macOS 下同时添加 -p ${BIND}:${PORT}:${PORT} 端口转发）"
  else
    echo "  网络模式  host（宿主机网络）"
  fi
else
  echo "  网络模式  bridge（端口映射 ${BIND}:${PORT} -> 容器 9409）"
fi
echo "  监听地址  ${BIND}:${PORT}"
if [ -n "$DATA_DIR" ]; then
  echo "  数据      宿主机目录 ${DATA_DIR}（挂载到 /data）"
else
  echo "  数据      命名卷 webstudio-data（挂载到 /data）"
fi
case "$(uname -s)" in
  Darwin|MINGW*|MSYS*|CYGWIN*)
    if [ "$NETWORK" = host ] && [ "$(uname -s)" != Darwin ]; then
      echo
      echo "提示：Windows 的 Docker Desktop 需要在 Settings → Resources → Network 中开启 Enable host networking，host 模式才能被局域网访问。" >&2
    fi
    ;;
esac
if [ "$BIND" = "0.0.0.0" ]; then
  echo
  echo "提示：监听 0.0.0.0 时局域网设备可以访问本服务。首次启动的默认账号为 admin / admin，请尽快修改密码。" >&2
fi

if [ "$INTERACTIVE" -eq 1 ]; then
  echo
  read -r -p "确认启动？[Y/n]: " answer
  case "${answer:-Y}" in
    y|Y|yes|YES) ;;
    *) echo "已取消"; exit 0 ;;
  esac
fi

# 数据目录只在真正启动时创建与检查，dry-run 不改动宿主机。
if [ -n "$DATA_DIR" ] && [ "$DRY_RUN" -eq 0 ]; then
  prepare_data_dir
fi

# 同名容器属于之前由本脚本启动的实例，删除后重建；数据卷与数据目录保持不动。
if docker container inspect "$NAME" >/dev/null 2>&1; then
  if [ "$DRY_RUN" -eq 0 ]; then
    echo "删除旧容器 ${NAME}（数据不受影响）"
    docker rm -f "$NAME" >/dev/null
  else
    echo "（dry-run）将删除旧容器 $NAME"
  fi
fi

# 按当前 NETWORK、BIND、PORT、DATA_DIR 组装 docker run 参数（结果放入全局数组 args）。
build_run_args() {
  args=(run -d --name "$NAME" --restart unless-stopped --init)
  if [ "$NETWORK" = host ]; then
    # host 模式下端口由服务自己监听，通过环境变量告诉它监听哪个地址与端口。
    args+=(--network host -e "WEBSTUDIO_ADDR=${BIND}:${PORT}")
    # macOS 上 host 网络共享的是 Docker 虚拟机（kiri / Docker Desktop）的网络，
    # 必须加 -p 才能把端口从 macOS 转发进虚拟机；原生 Linux 不允许同时使用，因此只在 macOS 上添加。
    if [ "$(uname -s)" = Darwin ]; then
      args+=(-p "${BIND}:${PORT}:${PORT}")
    fi
  else
    args+=(-p "${BIND}:${PORT}:9409")
  fi
  if [ -n "$DATA_DIR" ]; then
    args+=(-v "${DATA_DIR}:/data")
  else
    args+=(-v webstudio-data:/data)
  fi
  args+=("$IMAGE")
}

if [ "$DRY_RUN" -eq 1 ]; then
  build_run_args
  printf '（dry-run）docker'
  printf ' %q' "${args[@]}"
  echo
  exit 0
fi

# 启动容器。
start_container() {
  build_run_args
  docker "${args[@]}" >/dev/null
}

# 等待服务就绪：通过 127.0.0.1 访问健康检查接口，最多等待约 20 秒。
wait_ready() {
  local i
  for i in $(seq 1 20); do
    if curl -fsS -m 2 -o /dev/null "http://127.0.0.1:${PORT}/api/health" 2>/dev/null; then
      return 0
    fi
    sleep 1
  done
  return 1
}

# 服务不可达时输出原因。容器没有运行时打印日志；host 模式在 macOS / Windows 上通常是 Docker Desktop 未开启 host 网络。
explain_unreachable() {
  local status
  status="$(docker inspect -f '{{.State.Status}}' "$NAME" 2>/dev/null || echo unknown)"
  if [ "$status" != "running" ]; then
    echo "容器状态为 ${status}，启动失败。最近的日志：" >&2
    docker logs --tail 20 "$NAME" >&2 2>&1 || true
    return
  fi
  if [ "$NETWORK" = host ]; then
    case "$(uname -s)" in
      Darwin|MINGW*|MSYS*|CYGWIN*)
        echo "原因：macOS 上 host 模式的端口没有转发到宿主机。请确认 -p 映射已添加（docker port ${NAME}），或改用 bridge 模式。" >&2
        ;;
      *)
        echo "原因可能是防火墙阻止了端口 ${PORT}，或端口已被其他程序占用。可执行：ss -ltnp | grep :${PORT}" >&2
        ;;
    esac
  fi
}

echo
echo "正在启动容器 ${NAME}（${NETWORK} 模式）..."
start_container

if ! command -v curl >/dev/null 2>&1; then
  echo "未找到 curl，跳过可达性检查。访问地址：http://127.0.0.1:${PORT}"
  echo "查看日志：docker logs -f ${NAME}"
  exit 0
fi

if wait_ready; then
  echo "服务已就绪，访问地址：http://127.0.0.1:${PORT}（局域网请使用本机 IP:${PORT}）"
  echo "查看日志：docker logs -f ${NAME}"
  exit 0
fi

explain_unreachable

# macOS / Windows 上 host 模式不可用时，交互式询问是否改用 bridge 重新启动。
case "$(uname -s)" in
  Darwin|MINGW*|MSYS*|CYGWIN*)
    if [ "$NETWORK" = host ] && [ "$INTERACTIVE" -eq 1 ]; then
      echo
      read -r -p "是否改用 bridge 模式（端口映射 ${BIND}:${PORT}）重新启动？[Y/n]: " answer
      case "${answer:-Y}" in
        y|Y|yes|YES)
          NETWORK=bridge
          docker rm -f "$NAME" >/dev/null
          start_container
          if wait_ready; then
            echo "服务已就绪，访问地址：http://127.0.0.1:${PORT}"
            echo "查看日志：docker logs -f ${NAME}"
            exit 0
          fi
          explain_unreachable
          ;;
      esac
    fi
    ;;
esac

echo "服务未能就绪。查看日志：docker logs -f ${NAME}" >&2
exit 1
