#!/usr/bin/env bash
# scripts/install.sh 的离线行为测试：用 mock docker/curl 验证 CLI、仓库内/远程安装、复用与错误路径。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
INSTALLER="$ROOT/scripts/install.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }
assert_contains() { grep -Fq "$2" "$1" || fail "$3 (missing: $2)"; }

# ── 1. CLI 基础 ────────────────────────────────────────────────
bash "$INSTALLER" --help > "$TMP/help.txt"
assert_contains "$TMP/help.txt" "用法:" "--help 应输出用法"
assert_contains "$TMP/help.txt" "v1.3.6" "--help 应显示默认发布标签"
set +e
bash "$INSTALLER" --not-an-option >/dev/null 2>&1
rc=$?
set -e
[[ $rc -eq 2 ]] || fail "未知选项应退出 2，实际 $rc"

# ── 2. 仓库内安装（mock docker / curl） ───────────────────────
MOCK="$TMP/bin"
mkdir -p "$MOCK" "$TMP/repo/scripts" "$TMP/repo/deploy" "$TMP/src/scripts" "$TMP/src/deploy"
cat > "$MOCK/docker" <<'EOF'
#!/bin/sh
if [ "${1:-}" = "info" ]; then exit 0; fi
if [ "${1:-}" = "compose" ] && [ "${2:-}" = "version" ]; then echo "Docker Compose version v2.mock"; exit 0; fi
exit 0
EOF
cat > "$MOCK/curl" <<'EOF'
#!/bin/sh
for a in "$@"; do
  case "$a" in *"/api/v1/health") echo OK; exit 0;; esac
done
exit 0
EOF
chmod +x "$MOCK/docker" "$MOCK/curl"

cp "$INSTALLER" "$TMP/repo/scripts/install.sh"
cat > "$TMP/repo/deploy/compose-up.sh" <<'EOF'
#!/usr/bin/env bash
set -e
cd "$(dirname "$0")"
echo called >> called.log
cat > .env <<'ENV'
HTTP_HOST=127.0.0.1
HTTP_PORT=18081
ENV
EOF
PATH="$MOCK:$PATH" bash "$TMP/repo/scripts/install.sh" > "$TMP/inrepo.txt" 2>&1
assert_contains "$TMP/inrepo.txt" "安装完成" "仓库内安装应输出完成"
assert_contains "$TMP/repo/deploy/called.log" "called" "仓库内安装应调用 compose-up.sh"

# ── 3. 远程（stdin）克隆、复用与错误目录 ─────────────────────
cp "$INSTALLER" "$TMP/src/scripts/install.sh"
cat > "$TMP/src/deploy/compose-up.sh" <<'EOF'
#!/usr/bin/env bash
set -e
cd "$(dirname "$0")"
echo called >> called.log
printf '%s\n' "${APP_VERSION:-}" > app_version.txt
cat > .env <<'ENV'
HTTP_HOST=127.0.0.1
HTTP_PORT=18082
ENV
EOF
(
  cd "$TMP/src"
  git init -q -b main
  git add .
  git -c user.email=test@example.com -c user.name=test commit -qm init
  git tag v1.3.6
)
AIK_REPO_URL="file://$TMP/src" PATH="$MOCK:$PATH" \
  bash -s -- --dir "$TMP/out/ai-knowledge" --branch main < "$INSTALLER" > "$TMP/remote.txt" 2>&1
assert_contains "$TMP/remote.txt" "安装完成" "远程模式应完成安装"
[[ -f "$TMP/out/ai-knowledge/deploy/called.log" ]] || fail "远程模式应克隆并运行 compose-up.sh"
AIK_REPO_URL="file://$TMP/src" PATH="$MOCK:$PATH" \
  bash -s -- --dir "$TMP/out/ai-knowledge" < "$INSTALLER" > "$TMP/reuse.txt" 2>&1
assert_contains "$TMP/reuse.txt" "复用已有仓库" "已存在仓库应复用"

# 默认克隆不可变发布标签，并把 APP_VERSION 传给 compose-up
AIK_REPO_URL="file://$TMP/src" PATH="$MOCK:$PATH" \
  bash -s -- --dir "$TMP/out/default-tag" < "$INSTALLER" > "$TMP/default-tag.txt" 2>&1
assert_contains "$TMP/default-tag.txt" "安装完成" "默认标签模式应完成安装"
assert_contains "$TMP/default-tag.txt" "v1.3.6" "默认应克隆 v1.3.6 标签"
grep -Fxq "v1.3.6" "$TMP/out/default-tag/deploy/app_version.txt" \
  || fail "远程安装应把 APP_VERSION=v1.3.6 传给 compose-up（实际: $(cat "$TMP/out/default-tag/deploy/app_version.txt")）"

mkdir -p "$TMP/baddir"
touch "$TMP/baddir/keep"
set +e
AIK_REPO_URL="file://$TMP/src" PATH="$MOCK:$PATH" \
  bash -s -- --dir "$TMP/baddir" < "$INSTALLER" > /dev/null 2> "$TMP/baddir.err"
rc=$?
set -e
[[ $rc -ne 0 ]] || fail "非空非仓库目录应失败"
assert_contains "$TMP/baddir.err" "已存在且不是" "非仓库目录应给出明确错误"

# ── 4. --no-deps 缺少依赖时明确报错 ───────────────────────────
ONLYDIR="$(dirname "$(command -v dirname)")/dirname"
mkdir -p "$TMP/minbin"
ln -s "$ONLYDIR" "$TMP/minbin/dirname"
set +e
PATH="$TMP/minbin" /bin/bash "$TMP/repo/scripts/install.sh" --no-deps > /dev/null 2> "$TMP/nodeps.err"
rc=$?
set -e
[[ $rc -eq 1 ]] || fail "--no-deps 缺依赖应退出 1，实际 $rc"
assert_contains "$TMP/nodeps.err" "缺少依赖" "--no-deps 应报告缺少依赖"

# ── 5. Docker 安装脚本 SHA256 不匹配时拒绝执行 ─────────────────
HB="$TMP/hashbin"
mkdir -p "$HB"
for c in dirname uname mktemp sha256sum cut tr rm openssl envsubst; do
  p="$(type -P "$c")" || fail "测试环境缺少命令 $c"
  ln -s "$p" "$HB/$c"
done
cp "$MOCK/curl" "$HB/curl"
printf '#!/bin/sh\nexit 0\n' > "$HB/sudo"
chmod +x "$HB/curl" "$HB/sudo"
set +e
AIK_DOCKER_INSTALL_SHA256=deadbeef PATH="$HB" /bin/bash "$TMP/repo/scripts/install.sh" \
  > /dev/null 2> "$TMP/hash.err"
rc=$?
set -e
[[ $rc -eq 1 ]] || fail "Docker 安装脚本哈希不匹配应退出 1，实际 $rc"
assert_contains "$TMP/hash.err" "SHA256 校验失败" "哈希不匹配应明确报错"

# 5b. 默认 https://get.docker.com 也强制使用固定哈希校验
set +e
env -u AIK_DOCKER_INSTALL_SHA256 -u AIK_DOCKER_INSTALL_URL PATH="$HB" /bin/bash "$TMP/repo/scripts/install.sh" \
  > /dev/null 2> "$TMP/hash-default.err"
rc=$?
set -e
[[ $rc -eq 1 ]] || fail "默认 Docker 安装脚本哈希不匹配应退出 1，实际 $rc"
assert_contains "$TMP/hash-default.err" "SHA256 校验失败" "默认哈希不匹配应明确报错"

# 5c. 自定义 AIK_DOCKER_INSTALL_URL 未提供哈希时拒绝执行
set +e
env -u AIK_DOCKER_INSTALL_SHA256 AIK_DOCKER_INSTALL_URL="https://example.invalid/docker-install.sh" PATH="$HB" \
  /bin/bash "$TMP/repo/scripts/install.sh" > /dev/null 2> "$TMP/hash-missing.err"
rc=$?
set -e
[[ $rc -eq 1 ]] || fail "自定义 URL 缺少哈希应退出 1，实际 $rc"
assert_contains "$TMP/hash-missing.err" "AIK_DOCKER_INSTALL_SHA256" "缺少哈希应明确报错"

echo "install.sh mock tests: all passed"
