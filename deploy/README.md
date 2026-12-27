# 单机部署与本地开发基础设施

`deploy/` 下提供两套用法：

- **一键安装（仓库根目录）**：`./scripts/install.sh` 自动检查依赖（Linux 缺包自动安装，Docker 走官方脚本）、获取仓库并调用 `deploy/compose-up.sh`，最后等待健康检查；也支持 `curl -fsSL https://raw.githubusercontent.com/erikwang2013/ai-knowledge/main/scripts/install.sh | bash`。
- **单机全栈部署**：`./compose-up.sh` 一条命令生成配置、构建镜像并启动 MySQL / Redis / Qdrant / server / web（nginx）；`ai_worker` 随镜像交付，当前需手动启动（见 [Worker 说明](#worker-说明)）。
- **本地开发基础设施**：只启动 MySQL / Redis / Qdrant 三个容器，配合本机 `cargo run` / `pnpm dev` 开发。

## 服务总览

| 服务 | 镜像 | 容器内端口 | 默认宿主机绑定 | 数据卷 |
|---|---|---|---|---|
| mysql | `mysql:8.4` | 3306 | `127.0.0.1:${MYSQL_PORT:-3306}` | `mysql-data`（`/var/lib/mysql`） |
| redis | `redis:7-alpine` | 6379 | `127.0.0.1:${REDIS_PORT:-6379}` | `redis-data`（`/data`，开启 AOF） |
| qdrant | `qdrant/qdrant:v1.12.4` | 6333 / 6334 | `127.0.0.1:${QDRANT_HTTP_PORT:-6333}` / `127.0.0.1:${QDRANT_GRPC_PORT:-6334}` | `qdrant-data`（`/qdrant/storage`） |
| server | 本地构建 `ai-knowledge-server:${APP_VERSION:-dev}` | 8080 | 不发布宿主机端口 | `uploads-data`（`/app/uploads`）、`backups-data`（`/app/backups`） |
| web | 本地构建 `ai-knowledge-web:latest`（nginx + 管理后台静态资源） | 80 | `${HTTP_HOST:-127.0.0.1}:${HTTP_PORT:-8081}` | — |

MySQL 默认字符集 `utf8mb4`、排序规则 `utf8mb4_0900_ai_ci`，首次初始化自动建库 `${MYSQL_DATABASE}`（单机全栈默认 `bee_admin`）。Redis 开启 `appendonly yes` 与 `maxmemory-policy noeviction`，**必须带密码**（`--requirepass ${REDIS_PASSWORD}`）。所有服务同属 `ak-net` 网络。所有服务启用 `json-file` 日志轮转（`max-size: 100m` / `max-file: 5`）；web（nginx）访问日志使用脱敏格式，不记录 query string，并隐藏 `/share/*`、`/verify`、`/reset`、`/join`、`/api/public/shares/*` 中的 token 段。

`ai_worker`（知识入库流水线）随 `server` 镜像构建在 `/app/ai_worker`，当前不在 compose 常驻服务中（`worker` 服务计划 M4-3 接入），需要入库时手动启动，见 [Worker 说明](#worker-说明)。

---

## 单机全栈部署

### 一键安装（推荐）

在仓库根目录执行：

```bash
./scripts/install.sh
# 或: curl -fsSL https://raw.githubusercontent.com/erikwang2013/ai-knowledge/main/scripts/install.sh | bash
```

脚本检查并准备 Docker / Compose v2 / `openssl` / `envsubst` 等依赖，再调用 `deploy/compose-up.sh`，最后轮询 `/api/v1/health`；选项见 `./scripts/install.sh --help`（`--dir`、`--branch`、`--no-deps`）。

### 前置条件

- Linux（或 macOS）单机，已安装 Docker 24+ 与 Docker Compose v2 插件（`docker compose version` 可用）
- 宿主机有 `openssl` 与 `envsubst`（Debian/Ubuntu：`sudo apt-get install -y gettext-base`）
- 首次构建镜像需要访问 crates.io、npm registry 与 Docker 镜像仓库；Rust release 构建耗时数分钟
- 建议 ≥ 2 核 CPU、4 GB 内存，预留 ≥ 5 GB 磁盘给镜像与数据卷

### 一键启动（compose-up.sh）

```bash
cd deploy
./compose-up.sh
```

脚本流程：

1. `deploy/.env` 不存在时用 `openssl` 生成随机密钥（`.env` 权限 `600`）；已存在则直接复用，不会覆盖。
2. 用 `deploy/app.conf.template` 渲染 `deploy/conf/app.conf`（目录权限收紧为 `0700`，已存在则复用）。
3. 校验渲染结果：拒绝 `change-me` / `test-secret` / `test-app-secret` 占位符与空密钥，要求 `JWT_SECRET`、`APP_JWT_SECRET` 均 ≥ 32 字符且互不相同。
4. `docker compose config` 校验后执行 `docker compose up -d --build` 构建并启动全部服务。

其他选项：

```bash
./compose-up.sh --help          # 查看用法
./compose-up.sh --force-reinit  # 备份现有 .env 与 conf/app.conf（.bak.<时间戳>）后重新生成（保留 MySQL 密码/库名与端口映射，轮换其它密钥并重建 server）
./compose-up.sh --reset         # 删除容器与全部数据卷（需输入 RESET 确认；保留 .env 与 conf）
./compose-up.sh --reset --yes   # 跳过确认
```

生成的文件（均不提交，已在 `.gitignore` 中忽略）：

- `deploy/.env`：随机密钥与部署变量，权限 `600`
- `deploy/conf/app.conf`：由模板渲染的服务端配置，文件权限 `0644`（容器以 uid 10001 运行，需能读取宿主机 bind-mount 的配置文件）；`deploy/conf/` 目录权限 `0700`，防止宿主机其他用户遍历读取其中的密钥

> 切换 `ENCRYPT_KEY` 会导致库中已加密的 email / phone 无法解密；切换 `JWT_SECRET` / `APP_JWT_SECRET` 会使已签发 token 失效；切换 `HASHIDS_SALT` 会使已发出的对外短 id 全部变化。`--force-reinit` 会重新生成所有这些密钥，已有数据请先备份。

### 环境变量（deploy/.env）

| 变量 | 默认/示例 | 说明 |
|---|---|---|
| `MYSQL_ROOT_PASSWORD` | 随机 hex（脚本生成） | MySQL root 密码（必填） |
| `MYSQL_DATABASE` | `bee_admin` | 首次初始化自动创建的库名 |
| `REDIS_PASSWORD` | 随机 hex（脚本生成） | Redis 密码（必填，`requirepass`） |
| `JWT_SECRET` | 随机 64 hex（脚本生成） | 管理后台 JWT 密钥，≥ 32 字符 |
| `APP_JWT_SECRET` | 随机 64 hex（脚本生成） | 平台用户 JWT 密钥，≥ 32 字符且不能与 `JWT_SECRET` 相同 |
| `HASHIDS_SALT` | 随机 hex（脚本生成） | 对外短 id 盐 |
| `ENCRYPT_KEY` | `base64:<32 字节随机>` | email / phone 落库加密密钥，格式 `base64:...` |
| `INITIAL_ADMIN_PASSWORD` | 随机 16 位字母数字 | 内置超管 `admin` 的初始密码，仅首次建库时生效 |
| `CAPTCHA` | `true` | 管理后台与平台登录图形验证码开关 |
| `HTTP_HOST` | `127.0.0.1` | Web 入口监听地址；局域网/公网访问改为 `0.0.0.0` 并配 HTTPS 反代 |
| `HTTP_PORT` | `8081` | Web 入口宿主机端口 |
| `APP_VERSION` | `dev` | 版本号：`/api/v1/version` 返回值与镜像 tag |
| `MYSQL_PORT` | `3306` | MySQL 宿主机映射端口（仅 127.0.0.1） |
| `REDIS_PORT` | `6379` | Redis 宿主机映射端口（仅 127.0.0.1） |
| `QDRANT_HTTP_PORT` | `6333` | Qdrant HTTP 宿主机映射端口（仅 127.0.0.1） |
| `QDRANT_GRPC_PORT` | `6334` | Qdrant gRPC 宿主机映射端口（仅 127.0.0.1） |

### 端口与访问

仅 `web` 发布宿主机端口，默认绑定 `127.0.0.1:8081`；`server` 只在 `ak-net` 内网提供 8080，基础设施端口默认也仅绑定 `127.0.0.1`。需要局域网或公网访问时，把 `HTTP_HOST` 改为 `0.0.0.0`（或指定网卡 IP）并在前面加 HTTPS 反向代理（TLS 终止、限制来源）。

### 快速检查

```bash
cd deploy
docker compose ps                       # mysql/redis/qdrant/server 均 healthy，web running
curl -fsS http://127.0.0.1:8081/ | head # 管理后台 index.html
curl -fsS http://127.0.0.1:8081/api/v1/health   # OK
curl -fsS http://127.0.0.1:8081/api/v1/version  # {"version":"dev"}
curl -fsS http://127.0.0.1:8081/api/v1/app/captcha/new
```

### 管理员登录与平台 API

- 浏览器打开 `http://127.0.0.1:8081`，管理员用户名 `admin`，初始密码为 `deploy/.env` 中的 `INITIAL_ADMIN_PASSWORD`（仅在首次建库时写入，之后修改环境变量无效；**登录后请立即修改密码**）。
- 登录接口：`POST /api/v1/auth/login`，body `{"username":"admin","password":"...","captcha_key":"...","captcha_answer":{...}}`；`CAPTCHA=true` 时需先调 `GET /api/v1/captcha/new`。仅自动化冒烟时可在本地临时设 `CAPTCHA=false`。
- 平台用户 API（供 Flutter 客户端使用）：注册 `POST /api/v1/app/auth/register`（body `{"username":"...","password":"..."}`，`CAPTCHA=true` 时附带 `captcha_id` / `captcha`），返回 token；随后 `GET /api/v1/app/me` 带 `Authorization: Bearer <token>`。`CAPTCHA=false` 时 `GET /api/v1/app/captcha/new` 返回 `{"code":0,"data":{"enabled":false}}`。
- Flutter 客户端：登录 / 注册页「API 域名设置」可运行时配置并持久化 API 接口域名（服务器地址，默认取编译期 `API_BASE_URL`）；对外部署请在 HTTPS 反向代理后使用（Android 发布构建禁止明文 HTTP，iOS 仅放行 ATS 本地网络）。

### 日志与状态

```bash
cd deploy
docker compose ps
docker compose logs -f --tail=100 server
docker compose logs -f --tail=100 web
```

### 修改配置

- 修改服务端配置（如 `[auth] captcha`、`[app_auth] captcha`、`[db] max_connections`、`[queue]`、`[rag]` 等）：编辑 `deploy/conf/app.conf` 后执行 `docker compose restart server`；worker 也读取同一份配置，修改 `[queue]` / `[rag]` / 数据库 / Redis / Qdrant 配置后需重启手动运行的 worker 进程。`.env` 里的 `CAPTCHA` / `MYSQL_DATABASE` 仅在首次渲染 `conf/app.conf` 时写入，之后改 `.env` 不会自动重渲染配置。可配置项与说明见 `admin/conf/app.conf.example`。
- 修改 `.env` 中的端口 / `HTTP_HOST` / `HTTP_PORT` / `APP_VERSION`：直接编辑 `deploy/.env` 后执行 `docker compose up -d`（compose 会按新变量重建受影响的容器）。
- 需要整组轮换服务端密钥（`JWT_SECRET`、`APP_JWT_SECRET`、`HASHIDS_SALT`、`ENCRYPT_KEY`、`REDIS_PASSWORD` 等）并重渲染 `conf/app.conf`：用 `./compose-up.sh --force-reinit`。它会备份旧文件为 `.bak.<时间戳>`（`.env.bak.*` 已忽略不入库），保留 `MYSQL_ROOT_PASSWORD` / `MYSQL_DATABASE` 与端口映射以兼容已有数据卷（MySQL 只在空数据目录初始化时应用 root 密码），并重建 `server` 容器读取新配置。同时注意：换 `ENCRYPT_KEY` 会使库中已加密的 email / phone 无法解密；换 `JWT_SECRET` / `APP_JWT_SECRET` 会使已签发 token 失效；换 `HASHIDS_SALT` 会使已发出的对外短 id 全部变化。
- 单机部署里 `app.conf` 的 `[app] http_addr` 固定 `0.0.0.0:8080`（compose 还会用 `BEE_ADMIN_HTTP_ADDR` 覆盖），不要改成 `127.0.0.1`，否则 web 容器连不上。

### 升级

```bash
git pull
cd deploy
./compose-up.sh      # 复用现有 .env / conf，重新构建镜像并原地更新容器
```

发布版本时可在 `.env` 设置 `APP_VERSION=vX.Y.Z` 让镜像 tag 与 `/api/v1/version` 对应。

### 备份

数据卷（compose 项目名 `ai-knowledge`，实际卷名 `ai-knowledge_<卷名>`，以 `docker volume ls` 为准）：

| 卷 | 内容 | 是否必须备份 |
|---|---|---|
| `mysql-data` | MySQL 业务与分块真源（已开启 ROW binlog，保留 7 天） | 必须（每日全量 + binlog） |
| `uploads-data` | 上传原件、解析产物、附件、头像 | 必须 |
| `backups-data` | server 内置备份任务的输出目录 `/app/backups` | 建议复制到异地/独立磁盘 |
| `backups-mirror-data` | mirror_dir 镜像副本目录 `/app/backups-mirror`（默认已启用；生产改为绑定到独立磁盘/异地存储） | 建议异地保存 |
| `qdrant-data` | Qdrant 向量数据 | 可选（可由 MySQL 分块 + 模型重新嵌入重建，或做快照缩短恢复时间） |
| `redis-data` | Redis AOF（队列 / 缓存 / 限流） | 不必须（Redis 不是持久真源；恢复后补偿入队） |

**内置定时备份（每天，管理后台「定时任务」可见/可手动触发）**：

| 任务 code | 内容 | 产物 |
|---|---|---|
| `db_backup` | `mysqldump --single-transaction`（不锁表） | `backup_YYYYmmdd_HHMMSS.sql` + `.sha256`（0600） |
| `uploads_backup` | `tar --create --gzip` 打包 `upload_dir`，排除 `backups/`、`exports/`、`*.part` | `uploads_YYYYmmdd_HHMMSS.tar.gz` + `.sha256` |
| `backup_verify` | 校验最新数据库/上传备份存在、非空、sha256 正确、年龄未超上限，且镜像副本一致 | 失败写 `erik_job_log` 并触发 Webhook `backup.failed` 事件 |

配置在 `deploy/conf/app.conf` 的 `[backup]`（模板已写好默认值）：

```ini
[backup]
dir = /app/backups            # 默认命名卷 backups-data；可改绑到独立磁盘
mirror_dir =                  # 第二份镜像目录（强烈建议指向另一块磁盘/网络存储/同步目录）
keep = 7                      # 保留份数（.sql / .tar.gz 与 .sha256 一起清理）
uploads = true                # 是否打包上传目录
verify = true                 # 是否启用每日校验
verify_max_age_hours = 30     # 最新备份超过该年龄视为异常
```

**配置异地镜像（推荐）**：compose 已默认挂载独立卷 `backups-mirror-data` 到 `/app/backups-mirror` 并配置 `mirror_dir = /app/backups-mirror`；生产请把该卷替换为宿主机另一块磁盘/网络存储绑定挂载，例如在 `deploy/docker-compose.yml` 的 `server.volumes` 把 `backups-mirror-data:/app/backups-mirror` 改为 `- /mnt/offsite/ai-knowledge:/app/backups-mirror`，然后 `docker compose up -d server`。每次备份成功后会自动复制并校验副本、按 `keep` 清理旧镜像。

**失败告警**：管理后台「通知设置」开启 Webhook 后，`db_backup` / `uploads_backup` / `backup_verify` 失败会发送 `backup.failed` 事件（`data: {job, error}`）；也可在「定时任务 → 执行记录」查看失败原因。

**配置与密钥单独备份**（`deploy/.env`、`deploy/conf/app.conf` 含 `ENCRYPT_KEY` / JWT 密钥 / 数据库密码；丢失 `ENCRYPT_KEY` 会导致已加密的模型 API Key、邮箱、手机号无法解密）：

```bash
cd deploy
umask 077
tar -czf /mnt/offsite/ai-knowledge-config-$(date +%F).tar.gz .env conf/app.conf
```

**时间点恢复（PITR）**：compose 的 MySQL 已开启 `--log-bin=mysql-bin --binlog-format=ROW --binlog_expire_logs_seconds=604800`（7 天）。每日全量 dump 之外，定期把 `/var/lib/mysql/mysql-bin.*` 复制到异地；恢复时先导入全量 dump，再用 `mysqlbinlog --start-datetime='...' /var/lib/mysql/mysql-bin.0000xx | mysql ...` 回放到故障前。

**恢复步骤**（先停写入）：

1. 停止 server / web（`docker compose stop server web`），并停掉手动运行的 `ai_worker`；
2. 确认 `deploy/.env` 与 `deploy/conf/app.conf` 的 `ENCRYPT_KEY`、`HASHIDS_SALT`、JWT 密钥与原环境一致；
3. 恢复 MySQL：`docker compose exec -T mysql mysql -uroot -p"$MYSQL_ROOT_PASSWORD" "$MYSQL_DATABASE" < backup_xxx.sql`（需要 PITR 时再回放 binlog）；
4. 恢复上传目录：把 `uploads_xxx.tar.gz` 解压到 `uploads-data` 卷（`-C /app/uploads`）；
5. 处理 Qdrant：有快照则恢复；没有则由知识库重建索引（或重新入库）重建 `emb_{model_id}` collection；
6. 处理 Redis：Redis 是缓存/队列，可重启/清空；启动 server 后 `kb_requeue_stuck` 会补偿 queued 任务，检查 `erik_kb_job`；
7. 启动 server + worker，验证知识库、分块、检索测试、文档下载与模型连通性。

> 完整演练清单、保留策略、表增长监控与分库分表路线见 [docs/operations.md](../docs/operations.md)。

### 重置

```bash
cd deploy
./compose-up.sh --reset      # 输入 RESET 确认；等价于 docker compose down -v
```

删除全部容器与数据卷（清空 MySQL / Redis / Qdrant / 上传文件），**保留** `.env` 与 `conf/app.conf`；再次 `./compose-up.sh` 会用同一配置重新初始化数据库并重新 seed 管理员。

### Worker 说明

`ai_worker`（解析 → 分块 → 嵌入 → Qdrant 入库流水线）已在 M2 实现，并随服务端镜像构建在 `/app/ai_worker`。当前单机 compose 尚未把它作为常驻服务启动（`worker` 服务计划在 M4-3 接入）；需要入库时在 `deploy/` 下另开终端运行：

```bash
docker compose run --rm -e AK_SNOWFLAKE_WORKER=2 --entrypoint /app/ai_worker server
```

- 它读取与 server 相同的 `conf/app.conf`（默认 `AK_CONF=conf/app.conf`，容器工作目录 `/app`，即挂载的 `/app/conf/app.conf`）和同一个 `uploads-data` 卷。
- 未运行 worker 时，提交的文档停留在 `pending`（待处理），不会变为 `ready`；停止终端（Ctrl-C）或容器退出后 worker 停止，需要持续入库请自行用 tmux / systemd 托管。
- 多进程部署时 `[app] snowflake_worker` / `snowflake_dc` 必须与 server 及其他副本不同（雪花 ID 不能重复）；上面的默认命令用 `AK_SNOWFLAKE_WORKER=2` 覆盖节点号，也可用 `AK_SNOWFLAKE_DC` 或 `AK_CONF=/path/to/worker.conf` 指定独立配置。
- 入库需要 `erik_llm_provider` / `erik_llm_model` 表中有启用且维度明确的 embedding 模型（模型管理 API 与后台页面随 M3 提供，当前 M2 直接写表预置）。

### 安全说明

- 首次登录后立即修改 `admin` 密码；`INITIAL_ADMIN_PASSWORD` 只在首次建库时生效。
- `deploy/.env` 与 `deploy/conf/app.conf` 含全部密钥，不要提交、不要随镜像分发；`.env` 权限保持 `600`，`deploy/conf/` 目录权限保持 `0700`。
- 生产环境保持 `CAPTCHA=true`；`CAPTCHA=false` 仅用于本地冒烟测试。
- 默认仅监听 `127.0.0.1`；对外提供服务时设置 `HTTP_HOST=0.0.0.0` 并置于 HTTPS 反向代理之后，不要直接暴露 8081。
- 基础设施端口（MySQL / Redis / Qdrant）只绑定 `127.0.0.1`；Redis 已强制密码认证。

### 常见问题

- **端口冲突**：`Error ... bind: address already in use`。在 `deploy/.env` 修改 `HTTP_PORT`（或 `MYSQL_PORT` / `REDIS_PORT` / `QDRANT_HTTP_PORT` / `QDRANT_GRPC_PORT`）后重跑 `./compose-up.sh`。
- **占位符被拒绝**：`配置校验失败: 渲染后的 conf/app.conf 含占位符`。`deploy/.env` 里仍是 `change-me` 等示例值；改成真实随机值，或 `./compose-up.sh --force-reinit` 重新生成。
- **server 反复重启 / 读不到配置**：容器以 uid 10001 运行，`deploy/conf/app.conf` 需对其可读（脚本默认 `0644`），同时 `deploy/conf/` 目录保持 `0700`（脚本自动设置）。检查 `chmod 0700 deploy/conf && chmod 0644 deploy/conf/app.conf` 与 `docker compose logs server`；同时确认 `.env` 中 `MYSQL_ROOT_PASSWORD`、`REDIS_PASSWORD` 等未改在 conf 之外。
- **看到“复用现有配置”但配置未变**：脚本默认不覆盖已有 `.env` / `conf/app.conf`；要重新生成用 `--force-reinit`（会轮换密钥，记得备份）。
- **构建时拉依赖失败**：确认宿主机能访问 crates.io / npm registry / Docker 镜像仓库，或按需配置镜像源后重试。
- **提交的文档一直停在 pending**：确认 `ai_worker` 正在运行（Worker 说明）、`conf/app.conf` 中 `[queue]` / `[rag]` / Redis / Qdrant 配置正确、`erik_llm_provider` / `erik_llm_model` 中有启用的 embedding 模型；查看 worker 日志与 `erik_kb_job` 表状态。

---

## 本地开发基础设施

只启动 MySQL / Redis / Qdrant（不构建镜像），供本机 `cargo run`、集成测试与前端开发使用。

### 启动

```bash
cd deploy
cp .env.example .env    # 修改 MYSQL_ROOT_PASSWORD 与 REDIS_PASSWORD；端口冲突时修改下方 PORT 变量
docker compose config >/dev/null && echo config-ok
docker compose up -d mysql redis qdrant
docker compose ps        # 等待三个服务均为 healthy
```

> Redis 现在强制密码认证：`.env` 必须提供非空 `REDIS_PASSWORD`（占位符仅本地开发可用，单机部署脚本会拒绝）。连接串使用 `redis://:<REDIS_PASSWORD>@127.0.0.1:${REDIS_PORT:-6379}/0`。

验证：

```bash
docker compose exec -T redis sh -c 'redis-cli --no-auth-warning -a "$REDIS_PASSWORD" ping'
curl -sf http://127.0.0.1:6333/collections
```

默认宿主机端口为 3306 / 6379 / 6333 / 6334，均仅绑定 `127.0.0.1`（不对外网/局域网暴露）。若本机端口已被其他服务占用，在 `deploy/.env` 中改为其他端口（例如 `MYSQL_PORT=13306`、`REDIS_PORT=16379`、`QDRANT_HTTP_PORT=16333`、`QDRANT_GRPC_PORT=16334`），后续探测与连接串使用修改后的端口。本地开发常用 `MYSQL_DATABASE=bee_admin_test`。

### 停止与重置

```bash
cd deploy
docker compose down      # 停止并删除容器，保留数据卷
docker compose down -v   # 停止并删除容器与数据卷（清空 MySQL / Redis / Qdrant 数据）
```

`deploy/.env` 仅本地使用，已在 `.gitignore` 中忽略，不要提交。`deploy/conf/` 同样忽略。
