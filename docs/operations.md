# 运维：备份、恢复与数据增长治理

> 适用版本：v1.3.6+ · 配套：[部署说明](../deploy/README.md) · [技术架构](technical-architecture.md)

## 1. 数据丢失防护与恢复

### 1.1 先分清哪些是“真源”

| 数据 | 位置 | 丢失影响 | 处理 |
|---|---|---|---|
| 账号 / 组织 / 知识库 / 文档元数据 / 分块正文 / 任务 / 模型配置 / 用量 | MySQL | 业务不可用 | **必须备份** |
| 上传原件 / 解析产物 / 附件 / 头像 | `uploads`（对象存储本地目录） | 原文丢失、附件/头像不可下载、解析缓存失效 | **必须备份** |
| `deploy/.env`、`conf/app.conf`、`conf/redis.conf`（尤其 `ENCRYPT_KEY` / `HASHIDS_SALT` / JWT 密钥与数据库 / Redis 密码） | 部署配置 | 加密字段（模型 API Key、邮箱、手机号）解不开、对外短 ID 全变 | **单独加密备份** |
| Qdrant 向量 | Qdrant `emb_{model_id}` collection | 检索不可用 | 可重建；RTO 敏感时做快照 |
| Redis 队列 / 缓存 / 限流 | Redis | 队列中任务丢失（`erik_kb_job` 仍在 MySQL） | 非真源；靠 `kb_requeue_stuck` 补偿 |

### 1.2 项目内置的备份能力

server 内置三个定时任务（管理后台「定时任务」可见、可手动触发）：

- 调度互斥：server 实例调度与手动触发通过 Redis 分布式互斥锁按任务 code 跨实例互斥（多 server 部署不重复执行；Redis 不可用时退回进程内互斥）；执行记录落 `erik_job_log`；
- `db_backup`：`mysqldump --single-transaction --no-tablespaces` → `backup_<时间>.sql` + `.sha256`（0600，先写 `.part` 再改名，空 dump 视为失败）；
- `uploads_backup`：`tar --create --gzip` 打包 `upload_dir`（排除 `backups/`、`exports/`、`*.part`）→ `uploads_<时间>.tar.gz` + `.sha256`；
- `backup_verify`：校验最新数据库 / 上传备份存在、非空、sha256 一致、年龄未超过 `[backup] verify_max_age_hours`（默认 30 小时），配置镜像时同时校验镜像副本；失败写 `erik_job_log` 并发 Webhook `backup.failed`（需在「通知设置」配置 Webhook）；Webhook 出站有意允许回环 / 私网目标（便于自托管或内网接收方），仅拦截链路本地 / 未指定地址（169.254.0.0/16、fe80::/10、0.0.0.0、::）；DNS 解析结果任一命中封禁即拒绝整个目标，全部放行时把连接固定到已校验 IP，并禁用重定向与环境变量代理，防 DNS 重绑定；网页 URL 抓取仍默认仅允许公网地址（测试可配 `[rag] allow_loopback_fetch` 放行回环）。

配置项（`admin/conf/app.conf.example` / `deploy/app.conf.template`）：

```ini
[backup]
dir = /app/backups            # 留空 = {upload_dir}/backups；compose 默认独立卷 backups-data
mirror_dir = /app/backups-mirror  # 第二份镜像（compose 默认 backups-mirror-data；生产改绑定到独立磁盘/异地存储）
keep = 7                      # 保留份数；0/负数拒绝启动
uploads = true                # 是否备份上传目录
verify = true                 # 是否启用备份校验任务
verify_max_age_hours = 30     # 备份最大允许年龄（小时）
```

### 1.3 建议的生产备份策略（3-2-1）

> 默认 compose 已把备份目录与镜像目录拆成两个独立卷；把镜像卷绑定到另一块磁盘/异地存储后即可满足同机双副本 + 异地一份。

1. **MySQL**：每日全量 dump + 保留 binlog（compose 已启用 `--log-bin=mysql-bin --binlog-format=ROW --binlog_expire_logs_seconds=604800`），支持 PITR；数据量大时改为 `xtrabackup` / 云数据库快照缩短锁与恢复时间；
2. **uploads**：每日 tar.gz 归档；数据量大时可改用 `rsync`/`rclone` 增量同步到对象存储（开启版本控制或对象锁）；
3. **配置与密钥**：`.env`、`app.conf` 与 `redis.conf` 单独打包并加密（如 `tar -czf - .env conf/app.conf conf/redis.conf | openssl enc -aes-256-cbc -pbkdf2 -salt -out config-enc.bin`），**不要**与数据库备份放在同一处；`compose-up.sh` 将 `deploy/conf` 目录设为 0700（`app.conf` 与 `redis.conf` 保持 0644 供容器读取），其他宿主机用户无法进入目录读取密钥；`ENCRYPT_KEY` 丢了等于模型 API Key / 邮箱 / 手机号密文全部失效；
4. **异地副本**：把 `mirror_dir` 指向另一块磁盘或网络存储；进一步用 `rclone`/对象存储版本化防止误删与勒索；
5. **监控**：`backup_verify` 失败会发 `backup.failed` Webhook；Prometheus 抓 `/metrics` 的 `db_table_size_bytes`、`db_table_rows_est` 观察增长；
6. **恢复演练**：每季度至少一次在独立环境按第 1.4 节恢复并做检索测试。

### 1.4 恢复流程（先停写入）

1. 停 server / web 与手动运行的 `ai_worker`；
2. 确认配置与密钥（`ENCRYPT_KEY`、`HASHIDS_SALT`、JWT 密钥）与原环境一致；
3. 导入 MySQL 全量 dump；需要 PITR 时再回放 binlog：
   ```bash
   docker compose exec -T mysql mysql -uroot -p"$MYSQL_ROOT_PASSWORD" "$MYSQL_DATABASE" < backup_xxx.sql
   docker compose exec mysql sh -c "mysqlbinlog --start-datetime='2026-12-26 12:00:00' /var/lib/mysql/mysql-bin.0000xx | mysql -uroot -p\"\$MYSQL_ROOT_PASSWORD\" \"\$MYSQL_DATABASE\""
   ```
4. 恢复上传目录：把 tar.gz 解压到 `uploads-data` 卷（`/app/uploads`）；
5. Qdrant：有快照则恢复，否则从知识库重建索引（`POST /api/v1/app/kbs/{kb_id}/reindex` / 重新入库）重建 `emb_{model_id}`；
6. Redis 可清空重启；启动 server 后 `kb_requeue_stuck` 会补偿 `erik_kb_job.status=0` 的任务；
7. 启动 server + worker，抽查知识库、分块、检索测试、文档下载、模型连通性。

### 1.5 升级前备份与回滚（v1.3.6+）

1. **记录与备份配置**：记录当前版本 / 镜像标签（`docker compose ps`、`GET /api/v1/version`），备份 `deploy/.env`、`deploy/conf/app.conf`、`deploy/conf/redis.conf` 并加密另存（含 `ENCRYPT_KEY` / `HASHIDS_SALT` / JWT 密钥 / 数据库与 Redis 密码）。
2. **备份数据**：等待或手动触发 `db_backup` / `uploads_backup`，确认 `backup_verify` 通过；或在停写后额外做一份升级前 MySQL dump 与上传目录 tar 快照（保留 `.sha256`）。需要最小停机时按 [deploy/README.md](../deploy/README.md)「升级前备份」执行。
3. **升级**：切换到目标版本代码 / 镜像标签（如 `v1.3.6`），按需在 `deploy/.env` 追加 `METRICS_TOKEN`；执行 `./compose-up.sh`（或 `docker compose up -d --build`）。`compose-up.sh` 会按数据解析 `.env`、对 MySQL 密码做 DSN 百分号编码、重写只读挂载的 `conf/redis.conf`、由精确 git 标签推导 `APP_VERSION`；`--force-reinit` 会先把旧 `.env` / `conf/app.conf` 备份为 `.bak.<时间戳>` 并保留 MySQL 密码 / 库名、端口映射与 `METRICS_TOKEN`。
4. **验证**：确认 `mysql` / `redis` / `qdrant` / `server` 健康、`/api/v1/health` 返回 OK，抽查知识库、分块、检索测试、文档下载与模型连通性。
5. **回滚**：停止 server / web 与手动运行的 `ai_worker` → 切回旧版本代码或镜像标签并重新构建 → 恢复升级前备份的 `.env`、`conf/app.conf`、`conf/redis.conf` → 若新版本已写入不兼容数据，按 §1.4 导入升级前 MySQL dump 并恢复上传目录 → 重启并验证；完整命令见 [deploy/README.md](../deploy/README.md)。

## 2. 数据库增长与大表治理

### 2.1 先量再拆

```sql
SELECT table_name, table_rows,
       ROUND(data_length/1024/1024, 1) AS data_mb,
       ROUND(index_length/1024/1024, 1) AS index_mb,
       ROUND((data_length + index_length)/1024/1024, 1) AS total_mb
FROM information_schema.tables
WHERE table_schema = DATABASE()
ORDER BY (data_length + index_length) DESC;
```

`/metrics` 已暴露 `db_table_size_bytes{table="..."}` 与 `db_table_rows_est{table="..."}`（60s 缓存），可用 Prometheus 跟踪增速。

本项目最容易增长的：`erik_kb_chunk`（分块正文）、`erik_parse_cache`、`erik_usage_log`、`erik_kb_job`、`erik_audit_log` / `erik_login_log` / `erik_job_log`、`erik_attachment` / `erik_notice`。所有表统一使用 `erik_` 前缀（旧无前缀表启动时自动 RENAME 迁移）。

### 2.2 已内置的保留/清理任务

| 任务 code | 默认保留 | 说明 |
|---|---|---|
| `log_retention` | `[log] retain_days = 90` | `erik_login_log` / `erik_audit_log` / `erik_job_log` 分批清理；0 = 永久 |
| `usage_log_clean` | `[usage] retain_days = 180` | `erik_usage_log` 明细分批清理；`erik_usage_daily` 日汇总长期保留；0 = 永久 |
| `kb_job_clean` | `[queue] job_retain_days = 30` | 只清终态（status=2/3）旧 `erik_kb_job`；queued/running 不动；0 = 永久 |
| `export_clean` | `[export] retain_days = 7` | 导出文件与记录 |
| `attach_orphan_clean` / `avatar_orphan_clean` | 保护期 300s / 24h | 清理无引用文件 |
| worker `sweep_orphans` | 宽限期 24h | 清理无引用的 raw/parsed/kb 对象（单轮最多 200 个） |

`erik_parse_cache` 在删除文档 / 知识库时按引用计数清理；无引用对象由 worker 孤儿清扫兜底。

### 2.3 演进顺序（不要一开始就分库分表）

1. **保留 / 归档 / 汇总**（当前已落地基础）：按上表开启保留任务；`erik_usage_log` 只留明细窗口，`erik_usage_daily` 作为汇总；`erik_kb_job` 只留最近历史；`erik_parse_cache` / uploads 清理孤儿；导出/通知记录定期清理；
2. **冷热分离与时间分区**：对 `erik_usage_log` / `erik_audit_log` / `erik_login_log` / `erik_app_login_log` / `erik_job_log` 等只追加日志表按 `created_at` 做 MySQL `RANGE` 月分区（注意 MySQL 分区要求主键/唯一键包含分区列，需迁移主键为 `(id, created_at)`），过期直接 `DROP PARTITION`；或迁移到独立归档库 / ClickHouse；
3. **垂直拆库**：把业务库（账号/组织/知识库/文档/分块）与日志用量/运营库拆到不同实例；后台导出、审计、仪表盘走只读副本或分析库；
4. **水平分片（按 `org_id`）**：
   - 本项目主键已是雪花 ID（全局唯一），核心业务表带 `org_id`，Qdrant payload 带 `org_id`，对象存储路径按组织隔离，适合按租户路由；
   - 全局表（`erik_user_account`、`erik_admin`、`erik_role`/`erik_menu`、`erik_notice` 等）留在控制库，业务库按 `org_id` 分片；
   - 应用层或中间件（Vitess / ShardingSphere）按分片映射表路由；避免跨分片事务与 JOIN，后台跨租户列表/导出走 fan-out 聚合或分析库；
   - 迁移按租户批次：备份 → 双写/CDC → 校验行数/哈希 → 切读 → 切写 → 回滚预案。
5. **触发阈值（经验值）**：单实例磁盘持续 > 70%、单表数千万行/几十 GB 以上且增长不可控、核心写入 P99 明显变差、备份/恢复窗口不可接受——达到后再进入下一阶段。

## 3. 业务关停开关

`[features]` 下的开关全部默认 `true`；置 `false` 后对应入口返回 **503**，统一信封：
`{"code":503,"err":"feature.disabled","args":{"feature":"<开关名>"},"msg":"功能已暂时关闭：<开关名>"}`。
关停只拦写入/入口，**读接口与已存数据保留**；管理后台运营能力不受平台总开关影响。登录 / 注册开关只拦新登录或新注册请求，已有会话不受影响；`admin_non_super_enabled` 与 `platform_users_enabled` 同时校验已有 token（非超管 / 平台用户请求立即 503），超级管理员与管理后台不受影响。修改配置后重启 server 生效（`worker_enabled` 需重启 worker）。

| 开关 | 作用范围 |
|---|---|
| `[features] platform_api_enabled` | 平台用户 API 总开关：`/api/v1/app/*` 全部 503（维护模式）；管理后台 `/api/v1/*` 与 `/health` 不受影响 |
| `[features] admin_login_enabled` | 管理后台登录开关：false 时 `POST /api/v1/auth/login` 503（已有会话不受影响） |
| `[features] admin_non_super_enabled` | 非超级管理员关停：false 时非超管不能登录，且已有非超管 token 请求立即 503；超级管理员不受影响 |
| `[features] platform_users_enabled` | 平台用户关停：false 时平台用户不能登录/注册，且已有平台 token 请求立即 503；管理后台不受影响 |
| `[features] platform_login_enabled` | 平台登录开关：false 时 `POST /api/v1/app/auth/login` 503（已有会话不受影响） |
| `[features] platform_register_enabled` | 平台注册开关：false 时 `POST /api/v1/app/auth/register` 503（与 `registration_mode` 叠加） |
| `[features] platform_org_create_enabled` | 创建企业组织（POST `/api/v1/app/orgs`） |
| `[features] platform_org_join_enabled` | 凭邀请码加入组织（POST `/api/v1/app/orgs/join`） |
| `[features] platform_org_manage_enabled` | 组织管理写操作：邀请码 / 成员角色 / 组织设置 |
| `[features] platform_kb_write_enabled` | 知识库 / 文档 / 分块 / 上传暂存等全部写操作总开关（读接口保留） |
| `[features] platform_document_submit_enabled` | 新文档提交（POST `/api/v1/app/kbs/{id}/documents`） |
| `[features] platform_file_upload_enabled` | 文件上传暂存（`kb-upload/preprocess`、`kb-upload/chunk`）与 `source_type=file` 提交 |
| `[features] platform_url_submit_enabled` | 网页 URL 提交（`source_type=url`） |
| `[features] platform_qa_note_submit_enabled` | 问答对 / 笔记提交（`source_type=qa|note`） |
| `[features] platform_retrieval_test_enabled` | 检索测试（POST `/api/v1/app/kbs/{id}/retrieve-test`） |
| `[features] model_manage_enabled` | 管理后台模型供应商 / 模型写操作（POST/PUT/DELETE `/api/v1/llm-*`；读取与预设仍可用） |
| `[features] model_test_enabled` | 管理后台模型连通性测试接口（provider/model test） |
| `[app_auth] registration_mode` | `open` 正常 / `invite_only` 拒绝自助注册（403 `auth.registration_invite_only`）/ `closed` 关闭注册（403 `auth.registration_closed`）；非法值拒绝启动 |
| `[queue] worker_enabled` | ai_worker 消费开关（默认 true）：false 时 worker 启动后不消费任务、打印告警并等待退出信号，用于紧急止损 |

已有开关（非 `[features]`）：

- `[job] enabled`：管理后台定时任务调度总开关（手动触发仍可用）；
- `[backup] uploads` / `[backup] verify`：上传目录备份 / 备份校验任务；
- 通知设置（`notify.webhook_enabled` / `notify.smtp_enabled` / `notify.email_notice_enabled`）；Webhook 出站有意允许回环 / 私网目标（自托管 / 内网接收方），仅拦截链路本地 / 未指定地址，解析结果任一命中即拒绝；连接固定到已校验 IP，禁用重定向与环境变量代理，防 DNS 重绑定；
- `[auth] captcha` / `[app_auth] captcha` / `[auth] captcha_trajectory`；
- `[app_auth] rate_*=0` 或 `[auth] max_fail=0`：关闭对应限流/锁定；
- 单个账号关停：管理后台 `PUT /api/v1/admins/{id}/status`（禁用管理员，`token_version` 自增且停用登录设备）与 `PUT /api/v1/app-users/{id}/status`（禁用平台用户，下一次请求即 401）；超级管理员不能禁用自己或其他超管；
- 单个平台用户改密/重置密码：`PUT /api/v1/app-users/{id}/password`（防呆确认用户名，`token_version` 自增使旧 token 失效）；
- `[apidoc] enabled`：接口文档站开关。

## 4. 日志与数据库连接池

- **容器日志**：单机 compose 为所有服务配置 `logging`（`json-file`，`max-size: 100m` / `max-file: 5`），避免容器日志无限增长；nginx 访问日志使用脱敏格式，不记录 query string，并把 `/share/*`、`/verify`、`/reset`、`/join`、`/api/public/shares/*` 路径中的 token 段替换为 `***`。
- **数据库连接池**：`[db] max_connections` 设置 server 与 worker 的 MySQL 连接池上限（默认 10，必须 > 0）；连接获取 / 语句超时与死锁（1213 / 1205）重试由 M4-11 继续加固。
- **本地对象存储**：`[storage] driver=local` 的读写与列目录使用异步非阻塞文件 I/O，不阻塞 tokio 工作线程。

### 4.1 建议初始 SLO / RTO / RPO（单机参考，V11-M-21 落地并可按部署调整）

- **SLO**：月可用性 99.5%（分布式可配 99.9%）；API 5xx 率 < 0.5%；检索测试 p95 ≤ 800ms @ 20 并发；问答首 token p95 ≤ 5s（参考模型）。
- **RPO**：MySQL 每日全量 + binlog PITR ≤ 15 分钟；uploads 备份 ≤ 24 小时。
- **RTO**：单机 ≤ 4 小时；分布式 ≤ 1 小时。恢复演练报告需记录实际 RTO 并对照目标。

### 4.2 `/metrics` 鉴权（v1.3.6+）

`/metrics` 支持可选 Bearer 令牌，配置项 `[metrics] token` 或环境变量 `BEE_ADMIN_METRICS_TOKEN`（环境变量优先）：

```ini
[metrics]
token = <随机令牌>
```

- 留空（默认）= 不鉴权，保持旧行为（仅建议本机 / 受信内网使用）；非空时抓取须带 `Authorization: Bearer <token>`，否则返回 401。
- compose 部署由 `compose-up.sh` 在新配置中生成随机 `METRICS_TOKEN` 写入 `deploy/.env`，compose 将其注入 server 为 `BEE_ADMIN_METRICS_TOKEN`（因此 compose 部署请在 `.env` 修改 `METRICS_TOKEN` 后执行 `docker compose up -d server`；旧 `.env` 不含该键时默认留空，建议补上）。`[metrics] token` 适用于未设置该环境变量的直接运行场景。
- nginx 只反代 `/api/`，`/metrics` 不直接暴露到宿主机；建议经 SSH 隧道或在 Compose 网络内抓取：

```bash
docker compose exec -T server sh -c 'curl -fsS -H "Authorization: Bearer $BEE_ADMIN_METRICS_TOKEN" http://127.0.0.1:8080/metrics'
```

Prometheus 可配置 `authorization: {type: Bearer, credentials: <token>}` 或 `bearer_token_file`。

### 4.3 队列心跳、优雅退出与可靠性约束（v1.3.6+）

- **心跳配置校验**：worker 启动时校验 `[queue] heartbeat_secs > 0`、`heartbeat_secs * 1000 < 600000`（小于 600s 锁 TTL）、`reclaim_idle_ms > heartbeat_secs * 1000`；不满足则拒绝启动。
- **回收与到期入队**：回收扫描不再阻塞主循环，并跳过仍在心跳窗口内或处于延迟重投中的 running 任务；到期延迟任务入队使用原子条件认领并逐行处理错误，避免重复投递。解析超时等待受进程级并发信号量限制；用量在提交成功后记账；`chunk_reembed` 重读分块后校验 `content_hash`，内容已变则跳过；分块启停遇到不存在的 Qdrant collection 按成功处理。
- **SIGTERM 优雅退出**：server 与 worker 捕获 SIGTERM 后停止接收新请求 / 拉取新任务，等待在途请求 / 任务完成并释放心跳锁后退出；容器停止建议预留足够超时（如 `docker compose stop -t 60 server`），避免强杀导致任务等待回收。

### 4.4 LLM 供应商接口地址校验与错误信息（v1.3.6+）

- 供应商 `base_url` 校验拒绝链路本地 / 云元数据（如 `169.254.0.0/16`、`fe80::/10`、`169.254.169.254`）、未指定（`0.0.0.0`、`::`）与组播目标；回环与私网 LAN 地址保留，便于 Ollama / 自建模型。
- LLM HTTP 客户端禁用重定向，避免被上游跳转绕过地址校验；上游错误响应正文摘要不再拼入错误信息 / 日志，仅保留状态码与受限摘要。
- `Cargo.lock` 与 `app/pubspec.lock` 已提交跟踪，Docker 构建与 CI 使用 `--locked`，升级依赖请显式更新锁文件。
