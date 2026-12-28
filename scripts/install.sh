#!/usr/bin/env bash
# ai-knowledge 一键安装脚本：准备依赖 → 获取仓库 → 生成配置 → 启动单机全栈 → 健康检查。
set -euo pipefail

REPO_URL="${AIK_REPO_URL:-https://github.com/erikwang2013/ai-knowledge.git}"
DEFAULT_DOCKER_INSTALL_URL="https://get.docker.com"
# 2026-12-28 抓取的 https://get.docker.com 脚本哈希；官方更新脚本后用 AIK_DOCKER_INSTALL_SHA256 覆盖
DEFAULT_DOCKER_INSTALL_SHA256="c9e2607b313b7a208027fa225b9d0454e72c9ff4cd0e2c5f7a9edd8eb6a890e4"
DOCKER_INSTALL_URL="${AIK_DOCKER_INSTALL_URL:-$DEFAULT_DOCKER_INSTALL_URL}"
if [[ -n "${AIK_DOCKER_INSTALL_SHA256:-}" ]]; then
  DOCKER_INSTALL_SHA256="$AIK_DOCKER_INSTALL_SHA256"
elif [[ "$DOCKER_INSTALL_URL" == "$DEFAULT_DOCKER_INSTALL_URL" ]]; then
  DOCKER_INSTALL_SHA256="$DEFAULT_DOCKER_INSTALL_SHA256"
else
  DOCKER_INSTALL_SHA256=""
fi
DEFAULT_BRANCH="v1.3.6"
BRANCH="${AIK_BRANCH:-$DEFAULT_BRANCH}"
TARGET_DIR=""
INSTALL_DEPS=1
SUDO=()
TMP_DIR=""
DOCKER_VIA_SUDO=0

log() { printf '[ai-knowledge] %s\n' "$*" >&2; }
die() { printf '[ai-knowledge] 错误: %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

cleanup() {
  if [[ -n "$TMP_DIR" && -d "$TMP_DIR" ]]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup EXIT

as_root() {
  if (( ${#SUDO[@]} > 0 )); then
    "${SUDO[@]}" "$@"
  else
    "$@"
  fi
}

can_root() {
  [[ $EUID -eq 0 ]] || have sudo
}

usage() {
  cat <<'EOF'
用法: ./scripts/install.sh [选项]
      curl -fsSL https://raw.githubusercontent.com/erikwang2013/ai-knowledge/main/scripts/install.sh | bash

一键安装 ai-knowledge 单机版（MySQL / Redis / Qdrant / server / web + nginx）。
在仓库内运行时直接部署当前仓库；通过 curl 运行时克隆仓库到 ./ai-knowledge（或用 --dir 指定）。

选项:
  --dir <路径>           远程模式下的安装目录（默认 ./ai-knowledge）
  --branch <分支/标签>   远程模式克隆的分支 / 标签（默认不可变发布标签 v1.3.6，也可用 AIK_BRANCH 指定）
  --no-deps              缺少依赖时只报错退出，不自动安装
  --help                 显示本帮助

Linux 下缺少 git / curl / openssl / envsubst 时通过系统包管理器安装；
缺少 Docker 或 Compose v2 时执行 Docker 官方安装脚本 https://get.docker.com
（默认校验脚本 SHA256；自定义 AIK_DOCKER_INSTALL_URL 时必须同时设置 AIK_DOCKER_INSTALL_SHA256）。
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dir)
      [[ $# -ge 2 && -n "$2" ]] || die "--dir 需要一个路径参数"
      [[ "$2" != -* ]] || die "--dir 路径不能以 - 开头"
      TARGET_DIR="$2"
      shift 2
      ;;
    --branch)
      [[ $# -ge 2 && -n "$2" ]] || die "--branch 需要一个分支名"
      [[ "$2" != -* ]] || die "分支名不能以 - 开头"
      BRANCH="$2"
      shift 2
      ;;
    --no-deps)
      INSTALL_DEPS=0
      shift
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      echo "未知选项: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ $EUID -eq 0 ]]; then
  SUDO=()
elif have sudo; then
  SUDO=(sudo)
fi

# 在仓库内运行时直接使用当前仓库；否则（如 curl | bash）稍后克隆。
SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
fi
REPO_ROOT=""
if [[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/../deploy/compose-up.sh" ]]; then
  REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd -P)"
fi
NEED_CLONE=0
[[ -n "$REPO_ROOT" ]] || NEED_CLONE=1

ensure_base_deps() {
  local -a missing=()
  have openssl || missing+=(openssl)
  have envsubst || missing+=(envsubst)
  have curl || missing+=(curl)
  if [[ "$NEED_CLONE" == 1 ]] && ! have git; then
    missing+=(git)
  fi
  (( ${#missing[@]} > 0 )) || return 0

  if [[ "$INSTALL_DEPS" != 1 ]]; then
    die "缺少依赖: ${missing[*]}。请手动安装后重试（Debian/Ubuntu: sudo apt-get install -y git curl openssl gettext-base；macOS: brew install git curl openssl gettext）"
  fi
  if [[ "$(uname -s)" != "Linux" ]]; then
    die "缺少依赖: ${missing[*]}。自动安装仅支持 Linux；macOS 请先安装 Docker Desktop 及 git / curl / openssl / envsubst（brew install git curl openssl gettext）"
  fi
  can_root || die "缺少依赖: ${missing[*]}，且当前用户不是 root 也没有 sudo，无法自动安装"

  log "安装系统依赖: ${missing[*]}"
  if have apt-get; then
    as_root env DEBIAN_FRONTEND=noninteractive apt-get update -y
    as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y ca-certificates curl git openssl gettext-base
  elif have dnf; then
    as_root dnf install -y ca-certificates curl git openssl gettext
  elif have yum; then
    as_root yum install -y ca-certificates curl git openssl gettext
  elif have apk; then
    as_root apk add --no-cache ca-certificates curl git openssl gettext
  elif have pacman; then
    as_root pacman -Sy --noconfirm ca-certificates curl git openssl gettext
  elif have zypper; then
    as_root zypper --non-interactive install ca-certificates curl git openssl gettext
  else
    die "未识别的包管理器，请手动安装缺失依赖后重试: ${missing[*]}"
  fi

  have openssl || die "openssl 安装后仍不可用"
  have envsubst || die "envsubst 安装后仍不可用（请确认 gettext / gettext-base 已安装）"
  have curl || die "curl 安装后仍不可用"
  if [[ "$NEED_CLONE" == 1 ]]; then
    have git || die "git 安装后仍不可用"
  fi
}

start_docker_service() {
  if have systemctl && [[ -d /run/systemd/system ]]; then
    as_root systemctl enable --now docker >/dev/null 2>&1 || true
  elif have service; then
    as_root service docker start >/dev/null 2>&1 || true
  fi
}

sha256_file() {
  if have sha256sum; then
    sha256sum "$1" | cut -d' ' -f1
  elif have shasum; then
    shasum -a 256 "$1" | cut -d' ' -f1
  else
    return 1
  fi
}

ensure_docker() {
  if have docker && docker compose version >/dev/null 2>&1; then
    return 0
  fi
  if [[ "$INSTALL_DEPS" != 1 ]]; then
    die "需要 Docker 24+ 与 Docker Compose v2；请安装后重试（或去掉 --no-deps 自动安装）"
  fi
  if [[ "$(uname -s)" != "Linux" ]]; then
    die "自动安装 Docker 仅支持 Linux；macOS / Windows 请安装 Docker Desktop 后重试"
  fi
  can_root || die "缺少 Docker / Compose v2，且当前用户不是 root 也没有 sudo，无法自动安装"

  if [[ -z "$DOCKER_INSTALL_SHA256" ]]; then
    die "使用自定义 AIK_DOCKER_INSTALL_URL 时必须同时设置 AIK_DOCKER_INSTALL_SHA256 校验下载脚本"
  fi
  if ! have sha256sum && ! have shasum; then
    die "缺少 sha256sum / shasum，无法校验 Docker 安装脚本哈希"
  fi

  log "未检测到 Docker / Compose v2，执行 Docker 安装脚本 $DOCKER_INSTALL_URL"
  local installer want actual
  installer="$(mktemp)"
  if ! curl -fsSL --max-time 120 "$DOCKER_INSTALL_URL" -o "$installer"; then
    rm -f "$installer"
    die "下载 Docker 安装脚本失败，请检查网络后重试"
  fi
  want="$(printf '%s' "$DOCKER_INSTALL_SHA256" | tr 'A-F' 'a-f')"
  actual="$(sha256_file "$installer" || true)"
  if [[ -z "$actual" || "$actual" != "$want" ]]; then
    rm -f "$installer"
    die "Docker 安装脚本 SHA256 校验失败（期望 $want，实际 ${actual:-无法计算}）"
  fi
  if ! as_root sh "$installer"; then
    rm -f "$installer"
    die "Docker 安装失败，请检查系统是否受支持后重试"
  fi
  rm -f "$installer"
  start_docker_service

  have docker || die "Docker 安装后仍不可用"
  docker compose version >/dev/null 2>&1 || die "Docker Compose v2 安装后仍不可用"
}

setup_docker_access() {
  if docker info >/dev/null 2>&1; then
    return 0
  fi
  local i
  if [[ $EUID -eq 0 ]]; then
    start_docker_service
    for i in $(seq 1 20); do
      docker info >/dev/null 2>&1 && return 0
      sleep 1
    done
    die "Docker 守护进程不可用，请检查 docker 服务状态"
  fi
  can_root || die "当前用户无权访问 Docker 守护进程；请将 $(id -un) 加入 docker 组或使用 root 运行"

  for i in $(seq 1 15); do
    docker info >/dev/null 2>&1 && return 0
    sleep 1
  done

  if ! as_root docker info >/dev/null 2>&1; then
    start_docker_service
    for i in $(seq 1 20); do
      as_root docker info >/dev/null 2>&1 && break
      sleep 1
    done
  fi
  as_root docker info >/dev/null 2>&1 || die "无法访问 Docker 守护进程，请检查 docker 服务状态"

  if have getent && have usermod && getent group docker >/dev/null 2>&1; then
    if ! id -nG "$(id -un)" | tr ' ' '\n' | grep -qx docker; then
      log "将用户 $(id -un) 加入 docker 组（重新登录后生效）"
      as_root usermod -aG docker "$(id -un)" || true
    fi
  fi

  TMP_DIR="$(mktemp -d)"
  cat > "$TMP_DIR/docker" <<'EOF'
#!/usr/bin/env bash
exec sudo docker "$@"
EOF
  chmod +x "$TMP_DIR/docker"
  export PATH="$TMP_DIR:$PATH"
  DOCKER_VIA_SUDO=1
  log "当前会话通过 sudo 调用 docker（重新登录后可直接运行 docker compose）"
}

prepare_repo() {
  if [[ -n "$REPO_ROOT" ]]; then
    log "使用当前仓库: $REPO_ROOT"
    return 0
  fi
  local dir="${TARGET_DIR:-$PWD/ai-knowledge}"
  if [[ -d "$dir" ]]; then
    if [[ -f "$dir/deploy/compose-up.sh" ]]; then
      REPO_ROOT="$(cd "$dir" && pwd -P)"
      log "复用已有仓库: $REPO_ROOT"
      return 0
    fi
    if [[ -n "$(ls -A "$dir" 2>/dev/null || true)" ]]; then
      die "目录 $dir 已存在且不是 ai-knowledge 仓库，请用 --dir 指定其他目录"
    fi
  else
    local parent
    parent="$(dirname "$dir")"
    [[ -d "$parent" ]] || mkdir -p "$parent" || die "无法创建目录 $parent"
  fi

  log "克隆 $REPO_URL（分支 $BRANCH）到 $dir"
  git clone --depth 1 --branch "$BRANCH" "$REPO_URL" "$dir" || die "克隆仓库失败，请检查分支 / 网络后重试"
  REPO_ROOT="$(cd "$dir" && pwd -P)"
}

run_install() {
  local compose_script="$REPO_ROOT/deploy/compose-up.sh"
  [[ -f "$compose_script" ]] || die "找不到 $compose_script"

  log "开始部署（首次构建镜像需要数分钟）"
  bash "$compose_script"

  local env_file="$REPO_ROOT/deploy/.env" host="127.0.0.1" port="8081" val
  if [[ -f "$env_file" ]]; then
    val="$(grep -E '^HTTP_HOST=' "$env_file" | tail -n 1 | cut -d= -f2- || true)"
    if [[ -n "$val" && "$val" != "0.0.0.0" && "$val" != "::" ]]; then
      host="$val"
    fi
    val="$(grep -E '^HTTP_PORT=' "$env_file" | tail -n 1 | cut -d= -f2- || true)"
    if [[ "$val" =~ ^[0-9]+$ ]]; then
      port="$val"
    fi
  fi

  local health_url="http://${host}:${port}/api/v1/health"
  local docker_cmd="docker"
  if [[ "$DOCKER_VIA_SUDO" == 1 ]]; then
    docker_cmd="sudo docker"
  fi

  if have curl; then
    log "等待健康检查: $health_url"
    local ready=0 i
    for i in $(seq 1 90); do
      if curl -fsS --max-time 2 "$health_url" >/dev/null 2>&1; then
        ready=1
        break
      fi
      sleep 2
    done
    if [[ "$ready" != 1 ]]; then
      printf '[ai-knowledge] 错误: 180 秒内健康检查未通过（%s）\n' "$health_url" >&2
      printf '查看日志: cd %s/deploy && %s compose logs --tail=100 server\n' "$REPO_ROOT" "$docker_cmd" >&2
      exit 1
    fi
  fi

  printf '\nai-knowledge 安装完成\n'
  printf '  管理后台:  http://%s:%s （用户名 admin）\n' "$host" "$port"
  printf '  初始密码:  %s/deploy/.env 中的 INITIAL_ADMIN_PASSWORD（仅首次建库生效，登录后请立即修改）\n' "$REPO_ROOT"
  printf '  健康检查:  curl -fsS %s\n' "$health_url"
  printf '  知识入库:  cd %s/deploy && %s compose run --rm -e AK_SNOWFLAKE_WORKER=2 --entrypoint /app/ai_worker server\n' "$REPO_ROOT" "$docker_cmd"
  if [[ "$DOCKER_VIA_SUDO" == 1 ]]; then
    printf '  提示:      当前会话通过 sudo 调用 docker；重新登录后可直接运行 docker compose 命令\n'
  fi
}

derive_app_version() {
  APP_VERSION=""
  if have git; then
    APP_VERSION="$(git -C "$REPO_ROOT" describe --tags --exact-match 2>/dev/null || true)"
  fi
  if [[ -n "$APP_VERSION" ]]; then
    export APP_VERSION
    log "检测到发布标签版本: $APP_VERSION"
  fi
}

main() {
  ensure_base_deps
  prepare_repo
  derive_app_version
  ensure_docker
  setup_docker_access
  run_install
}

main
