#!/usr/bin/env bash
# ai-knowledge 单机部署一键脚本：生成 .env 与 conf/app.conf，校验后启动 compose 全栈。
set -euo pipefail
cd "$(dirname "$0")"

ENV_FILE=".env"
CONF_DIR="conf"
CONF_FILE="conf/app.conf"
TEMPLATE="app.conf.template"
FORCE_REINIT=0
RESET=0
ASSUME_YES=0

usage() {
  cat <<'EOF'
用法: ./compose-up.sh [选项]

默认：deploy/.env 不存在时生成随机密钥并渲染 deploy/conf/app.conf，
校验通过后执行 docker compose up -d --build 启动全栈。

选项:
  --force-reinit  备份现有 .env 与 conf/app.conf（后缀 .bak.<时间戳>）后重新生成
                  （保留 MYSQL_ROOT_PASSWORD / MYSQL_DATABASE 与端口映射以兼容已有数据卷/部署，轮换其它密钥并重建 server）
  --reset         停止并删除容器与数据卷（docker compose down -v）；需输入 RESET 确认
  --yes           与 --reset 同用，跳过确认
  --help          显示本帮助
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --force-reinit) FORCE_REINIT=1 ;;
    --reset) RESET=1 ;;
    --yes) ASSUME_YES=1 ;;
    --help|-h) usage; exit 0 ;;
    *) echo "未知选项: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

command -v docker >/dev/null || { echo "未找到 docker，请先安装 Docker 与 Docker Compose 插件" >&2; exit 1; }
docker compose version >/dev/null 2>&1 || { echo "未找到 docker compose 插件（需要 Docker Compose v2）" >&2; exit 1; }

if [[ "$RESET" == 1 ]]; then
  if [[ "$ASSUME_YES" != 1 ]]; then
    read -r -p "将删除所有容器与数据卷（MySQL / Redis / Qdrant / 上传文件），输入 RESET 确认: " answer
    [[ "$answer" == "RESET" ]] || { echo "已取消"; exit 1; }
  fi
  if [[ -f "$ENV_FILE" ]]; then
    set -a
    # shellcheck disable=SC1090
    . "./$ENV_FILE"
    set +a
  fi
  # compose 的 :? 校验需要这两个变量，即使没有 .env 也能 down -v
  export MYSQL_ROOT_PASSWORD="${MYSQL_ROOT_PASSWORD:-unused}" REDIS_PASSWORD="${REDIS_PASSWORD:-unused}"
  docker compose down -v
  exit 0
fi

command -v openssl >/dev/null || { echo "未找到 openssl，无法生成随机密钥" >&2; exit 1; }
command -v envsubst >/dev/null || { echo "未找到 envsubst（Debian/Ubuntu: apt-get install gettext-base）" >&2; exit 1; }

read_env_val() {
  [[ -f "$ENV_FILE" ]] || return 0
  grep -E "^$1=" "$ENV_FILE" | tail -1 | cut -d= -f2- || true
}

gen_admin_password() {
  local pw
  while :; do
    pw=$(openssl rand -hex 8)
    [[ "$pw" =~ [A-Za-z] && "$pw" =~ [0-9] ]] && { printf '%s' "$pw"; return; }
  done
}

write_env() {
  local admin_pw tmp old_umask
  admin_pw=$(gen_admin_password)
  tmp="${ENV_FILE}.tmp.$$"
  old_umask=$(umask)
  umask 077
  cat > "$tmp" <<EOF
# ai-knowledge 单机部署环境变量（由 compose-up.sh 生成，含密钥，请勿提交）
MYSQL_ROOT_PASSWORD=${PRESERVE_MYSQL_PW:-$(openssl rand -hex 16)}
MYSQL_DATABASE=${PRESERVE_MYSQL_DB:-bee_admin}
REDIS_PASSWORD=$(openssl rand -hex 16)
JWT_SECRET=$(openssl rand -hex 32)
APP_JWT_SECRET=$(openssl rand -hex 32)
HASHIDS_SALT=$(openssl rand -hex 16)
ENCRYPT_KEY=base64:$(openssl rand -base64 32)
INITIAL_ADMIN_PASSWORD=${admin_pw}
CAPTCHA=true
HTTP_HOST=${PRESERVE_HTTP_HOST:-127.0.0.1}
HTTP_PORT=${PRESERVE_HTTP_PORT:-8081}
APP_VERSION=${PRESERVE_APP_VERSION:-${APP_VERSION:-dev}}

# 宿主机映射端口（仅绑定 127.0.0.1，供本机调试/备份使用）
MYSQL_PORT=${PRESERVE_MYSQL_PORT:-3306}
REDIS_PORT=${PRESERVE_REDIS_PORT:-6379}
QDRANT_HTTP_PORT=${PRESERVE_QDRANT_HTTP_PORT:-6333}
QDRANT_GRPC_PORT=${PRESERVE_QDRANT_GRPC_PORT:-6334}
EOF
  chmod 600 "$tmp"
  mv "$tmp" "$ENV_FILE"
  umask "$old_umask"
}

FIRST_INIT=0
NEED_RENDER=0
# 已存在的旧部署也先收紧目录权限，避免备份/渲染期间被其他宿主机用户遍历。
[[ -d "$CONF_DIR" ]] && chmod 0700 "$CONF_DIR"
PRESERVE_MYSQL_PW=""
PRESERVE_MYSQL_DB=""
if [[ "$FORCE_REINIT" == 1 ]]; then
  ts=$(date +%Y%m%d-%H%M%S)
  if [[ -f "$ENV_FILE" ]]; then
    cp -p "$ENV_FILE" "${ENV_FILE}.bak.${ts}"
    echo "已备份 $ENV_FILE -> ${ENV_FILE}.bak.${ts}"
    # MySQL 只在空数据目录初始化时应用 MYSQL_ROOT_PASSWORD；已有卷必须沿用原密码/库名。
    # 端口与 HTTP 监听也沿用，避免已有部署/本机端口映射突变。
    PRESERVE_MYSQL_PW=$(read_env_val MYSQL_ROOT_PASSWORD)
    PRESERVE_MYSQL_DB=$(read_env_val MYSQL_DATABASE)
    PRESERVE_HTTP_HOST=$(read_env_val HTTP_HOST)
    PRESERVE_HTTP_PORT=$(read_env_val HTTP_PORT)
    PRESERVE_APP_VERSION=$(read_env_val APP_VERSION)
    PRESERVE_MYSQL_PORT=$(read_env_val MYSQL_PORT)
    PRESERVE_REDIS_PORT=$(read_env_val REDIS_PORT)
    PRESERVE_QDRANT_HTTP_PORT=$(read_env_val QDRANT_HTTP_PORT)
    PRESERVE_QDRANT_GRPC_PORT=$(read_env_val QDRANT_GRPC_PORT)
  fi
  if [[ -f "$CONF_FILE" ]]; then
    cp -p "$CONF_FILE" "${CONF_FILE}.bak.${ts}"
    echo "已备份 $CONF_FILE -> ${CONF_FILE}.bak.${ts}"
  fi
  rm -f "$ENV_FILE"
  NEED_RENDER=1
fi

if [[ ! -f "$ENV_FILE" ]]; then
  echo "首次初始化：生成随机密钥写入 deploy/.env"
  write_env
  FIRST_INIT=1
  NEED_RENDER=1
else
  echo "复用现有配置 deploy/.env"
fi

# 载入 .env 并导出给 envsubst / compose
set -a
# shellcheck disable=SC1090
. "./$ENV_FILE"
set +a

: "${MYSQL_DATABASE:=bee_admin}"
: "${CAPTCHA:=true}"
: "${HTTP_HOST:=127.0.0.1}"
: "${HTTP_PORT:=8081}"
: "${APP_VERSION:=dev}"
export MYSQL_DATABASE CAPTCHA HTTP_HOST HTTP_PORT APP_VERSION

if [[ ! -f "$CONF_FILE" || "$NEED_RENDER" == 1 ]]; then
  mkdir -p "$CONF_DIR"
  old_umask=$(umask)
  umask 077
  envsubst '${MYSQL_DATABASE} ${MYSQL_ROOT_PASSWORD} ${REDIS_PASSWORD} ${JWT_SECRET} ${APP_JWT_SECRET} ${HASHIDS_SALT} ${ENCRYPT_KEY} ${INITIAL_ADMIN_PASSWORD} ${CAPTCHA}' \
    < "$TEMPLATE" > "${CONF_FILE}.tmp"
  mv "${CONF_FILE}.tmp" "$CONF_FILE"
  umask "$old_umask"
  # 宿主机仅当前用户可遍历 conf 目录；app.conf 保持 0644 供容器内 uid 10001 读取。
  chmod 0700 "$CONF_DIR"
  chmod 0644 "$CONF_FILE"
  echo "已渲染配置 $CONF_FILE"
else
  chmod 0700 "$CONF_DIR"
  echo "复用现有配置 $CONF_FILE"
fi

die() { echo "配置校验失败: $*" >&2; exit 1; }

for var in MYSQL_ROOT_PASSWORD MYSQL_DATABASE REDIS_PASSWORD JWT_SECRET APP_JWT_SECRET HASHIDS_SALT ENCRYPT_KEY INITIAL_ADMIN_PASSWORD; do
  [[ -n "${!var:-}" ]] || die "$var 为空或未在 deploy/.env 中设置"
done

if grep -Eq 'change-me|test-secret|test-app-secret' "$CONF_FILE"; then
  die "渲染后的 $CONF_FILE 含占位符（change-me / test-secret / test-app-secret），请修改 deploy/.env 或使用 --force-reinit 重新生成"
fi
if grep -Eq '^[[:space:]]*(secret|jwt_secret|encrypt_key|hashids_salt|initial_admin_password)[[:space:]]*=[[:space:]]*$' "$CONF_FILE"; then
  die "$CONF_FILE 存在空的密钥配置项"
fi
[[ ${#JWT_SECRET} -ge 32 ]] || die "JWT_SECRET 长度不足 32 字符"
[[ ${#APP_JWT_SECRET} -ge 32 ]] || die "APP_JWT_SECRET 长度不足 32 字符"
[[ "$JWT_SECRET" != "$APP_JWT_SECRET" ]] || die "JWT_SECRET 与 APP_JWT_SECRET 不能相同"
[[ ${#INITIAL_ADMIN_PASSWORD} -ge 8 ]] || die "INITIAL_ADMIN_PASSWORD 至少 8 位"
classes=0
[[ "$INITIAL_ADMIN_PASSWORD" =~ [A-Za-z] ]] && classes=$((classes + 1)) || true
[[ "$INITIAL_ADMIN_PASSWORD" =~ [0-9] ]] && classes=$((classes + 1)) || true
[[ "$INITIAL_ADMIN_PASSWORD" =~ [^A-Za-z0-9] ]] && classes=$((classes + 1)) || true
[[ "$classes" -ge 2 ]] || die "INITIAL_ADMIN_PASSWORD 需包含字母 / 数字 / 符号中的至少两类"

case "${ENCRYPT_KEY:-}" in
  base64:*)
    enc_bytes=$(printf '%s' "${ENCRYPT_KEY#base64:}" | base64 -d 2>/dev/null | wc -c | tr -d ' ' || true)
    [[ "$enc_bytes" == "32" ]] || die "ENCRYPT_KEY 的 base64 内容解码后必须为 32 字节"
    ;;
  *)
    if [[ ! ( ${#ENCRYPT_KEY} -eq 64 && "$ENCRYPT_KEY" =~ ^[0-9a-fA-F]+$ ) && ${#ENCRYPT_KEY} -ne 32 ]]; then
      die "ENCRYPT_KEY 格式非法：需为 base64:<32 字节>、64 位 hex 或 32 字节字面量"
    fi
    ;;
esac

captcha_lc=$(printf '%s' "${CAPTCHA:-}" | tr '[:upper:]' '[:lower:]')
case "$captcha_lc" in
  true|false|1|0) ;;
  *) die "CAPTCHA 必须是 true / false" ;;
esac

docker compose config >/dev/null || die "docker compose config 校验失败"
docker compose up -d --build
if [[ "$FORCE_REINIT" == 1 ]]; then
  # conf 被重新渲染为新的 inode：强制重建 server 以挂载新配置（Redis 密码等新环境变量由 compose 自动重建）
  docker compose up -d --force-recreate --no-deps server
fi

if [[ "$FIRST_INIT" == 1 ]]; then
  echo "已生成随机初始管理员密码，保存在 deploy/.env 的 INITIAL_ADMIN_PASSWORD（仅首次建库时生效，登录后请立即修改）"
else
  echo "初始管理员密码见 deploy/.env 的 INITIAL_ADMIN_PASSWORD（仅首次建库时生效，登录后请立即修改）"
fi
echo "管理后台: http://${HTTP_HOST}:${HTTP_PORT} （管理员用户名 admin）"
echo "健康检查: curl -fsS http://${HTTP_HOST}:${HTTP_PORT}/api/v1/health"
