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

if [[ "$RESET" == 1 ]]; then
  if [[ "$ASSUME_YES" != 1 ]]; then
    read -r -p "将删除所有容器与数据卷（MySQL / Redis / Qdrant / 上传文件），输入 RESET 确认: " answer
    [[ "$answer" == "RESET" ]] || { echo "已取消"; exit 1; }
  fi
  docker compose down -v
  exit 0
fi

command -v openssl >/dev/null || { echo "未找到 openssl，无法生成随机密钥" >&2; exit 1; }
command -v envsubst >/dev/null || { echo "未找到 envsubst（Debian/Ubuntu: apt-get install gettext-base）" >&2; exit 1; }

gen_admin_password() {
  local pw
  while :; do
    pw=$(openssl rand -hex 8)
    [[ "$pw" =~ [A-Za-z] && "$pw" =~ [0-9] ]] && { printf '%s' "$pw"; return; }
  done
}

write_env() {
  local admin_pw
  admin_pw=$(gen_admin_password)
  cat > "$ENV_FILE" <<EOF
# ai-knowledge 单机部署环境变量（由 compose-up.sh 生成，含密钥，请勿提交）
MYSQL_ROOT_PASSWORD=$(openssl rand -hex 16)
MYSQL_DATABASE=bee_admin
REDIS_PASSWORD=$(openssl rand -hex 16)
JWT_SECRET=$(openssl rand -hex 32)
APP_JWT_SECRET=$(openssl rand -hex 32)
HASHIDS_SALT=$(openssl rand -hex 16)
ENCRYPT_KEY=base64:$(openssl rand -base64 32)
INITIAL_ADMIN_PASSWORD=${admin_pw}
CAPTCHA=true
HTTP_HOST=127.0.0.1
HTTP_PORT=8081
APP_VERSION=${APP_VERSION:-dev}

# 宿主机映射端口（仅绑定 127.0.0.1，供本机调试/备份使用）
MYSQL_PORT=3306
REDIS_PORT=6379
QDRANT_HTTP_PORT=6333
QDRANT_GRPC_PORT=6334
EOF
  chmod 600 "$ENV_FILE"
}

FIRST_INIT=0
NEED_RENDER=0
if [[ "$FORCE_REINIT" == 1 ]]; then
  ts=$(date +%Y%m%d-%H%M%S)
  if [[ -f "$ENV_FILE" ]]; then
    cp -p "$ENV_FILE" "${ENV_FILE}.bak.${ts}"
    echo "已备份 $ENV_FILE -> ${ENV_FILE}.bak.${ts}"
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
  envsubst '${MYSQL_DATABASE} ${MYSQL_ROOT_PASSWORD} ${REDIS_PASSWORD} ${JWT_SECRET} ${APP_JWT_SECRET} ${HASHIDS_SALT} ${ENCRYPT_KEY} ${INITIAL_ADMIN_PASSWORD} ${CAPTCHA}' \
    < "$TEMPLATE" > "${CONF_FILE}.tmp"
  mv "${CONF_FILE}.tmp" "$CONF_FILE"
  # shortcut: host bind-mount needs world-readable 0644 (container uid 10001 must read it); M4-3 will move to secret/ownership tightening
  chmod 0644 "$CONF_FILE"
  echo "已渲染配置 $CONF_FILE"
else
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

docker compose config >/dev/null || die "docker compose config 校验失败"
docker compose up -d --build

if [[ "$FIRST_INIT" == 1 ]]; then
  echo "已生成随机初始管理员密码，保存在 deploy/.env 的 INITIAL_ADMIN_PASSWORD（仅首次建库时生效，登录后请立即修改）"
else
  echo "初始管理员密码见 deploy/.env 的 INITIAL_ADMIN_PASSWORD（仅首次建库时生效，登录后请立即修改）"
fi
echo "管理后台: http://${HTTP_HOST}:${HTTP_PORT} （管理员用户名 admin）"
echo "健康检查: curl -fsS http://${HTTP_HOST}:${HTTP_PORT}/api/v1/health"
