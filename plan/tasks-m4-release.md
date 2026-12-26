# M4 上线打磨 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 安全与限流收口；单机 docker compose 全栈与分布式样例可运行；apidoc 与部署/使用文档齐备；压测基线可复现；发布 v1.4.0（v1 GA）。

**Architecture:** 同一 Docker 镜像包含 `bee_admin`、`ai_worker` 两个二进制与 `admin/web` 静态资源，由 nginx 提供站点与 `/api` 反向代理（SSE 关缓冲）。分布式用同镜像多副本：server/worker 各自独立雪花 worker 号（env 覆盖），MySQL/Redis/Qdrant 外置，对象存储切 S3 兼容的**自研 oss**（<https://github.com/erikwang2013/oss>，替代 MinIO）。

**Tech Stack:** Docker 多阶段构建 · docker compose · nginx · apidoc-rust · k6（压测）· 自研 oss（S3 兼容对象存储）· S3 客户端 crate · env 覆盖配置。

**Spec:** `docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`

**继承：** 全局约束与 Review Focus 见 [development-plan.md](development-plan.md)。

> 状态基线（2026-12-26，v1.3.2）：以下能力已随 v1.3.0～v1.3.2 提前交付，但仍需按本计划收口与回归：M4-1 的部分业务限流（注册 / 登录 / 验证码 / 上传 / 写入 / 检索等 `rate_*`、管理员登录 Redis 锁定）、审计脱敏与 `security_scan` 基础；M4-2 的基础 `/metrics`（HTTP 指标 + 数据库表大小 / 行数，60s 缓存）与部分结构化日志；M4-5 的 `docs/operations.md`（备份 / PITR / 保留 / 关停开关）与配置模板说明；M4-3 的单机基础 compose / Dockerfile 已有，但缺常驻 worker、安全加固与资源 limits（compose 日志上限与 nginx 访问日志脱敏已在 v1.3.2 先行修复）；M4-8（CI）、M4-9（定时任务分布式锁）尚未实现；M4-11 的 `[db] max_connections` 配置已在 v1.3.2 落地，其余连接超时 / 语句超时 / 死锁重试待补。

---

### Task M4-1: 安全收尾与全接口限流

**Files:**
- Modify: `admin/src/api/v1/app/{auth.rs,upload.rs,documents.rs,kbs.rs,chunks.rs,chat.rs,summaries.rs}`（接入限流）
- Modify: `admin/src/redis_ext.rs`（如需要补 `Throttle` 工厂 helper）
- Modify: `admin/src/audit.rs`（审计请求体脱敏）
- Create: `admin/tests/platform_security_test.rs`

**Interfaces:**
- Consumes: `RedisThrottleStore`（M1-4）、`security_scan`（既有中间件）、`ai_llm`/`llm_gate` 的密钥掩码（M3-3）。
- Produces:
  - 限流（security-rust `Throttle<RedisThrottleStore>`，超限统一 429 `auth.throttled` + `args:{minutes}`；常量写在 `api/v1/app/mod.rs`）：`GET /api/v1/app/captcha/new` 按 IP 30 次/分钟；`POST /api/v1/app/auth/register` 按 IP 10 次/分钟；`POST /api/v1/app/auth/login` 沿用 `[app_auth] max_fail / lock_minutes`（用户名 + IP 双维，M1-4 已做则只收敛代码位置）；`POST /api/v1/app/kb-upload/preprocess` 与 `/chunk` 按用户 60 次/分钟；`POST /api/v1/app/chat/sessions/{id}/messages` 按用户 30 次/分钟；`POST /api/v1/app/summaries` 按用户 10 次/分钟；`POST /api/v1/app/kbs/{id}/retrieve-test` 按用户 60 次/分钟。
  - 审计脱敏：审计中间件记录请求体（若现有实现记录）时，对 JSON 中 `api_key`、`password`、`old_password`、`new_password` 键的值替换为 `"***"`；`llm_provider` 的创建/更新审计摘要不得出现明文 key。
  - 输入长度上限：聊天消息 `content` ≤ 8000 字符、检索测试 query ≤ 2000 字符、总结 `question` ≤ 2000 字符，超限 400 `common.too_long`（在保存消息 / 发起检索与模型调用之前拦截）。
  - 敏感响应缓存头（第十三轮复核）：响应头中间件对 `/api/v1/app/*`、`/api/v1/*`、`/api/open/*`、`/api/public/shares/*` 以及带身份 / token 的响应统一加 `Cache-Control: no-store` 与 `Pragma: no-cache`（SSE 保持 `no-cache` + `X-Accel-Buffering: no`；静态前端资源不受影响）；错误响应同样带。
  - 请求体与分页上限（第十三轮复核）：axum 全局 `DefaultBodyLimit` 2MB（上传路由单独放宽 50MB）；分页 `size` 统一上限 100、`page` 上限 10000（或改用 cursor 并在接口文档说明），所有 `sort` / `order` 参数白名单校验；超限 413 / 400 统一 JSON 信封。
  - URL 抓取防 DNS 重绑定：只连接**已校验通过的 IP**——用 `reqwest::ClientBuilder::resolve(host, checked_ip)` 固定解析结果（或直连 IP + Host 头），校验后不得再次解析域名；重定向策略仍为 `none()`。
  - 扫描覆盖确认：`/api/v1/app/*` 路由挂在既有 `security_scan::scan_mw` 层之内（如果 `main.rs` 挂载顺序导致未被扫描，调整到同一 router 内）。
  - 限流补全（第六轮复核）：`[app_auth]` 增 `rate_join_per_min`（默认 10）、`rate_org_create_per_min`（默认 10）、`rate_write_per_min`（默认 120，覆盖文档提交 / 删除 / 分块写 / 创建邀请码）；`POST /api/v1/app/orgs/join` 另按用户名 + IP 计失败次数（连续失败 10 次 / 10 分钟短时锁定，沿用 `lock_minutes` 或独立配置）；测试：join 连续失败触发锁定；写接口第 N+1 次 429。

- [ ] **Step 1: 写失败的集成测试 `platform_security_test.rs`**

1. **验证码/注册/登录限流**：在 `app.conf.test` 不改配置的前提下用循环打 `GET /api/v1/app/captcha/new` 31 次（或把限流常量做成 `#[cfg(test)]` 可调/按配置项 `[app_auth] rate_*` 读取并在测试 patch 成 2）→ 第 N+1 次 429 `auth.throttled`。**采用配置化**：限流阈值读取 `[app_auth] rate_captcha_per_min`、`rate_register_per_min`、`rate_upload_per_min`、`rate_chat_per_min`、`rate_summary_per_min`、`rate_retrieve_per_min`（默认按上面数值），测试用 `start_server_conf` 把这些值调小再验证。
2. **扫描覆盖**：`start_server_conf` 把 `[security] scan` 设为高危拦截（参照 `api_security_test.rs` 的配置写法与攻击 payload），向 `/api/v1/app/kbs/{id}` 发注入 payload → 403（证明 `/api/v1/app` 在扫描层内）。
3. **密钥不泄露**：超管创建 provider（api_key `sk-leak-test-9999`）→ 查 `audit_log` 表最近记录：序列化文本不包含 `sk-leak-test-9999`；查 `llm_provider` 列表响应也不包含。
4. **SSRF 回归**：`url_fetch` 的 `is_blocked_ip` 单测仍全绿；重定向拒绝集成用例仍 400 `doc.url_blocked`。
5. **上传限流**：`rate_upload_per_min = 1` 时连续两次 preprocess → 第二次 429。
6. **输入长度**：聊天消息 8001 字符 → 400 `common.too_long`（不进入 SSE、不落消息）；检索测试 query 2001 字符 → 400；总结 question 2001 字符 → 400。
7. **DNS 重绑定**：单测注入解析函数——首次返回被放行 IP、后续返回私网 IP，断言实际连接目标仍是首次放行 IP（不二次解析）；集成侧确认重定向仍被拒。
8. **缓存头（第十三轮复核）**：登录、消息列表、文档详情、分享元信息与一个错误响应均含 `Cache-Control: no-store`；SSE 响应保持 `no-cache`。
9. **包体 / 分页上限（第十三轮复核）**：向 `/api/v1/app/auth/login` 发 3MB JSON → 413；`GET /api/v1/app/kbs/{id}/documents?size=10000` → 400 或按 100 截断（按实现约定断言）；`sort=id;drop` → 400。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN=… AK_TEST_REDIS_URL=… cargo test -p bee_admin --test platform_security_test`
Expected: FAIL。

- [ ] **Step 3: 实现限流配置、入口限流与审计脱敏**

- `[app_auth]` 增加 `rate_captcha_per_min / rate_register_per_min / rate_upload_per_min / rate_chat_per_min / rate_summary_per_min / rate_retrieve_per_min`（默认 30/10/60/30/10/60），`config.rs` 解析并在 `app.conf.example` 写明。
- 限流 key 带 `redis_key_prefix`：如 `{prefix}rl:captcha:{ip}:{minute}`、`{prefix}rl:chat:{user_id}:{minute}`；用 security-rust `Throttle`（若其窗口语义与按分钟不同，按 M1-4 既有 `RedisThrottleStore` 的实现方式包装固定窗口计数）。
- 审计脱敏放在 `audit.rs` 生成 `request` 字段前（保留其余字段原文，仅替换敏感 key 的值为 `"***"`）。

- [ ] **Step 4: 跑测试确认通过 + 既有安全测试**

Run: 同上 + `cargo test -p bee_admin --test api_security_test` + `cargo test -p ai_core`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/src admin/conf admin/tests/platform_security_test.rs
git commit -m "feat: add app endpoint rate limits and audit secret redaction"
```

---

### Task M4-2: 可观测——指标、关键日志与 worker 生命周期

**Files:**
- Modify: `admin/src/metrics.rs`（按现有指标实现风格增加计数器）
- Modify: `admin/src/llm_gate.rs`、`admin/src/api/v1/app/chat.rs`（埋点与结构化日志）
- Modify: `crates/ai_worker/src/main.rs`、`crates/ai_worker/src/pipeline.rs`（任务生命周期日志）
- Create: `admin/tests/platform_metrics_test.rs`

**Interfaces:**
- Consumes: 既有 `metrics` 中间件与 `/metrics` 端点。
- Produces:
  - `/metrics` 新增计数（prometheus 文本或现有格式，按 `metrics.rs` 现有样式）：
    - `ak_llm_calls_total{kind}`（chat/embedding/rerank）
    - `ak_llm_upstream_errors_total`
    - `ak_llm_tokens_total`（prompt + completion 合计）
    - `ak_chat_requests_total`、`ak_chat_errors_total`
    - `ak_quota_rejected_total`
  - 就绪探针 `GET /api/v1/ready`（免登录，不进审计噪音）：MySQL `SELECT 1`、Redis `PING`、Qdrant `GET /collections` 各 1s 超时；全部通过 200 信封 `{code:0, data:{ok:true, checks:{mysql:true, redis:true, qdrant:true}}}`；任一失败 503 信封（`code:503`、`data.ok=false` 并列出失败依赖名，不泄露连接串 / 密钥）。
  - 日志（tracing 结构化字段）：聊天完成/失败日志含 `org_id, user_id, session_id, kb_count, retrieved, prompt_tokens, completion_tokens, duration_ms`；LLM 错误日志只含 `provider_id, model, status/kind`，**不含密钥与完整请求头**；worker 每条任务开始/结束日志含 `job_id, kind, attempts, duration_ms, outcome(done/retry/fatal)`。
  - 请求 ID 全链路（第十二轮复核）：`X-Request-Id` 中间件接受客户端 / nginx 传入的合法值 `[A-Za-z0-9_-]{8,64}`（非法则重新生成，防日志注入），响应头回显并写入 tracing span 字段；nginx 使用 `$request_id` 透传；`kb_job` 入队携带 `request_id`，worker 日志与 LLM 调用 span 继承；SSE `error` 事件与 JSON 错误信封附带 `request_id`。
  - panic 隔离与错误净化（第十二轮复核）：全局 `CatchPanicLayer`（或等价）把 handler panic 转为 500 统一信封 `common.internal` + `request_id`，响应与日志均不含 backtrace / SQL / 上游原文；`llm_gate` 将上游错误归一化为稳定错误码（仅保留状态码与截断 ≤200 字符的安全摘要）；测试故意 panic 的 mock 路径返回 500 信封且服务仍可用。

- [ ] **Step 1: 写失败的测试 `platform_metrics_test.rs`**

触发一次问答（mock provider，同 M3-7 的测试基建）后 `GET /metrics` → 文本包含 `ak_chat_requests_total`、`ak_llm_calls_total`、`ak_llm_tokens_total` 且数值 > 0；触发一次配额拒绝后包含 `ak_quota_rejected_total`。（测试重复依赖较重时可改为对 metrics 模块的单元测试 + 一个最小 `/metrics` 断言。）

就绪探针：正常配置下 `GET /api/v1/ready` → 200 且 `data.checks` 三项均 true；用 `start_server_conf` 把 `[redis] url` 改成 `redis://127.0.0.1:1/0` 另起进程 → 503 且 `data.checks.redis == false`、其余两项 true（1s 超时内返回）。

请求 ID / panic（第十二轮复核）：带合法 `X-Request-Id: req-abc12345` 请求问答 → 响应头 / 聊天日志 / 下游 mock 收到的 worker 上下文引用同一 id；带非法值（含换行 / 超长）被替换为新生成值；mock provider 触发一次 handler panic → 返回 500 统一信封且含 `request_id`，随后正常请求仍成功。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN=… AK_TEST_REDIS_URL=… AK_TEST_QDRANT_URL=… cargo test -p bee_admin --test platform_metrics_test`
Expected: FAIL。

- [ ] **Step 3: 实现指标与日志**

- 指标用进程内原子计数（沿用 `metrics.rs` 现有存储方式），在 `chat.rs` / `llm_gate.rs` 相应成功/失败分支自增。
- worker 日志在 `pipeline::handle` 外层（main 循环）记录开始/结束，不改变 `handle` 返回类型。

- [ ] **Step 4: 跑测试确认通过**

Run: 同上
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/src crates/ai_worker admin/tests/platform_metrics_test.rs
git commit -m "feat: add platform metrics and structured lifecycle logs"
```

---

### Task M4-3: Dockerfile 与单机全栈 docker compose（server + worker + nginx）

**Files:**
- Create: `Dockerfile`（仓库根，多阶段构建）
- Update: `deploy/docker-compose.yml`（在 M1-8 基础上加 server、worker、nginx）
- Create: `deploy/nginx.conf`、`deploy/app.conf.template`
- Create: `deploy/compose-up.sh`（生成密钥 → 渲染 app.conf 与 .env → `docker compose up -d --build`）
- Update: `deploy/.env.example`、`deploy/README.md`

**Interfaces:**
- Consumes: 构建入口 `cargo build --release -p bee_admin -p ai_worker`；前端 `admin/web` 打包（`pnpm install --frozen-lockfile && pnpm build`，使用已入库的 `pnpm-lock.yaml`）；运行时配置 `conf/app.conf`（`BEE_ADMIN_CONF` / `AK_CONF` 指向同一文件）。
- Produces:
  - 镜像：多阶段 —— builder 1（rust:1.85+ 或项目 MSRV，`cargo build --release` 产出 `/out/bee_admin`、`/out/ai_worker`）；builder 2（node:22，`admin/web` 构建产物 `dist/`）；runtime 阶段基于 `debian:bookworm-slim`（ca-certificates + 时区数据），创建非 root 用户 `app`（uid 10001）并 `USER app`，`/app` 与 `uploads` 归 `app` 所有，含两个二进制、`admin/web/dist`，nginx 不放进应用镜像（nginx 用官方镜像挂载静态与配置）。**镜像同一份**，server 入口 `/app/bee_admin`，worker 入口 `/app/ai_worker`。
  - 单机 compose 服务：`mysql`、`redis`、`qdrant`（M1-8）、`server`（依赖 mysql/redis/qdrant healthy；挂载 `uploads/` 数据卷；`BEE_ADMIN_CONF=/app/conf/app.conf`）、`worker`（同镜像 `command: ["/app/ai_worker"]`，`AK_CONF=/app/conf/app.conf`）、`nginx`（80 映射宿主机 `${HTTP_PORT:-8081}`；挂载 `admin/web/dist` 与 `nginx.conf`；`/api/` 反代 `server:8080`）。
  - **暴露面与组件安全**：只有 `nginx` 发布到宿主机（`${HTTP_PORT:-8081}`）；`server` / `worker` 不 publish 任何端口；`mysql` / `redis` / `qdrant` 的端口只绑定 `127.0.0.1`（供本机开发测试直连，不对外网可达）。`redis` 启动命令：`--requirepass ${REDIS_PASSWORD} --appendonly yes --maxmemory-policy noeviction`；`app.conf.template` 的 Redis URL 写成 `redis://:${REDIS_PASSWORD}@redis:6379/0`。
  - `deploy/nginx.conf`：`client_max_body_size 50m`，并按 location 收紧（第十三轮复核）：`location /api/v1/app/kb-upload/`、`/api/open/v1/` 文件上传保留 50m，其余 `/api/` 设 `client_max_body_size 2m`（超限返回统一 JSON 413）；`location /api/ { proxy_pass http://server:8080; proxy_set_header X-Real-IP $remote_addr; proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for; proxy_set_header X-Request-Id $request_id; proxy_buffering off; proxy_cache off; proxy_read_timeout 300s; proxy_http_version 1.1; }`；静态 `try_files $uri /index.html`；`server_tokens off`；**边缘加固（第十一轮复核）**：`limit_req_zone` 对 `/api/v1/app/auth/`、`/api/public/shares/` 等做粗粒度限流（阈值宽于应用限流，`limit_req_status 429`）+ `limit_conn_zone $binary_remote_addr`（如 20，`limit_conn_status 429`）；`client_header_timeout 10s; client_body_timeout 30s; send_timeout 30s; keepalive_timeout 65s`；仅放行 GET / POST / PUT / PATCH / DELETE / OPTIONS、拒绝 TRACE；文档注明应用只信 nginx 注入头；**安全响应头**（全局或 location 级）：`X-Content-Type-Options nosniff`、`X-Frame-Options DENY`、`Referrer-Policy strict-origin-when-cross-origin`、`Content-Security-Policy "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'"`（如前端资源需要再放宽并注释原因）。另附 `deploy/nginx-tls.conf` 示例（443 + 证书 + HSTS，沿用 bee-rust-admin 的 TLS 做法），compose-up 在提供证书与域名时启用。
  - **访问日志脱敏（第五轮复核 + 2026-12-26 补）**：nginx `http` 块用 `map $uri $ak_log_uri` 覆盖 `^/api/public/shares/[^/]+`、`^/share/[^/]+`、`^/(verify|reset|join)(/|$)` → `***`；`log_format` 不记录 query string、`Authorization` 头与 query 中的 `token` / `api_key` / `code` / `invite`；`server_tokens off`；测试：请求分享 / 验证 / 重置 / 邀请链接后 access log 不含明文 token（`admin/web/nginx.conf.template` 已先行更新，部署时同步到 `deploy/nginx.conf`）。
  - **资源与重启策略（第六轮复核）**：compose 为 server / worker（及 mysql / redis / qdrant）配置 `deploy.resources.limits`（memory / cpus，按机器规格调整）与 `restart: unless-stopped`；文档写明 OOM 时重启与调参方法。
  - **容器日志轮转（2026-12-26 补）**：compose 所有服务（mysql / redis / qdrant / server / worker / nginx）统一 `logging: { driver: json-file, options: { max-size: "100m", max-file: "5" } }`，nginx 日志挂载卷并配置 logrotate（或依赖容器日志轮转）；文档写明总日志上限估算与清理命令；测试：`docker compose config` 中每个服务都有 logging 上限（单机 compose 已先行落地）。
  - **容器加固（第十轮复核）**：compose 为 `server` / `worker` 配置 `read_only: true` + `tmpfs: ["/tmp"]`、`cap_drop: [ALL]`、`security_opt: ["no-new-privileges:true"]`；镜像内进程以 uid 10001 非 root 运行；`uploads` 卷需 `chown 10001`（compose-up 首次生成或 init 容器处理）；文档写明只读 rootfs 下需写盘的位置仅 `/tmp` 与挂载卷。
  - `deploy/compose-up.sh`：若 `deploy/.env` 不存在则生成随机 `MYSQL_ROOT_PASSWORD / MYSQL_PASSWORD / REDIS_PASSWORD / JWT_SECRET / APP_JWT_SECRET / HASHIDS_SALT / ENCRYPT_KEY / INITIAL_ADMIN_PASSWORD`（`openssl rand -base64 32`，encrypt_key 形如 `base64:…`；`APP_JWT_SECRET` 与 `JWT_SECRET` 不同）；由 `app.conf.template` 渲染 `deploy/conf/app.conf`（权限 600，db dsn 指向 `mysql:3306`、redis 带 `REDIS_PASSWORD`、qdrant `http://qdrant:6333`、`[storage] driver=local dir=/app/uploads/kb`、`[app_auth] jwt_secret` 取 `APP_JWT_SECRET`）；执行 `docker compose up -d --build`。
  - `compose-up.sh` 防误（第十五轮复核）：若 `deploy/.env` 或 `deploy/conf/app.conf` 已存在，默认复用并打印「复用现有配置」提示，不重新生成 / 覆盖密钥；仅显式传入 `--force-reinit` 才重新生成（先把旧文件备份为 `.bak.<ts>`）；启动前校验渲染后的 conf 不含占位 / 测试密钥（`change-me`、`test-`、空值），命中则中止并提示；`INITIAL_ADMIN_PASSWORD` 首次写入 0600 文件并只打印一次，不写入镜像 / git；任何清空数据卷的 `--reset` / `down -v` 路径要求交互输入 `RESET` 或 `--yes`；`docker compose up` 前若检测到已有非空数据卷则提示先做备份。
  - 首次启动自动建表/种子/超管（沿用 admin 启动流程）；平台管理员默认账号沿用 bee-rust-admin 的初始超管（`admin` / 首次启动打印一次 `INITIAL_ADMIN_PASSWORD`）。

- [ ] **Step 1: 编写 Dockerfile、nginx.conf、app.conf.template 与 compose 扩展**

- `.dockerignore` 排除 `target/`、`admin/web/node_modules`、`app/`、`.git/`、`deploy/.env`。
- 构建上下文为仓库根；确保 `admin/conf` 不被打进镜像的密钥文件（compose 挂载渲染后的 conf）。

- [ ] **Step 2: 验证**

```bash
cd deploy
docker compose config >/dev/null && echo compose-ok
./compose-up.sh        # 构建并启动全套
curl -sf http://127.0.0.1:8081/api/v1/health          # 期望 OK
curl -sf http://127.0.0.1:8081/api/v1/ready           # 期望 200，data.ok=true，checks 三项 true
curl -sf http://127.0.0.1:8081/api/v1/app/captcha/new    # 期望 JSON 信封（enabled:true 或 false）
curl -sI http://127.0.0.1:8081/ | grep -iE 'x-content-type-options|x-frame-options|referrer-policy|content-security-policy'  # 四个安全头都在
curl -sf http://127.0.0.1:8081/ | head -5             # 期望管理后台 index.html
docker compose ps                                      # server/worker/mysql/redis/qdrant 均运行，healthcheck 通过
docker compose ps --format json | grep -c '"published"' | head -1   # 只应有 nginx 及 loopback 绑定的基础设施端口
docker compose exec redis redis-cli -a "$REDIS_PASSWORD" ping        # 期望 PONG（不带密码应 NOAUTH）
docker compose exec server id -u                                      # 期望 10001（非 root）
docker compose exec server sh -c "touch /etc/x && echo WRITABLE || echo read-only-ok"   # 期望 read-only-ok
docker compose exec server sh -c "touch /tmp/x && echo tmp-ok"       # 期望 tmp-ok
curl -s -o /dev/null -w "%{http_code}\n" -X TRACE http://127.0.0.1:8081/   # 期望 405
python3 -c "import json;print(json.dumps({'x':'a'*3000000}))" | curl -s -o /dev/null -w "%{http_code}\n" -X POST -H "Content-Type: application/json" --data-binary @- http://127.0.0.1:8081/api/v1/app/auth/login   # 期望 413
```

再用 `curl` 走一遍注册 → 登录（验证码按响应处理或临时在渲染 conf 里设 `[app_auth] captcha=false` 做冒烟）→ 管理后台登录。记录实际输出到 `deploy/README.md` 的「冒烟记录」一节。再验证防呆（第十五轮复核）：第二次执行 `./compose-up.sh` 不覆盖 `.env`（对比哈希不变）；把渲染 conf 的 `jwt_secret` 改成 `change-me` 执行 `./compose-up.sh` 应中止并报占位密钥；`--reset` 无确认参数时不执行。

- [ ] **Step 3: Commit**

```bash
git add Dockerfile .dockerignore deploy
git commit -m "chore: add dockerfile and single-machine full-stack compose"
```

---

### Task M4-4: 分布式部署样例、S3 对象存储（自研 oss）与副本版雪花号

**Files:**
- Create: `deploy/docker-compose.distributed.yml`
- Create: `deploy/nginx-lb.conf`
- Create: `deploy/oss/oss.toml.template`（自研 oss 的配置模板：监听、数据目录、管理员/密钥占位；按 oss 仓库 `docker/oss.toml` 的字段写）
- Create: `crates/ai_index/src/storage_s3.rs`（`S3Store` 实现 `ObjectStore`，S3 协议客户端：SigV4 + path-style）
- Modify: `crates/ai_index/Cargo.toml`（加 S3 客户端 crate，如 `rust-s3`；`[storage] driver=s3` 时启用）
- Modify: `admin/src/config.rs`、`admin/src/state.rs`、`crates/ai_worker/src/conf.rs`
- Modify: `admin/src/state.rs` / `admin/src/api/v1/app/upload.rs`（aetherupload 的 S3 驱动配置：按 crate 文档开启 s3 特性并注入同一组 endpoint / AK / SK / bucket；若该版本不支持则文档写明用共享卷并留待升级）
- Modify: `deploy/README.md`
- Create: `crates/ai_index/tests/storage_s3_test.rs`（守卫：`AK_TEST_S3_ENDPOINT` 未设置则跳过）

**Interfaces:**
- Consumes: `ObjectStore` trait（M2-6）、`AppState`/`WorkerConf`。
- Produces:
  - **环境变量覆盖**（优先级高于 INI）：`AK_DB_DSN`、`AK_REDIS_URL`、`AK_QDRANT_URL`、`AK_SNOWFLAKE_WORKER`、`AK_SNOWFLAKE_DC`、`AK_STORAGE_DRIVER`（admin 的 `config.rs` 与 worker 的 `conf.rs` 同时支持；`AK_SNOWFLAKE_WORKER` 让每个副本在 compose 里用同一份 conf 但不同号）。
  - `ai_index::storage_s3::S3Store::new(endpoint, bucket, access_key, secret_key, region) -> Result<Self, IndexError>`；配置段 `[storage]` 增加 `endpoint / bucket / access_key / secret_key / region`（`driver = s3` 时必填，缺失拒绝启动）。**S3 兼容服务统一使用自研 oss（<https://github.com/erikwang2013/oss>，Apache-2.0，S3 兼容，Rust）**，替代 MinIO：oss 未发布到 crates.io，作为**部署组件**集成（不在 Cargo 依赖里），ai-knowledge 只通过 S3 协议访问它（path-style + SigV4）。
  - `docker-compose.distributed.yml` 样例：
    - `oss` 服务：镜像 `ai-knowledge-oss:1.33.0`（`docker compose` 外部构建；compose-up.sh 在镜像不存在时执行 `docker build -t ai-knowledge-oss:1.33.0 "https://github.com/erikwang2013/oss.git#v1.33.0"`，或本地克隆该仓库 `docker build` —— 文档写明两者）；环境 `OSS_ADMIN_USER` / `OSS_ADMIN_PASSWORD` / `OSS_SECRETS_FILE=/secrets/generated.env`；只读挂载渲染后的 `/app/oss.toml`（compose 内网监听 `0.0.0.0:9000`）；卷 `oss-data:/data`、`oss-staging:/staging`、`oss-secrets:/secrets`；健康检查 `curl -fsS http://127.0.0.1:9000/health/live`；**不向宿主机发布 9000**（冒烟时可用 `docker compose exec` 或临时 `127.0.0.1:9000` 映射）。
    - `mysql`、`redis`、`qdrant`（样例内或注释说明外置集群）。
    - `server-1` / `server-2`（同镜像，`AK_SNOWFLAKE_WORKER=1/2`，`AK_STORAGE_DRIVER=s3`，以及 `[storage]` s3 配置由 env 或渲染 conf 注入）。
    - `worker-1` / `worker-2`（`AK_SNOWFLAKE_WORKER=3/4`）。
    - `nginx`（`nginx-lb.conf` 反代到 `server-1:8080`、`server-2:8080`；SSE 关缓冲；无粘性会话）。
  - **oss 初始化（compose-up.sh / 文档步骤）**：启动 oss 后，用控制面 API 登录（`POST /api/v1/login`，admin 账号来自 OSS_ADMIN_*）→ `POST /api/v1/access-keys` 创建专用 AK/SK（如 `AKIA_AI_KNOWLEDGE` / 随机 SK）→ 创建桶 `ai-knowledge`（控制台 / S3 `CreateBucket`，按 oss 文档）→ 把 `endpoint=http://oss:9000`、`bucket=ai-knowledge`、`access_key`、`secret_key`、`region`（如 `us-east-1`）写入渲染后的 `app.conf` `[storage]`（以及 aetherupload S3 配置）。密钥只落在 `deploy/.env` / 渲染 conf（0600），不入库不入 git。
  - 副本与组件同样配置 `deploy.resources.limits` 与 `restart: unless-stopped`（与 M4-3 一致，第六轮复核）。
  - 部署防呆（第十五轮复核）：分布式 compose-up 复用 M4-3 的 `.env` / conf 覆盖保护与占位密钥检查；已有数据卷或 `.env` 时默认复用不覆盖，`--force-reinit` 才轮换并先备份。
  - `AK_TEST_S3_ENDPOINT` 守卫测试：对运行中的 oss 做 put/get/delete 往返与 `list_prefix`（`AK_TEST_S3_BUCKET` / `AK_TEST_S3_ACCESS_KEY` / `AK_TEST_S3_SECRET_KEY` 同组 env；桶不存在时测试跳过或返回明确错误）。
  - **Qdrant 鉴权（2026-12-26 补）**：分布式 compose 的 `qdrant` 设置 `QDRANT__SERVICE__API_KEY=${QDRANT_API_KEY}`（compose-up 生成随机值并写入渲染 conf `[qdrant] api_key`）；`ai_index::QdrantIndex` 所有请求带 `api-key` 头；未带 key 访问 Qdrant 401；单机 compose 仍绑定 `127.0.0.1` 可免 key，文档写明单机与分布式差异。

- [ ] **Step 1: 写配置覆盖与 S3 存储测试**

- `config/tests.rs` 追加：设 `AK_SNOWFLAKE_WORKER=7`、`AK_REDIS_URL=redis://x:6380/1`（用 `std::env::set_var` 后构造配置，注意测试间串行——用单独的 `#[test]` 或先从 env 读取的函数参数化）→ 断言覆盖生效、INI 原值被替换；空值不覆盖。
- `conf.rs` 的 `WorkerConf::from_ini` 同样断言 `AK_SNOWFLAKE_WORKER` 覆盖。
- S3 测试用守卫（见 Interfaces）。

- [ ] **Step 2: 实现 env 覆盖、S3Store 与分布式 compose（含 oss）**

- env 覆盖函数集中在 admin `config.rs` 与 worker `conf.rs` 各自的加载入口，读取上述变量后再应用。
- `S3Store` 用 path-style 访问（oss 兼容，也与 S3 协议一致；SigV4 签名含 region，path-style 形如 `{endpoint}/{bucket}/{key}`）；错误映射到 `IndexError::Http/Status/Io`；`put` 幂等覆盖、`get` 404 → 错误、`delete` 幂等；`list_prefix` 用 ListObjectsV2（`prefix` + 分页 `continuation-token`，映射 key / size / last_modified，供 M2-12 孤儿对象清扫使用）。
- `admin/src/state.rs` 按 `driver` 选择 `LocalStore` / `S3Store` 构造 `storage`。
- `deploy/oss/oss.toml.template` 与 `deploy/README.md` 写清：镜像构建（固定 oss tag）、管理员账号、AK/SK 创建、桶创建、最小权限（只给 `ai-knowledge` 桶读写）、数据卷备份（oss 数据 + 控制根）。

- [ ] **Step 3: 验证**

```bash
cargo test -p bee_admin --bins config && cargo test -p ai_worker --test conf_test && cargo check --workspace
docker compose -f deploy/docker-compose.distributed.yml config >/dev/null && echo dist-ok
# 若本机可构建 oss 镜像：
docker build -t ai-knowledge-oss:1.33.0 "https://github.com/erikwang2013/oss.git#v1.33.0"
# 可选整跑（需本机 Docker 资源）：
#   docker compose -f deploy/docker-compose.distributed.yml up -d
#   curl 两次 http://127.0.0.1:8081/api/v1/health   # LB 到两个 server 副本均 200
#   curl -sf http://127.0.0.1:8081/api/v1/ready    # ok=true
#   注册用户 → 上传文档 → 在 oss 侧确认对象已落桶（aws-cli --endpoint-url http://127.0.0.1:9000 ls s3://ai-knowledge 或 oss 控制台）
# 若 oss 已起：AK_TEST_S3_ENDPOINT=http://127.0.0.1:9000 AK_TEST_S3_BUCKET=… AK_TEST_S3_ACCESS_KEY=… AK_TEST_S3_SECRET_KEY=… cargo test -p ai_index --test storage_s3_test
```

- [ ] **Step 4: Commit**

```bash
git add deploy crates/ai_index crates/ai_worker admin/src
git commit -m "feat: add distributed compose sample with oss s3 storage and env overrides"
```

---

### Task M4-5: apidoc 注解补全与部署 / 使用文档

**Files:**
- Modify: `admin/src/api/v1/app/*.rs`、`admin/src/api/v1/{tenant.rs,app_user.rs,llm.rs,kb_admin.rs,kb_job.rs,usage.rs}`（补 `#[apidoc::title/desc/url/method/tag]` 注解）
- Modify: `admin/src/main.rs`（如 apidoc 配置里的描述需要更新）
- Create: `docs/deploy.md`、`docs/usage.md`
- Create: `SECURITY.md`（漏洞披露流程：私下报告方式 / 响应时限 / 支持版本）、`CONTRIBUTING.md`（开发环境、测试命令、提交规范、DCO）、`.github/ISSUE_TEMPLATE/*`、`.github/pull_request_template.md`
- Modify: `docs/README.md`、`README.md`（把「设计与规划阶段」更新为可运行说明与快速开始）

**Interfaces:**
- Consumes: apidoc-rust（admin 既有 `api_apidoc_test.rs` 校验方式）。
- Produces: 所有新增接口在 `/apidoc` 可见；**运维端点访问控制（第十二轮复核）**：`/apidoc` 仅管理员登录可访问或 `[app] apidoc_enabled=false` 时生产关闭，`/metrics` 只走内网端口或 `metrics_token`（nginx 不反代），部署文档写明暴露面（详见 V11-M-01）；`docs/deploy.md`（单机 / 分布式 / 配置项 / 升级与备份）；`docs/usage.md`（管理员如何配模型、用户如何建库/传知识/问答/总结）；README 快速开始为可执行命令（`deploy/compose-up.sh` → 访问地址 → 初始管理员/平台用户入口）；开源治理文件（`SECURITY.md` / `CONTRIBUTING.md` / issue 与 PR 模板）就位。

- [ ] **Step 1: 补注解并跑 apidoc 测试**

- 参照 admin 既有 handler 的注解写法逐模块补齐（`/api/v1/app/*` 用 tag「平台用户」、`/api/v1/*` 新接口按模块打 tag）；`cargo test -p bee_admin --test api_apidoc_test` 通过并补一条断言：apidoc JSON 里包含 `/api/v1/app/auth/login` 与 `/api/v1/llm-providers`。

- [ ] **Step 2: 写部署与使用文档、更新 README**

- `docs/deploy.md` 覆盖：单机 compose（`deploy/compose-up.sh`、端口、第一次登录、停/启/重置）、分布式样例（副本、雪花号、外置组件、**自研 oss 对象存储**：镜像构建 / 管理员账号 / AK-SK 创建 / 桶创建 / 配置写入 / 最小权限 / 数据卷备份）、配置项表（新增段落）、**备份与恢复**（MySQL：沿用 admin `db_backup` 任务；uploads 或 oss 数据；Qdrant 向量为派生数据，可从 MySQL `kb_chunk` 全量重建——写明重建命令/流程；Redis 为队列/缓存层，开启 AOF，崩溃后由 `kb_job` + reclaim 恢复）、**升级与迁移**（启动只建表 / 加列；破坏性变更需停服 + 备份 + 手工 SQL；升级步骤）、**加密密钥**（`encrypt_key` 必须与备份一起保管；更换 = 重录各供应商 api_key，无自动解密）、**安全部署**（仅暴露 nginx；基础设施端口只绑 127.0.0.1 或内网；Redis 密码；TLS 示例与安全头；只信任 nginx 的 `X-Real-IP`；对象存储原件未经静态站点暴露；**容器加固**：镜像非 root uid 10001、compose `read_only` + `cap_drop: ALL` + `no-new-privileges`、k8s `securityContext` 写法）、**生产注意**：各节点 NTP 时钟同步（雪花 ID 依赖时钟）、组件间 TLS / 内网隔离（MySQL / Redis / Qdrant / oss）；常见故障（Redis/Qdrant/oss 未起、SSE 被缓冲、`/ready` 503 排查）；**防误操作检查清单（第十五轮复核）**：升级 / 迁移前必须备份、不要对生产执行 `docker compose down -v` 或删除数据卷、`encrypt_key` 与备份分开安全保管且轮换需重录 key、恢复演练步骤、危险命令先 `--dry-run` 再执行、初始管理员密码保存与修改、占位密钥禁止上线。
- `docs/usage.md` 覆盖：管理后台配供应商/模型并做连通性测试、平台用户注册登录、建知识库、四种提交方式、分块查看与编辑、检索测试、问答与引用、总结与记录、成员/邀请码、用量查看。
- `README.md`：更新「当前状态」为 v1 可用，加「快速开始」命令行与「验收对照」表。
- 开源治理：`SECURITY.md`（漏洞披露联系方式与响应约定）、`CONTRIBUTING.md`、issue / PR 模板。

- [ ] **Step 3: 验证**

Run: `cargo test -p bee_admin --test api_apidoc_test`
Expected: PASS；人工核对 README 中的每条命令都能在上一步的单机环境执行（记录在 deploy/README.md）。

- [ ] **Step 4: Commit**

```bash
git add admin/src docs README.md
git commit -m "docs: annotate APIs for apidoc and add deploy and usage guides"
```

---

### Task M4-6: 压测脚本与基线

**Files:**
- Create: `scripts/loadtest/README.md`、`scripts/loadtest/k6-retrieval.js`（或 `bench.sh`，按本机可用工具二选一；脚本注明依赖）
- Create: `docs/loadtest.md`（方法论、环境、脚本、基线表、瓶颈与扩展建议）

**Interfaces:**
- Consumes: 运行中的单机环境（M4-3）；mock/真实模型配置由 env 传入（`BASE_URL`、`USERNAME`、`PASSWORD`、`KB_ID`）。
- Produces: 场景与门槛：
  1. `GET /api/v1/health` 基线（HTTP 层容量）。
  2. `POST /api/v1/app/auth/login`（含/不含验证码说明）。
  3. `POST /api/v1/app/kbs/{kb}/retrieve-test`（向量 + BM25 + RRF，不含 rerank）：目标单机环境 p95 ≤ 800ms @ 20 并发（embedding 走外部 provider 时以 provider 延迟为准，文档写明）。
  4. SSE 问答：并发 10 的连接保持，观察内存/队列/错误率（LLM 由上游限流，记录实际吞吐与 429 行为）。
  **量化门槛（单机参考环境，须写入 `docs/loadtest.md`）**：`GET /api/v1/health` p95 ≤ 100ms；`retrieve-test` p95 ≤ 800ms @ 20 并发且错误率 < 1%；SSE 并发 10 连接保持期间无 5xx、内存无持续增长并记录峰值 RSS；任一门槛未达标视为基线未通过。记录压测机配置、服务端资源、结果表与已知瓶颈（模型推理 / 嵌入吞吐）。

- [ ] **Step 1: 写脚本与文档骨架**

- k6 脚本按 `options { scenarios; thresholds }` 组织，`thresholds` 设置 `http_req_failed rate<0.01` 与 `http_req_duration p(95)<800`（retrieve 场景）；提供 `--vus/--duration` 覆盖；`bench.sh` 版本用 `wrk`/`hey` 二选一并注释。

- [ ] **Step 2: 在本机验证脚本可执行并填基线**

- 若无 k6/hey：`scripts/loadtest/README.md` 写明安装方式或降级为 `curl` 循环脚本并实际跑通一次，把最小基线数字写入 `docs/loadtest.md`（注明环境与日期；数字不可编造，跑多少写多少）。

- [ ] **Step 3: Commit**

```bash
git add scripts/loadtest docs/loadtest.md
git commit -m "chore: add load test scripts and baseline methodology"
```

---

### Task M4-7: v1.4.0（v1 GA）发布检查

**Files:**
- Create: `CHANGELOG.md`、`docs/release-checklist.md`
- Modify: `deploy/docker-compose.yml`、`deploy/docker-compose.distributed.yml`（固定 Qdrant / oss（自建镜像 tag）/ MySQL / Redis / nginx 镜像 tag）
- Modify: `README.md`（版本/状态）

**Interfaces:**
- Consumes: M1–M4 全部产物。
- Produces: 发布 tag `v1.4.0`；发布检查清单（可重复勾选）。

- [ ] **Step 1: 固定镜像 tag 与版本信息**

- `docker compose pull` 后把实际使用到的 tag（qdrant、oss 自建镜像 tag `ai-knowledge-oss:1.33.0`、mysql、redis、nginx）写回两个 compose 文件；把 `admin` / `ai_worker` 版本注入沿用 admin `BRA_VERSION` 构建参数（Dockerfile `ARG BRA_VERSION=dev`），compose-up.sh 传 `v1.4.0`。

- [ ] **Step 2: 写 CHANGELOG 与发布清单**

`docs/release-checklist.md` 至少包含：
- [ ] `cargo check --workspace` 通过
- [ ] `cargo test --workspace`（含 DB/Redis/Qdrant 环境变量）全绿；既有 admin 测试全绿
- [ ] `cd app && flutter analyze && flutter test` 通过
- [ ] `cd admin/web && pnpm install --frozen-lockfile && pnpm test && pnpm build` 通过
- [ ] CI 全绿（M4-8，远端 rust / web / flutter / docker / audit）且 main branch protection / required checks 已启用；记录首个全绿 main run 链接
- [ ] 端到端 E2E 关键路径通过（M4-12：管理后台 Playwright + Flutter integration_test）
- [ ] RAG 质量评测（M4-10）与压测基线（M4-6）达到任务定义的默认门槛，报告归档
- [ ] Beta 试点报告完成且无未解决 P0（M4-14）；成本 / 单位经济基线记录（V11-I-07 口径）
- [ ] 单机 compose `./deploy/compose-up.sh` 起全套，v1 验收四项走通（可 docker 部署 / 注册登录 / 提交知识 / 使用 AI 得到知识）
- [ ] 分布式 compose `config` 通过并完成冒烟（或注明未在 CI 运行）
- [ ] 仓库中无密钥/真实 token（`git grep -nE "sk-[A-Za-z0-9]{10,}|password\\s*=\\s*[^c]" -- deploy admin/conf` 人工复核）
- [ ] `LICENSE` 与 `ASSETS-LICENSE.md` 就位；README 与 docs 索引无死链
- [ ] 并发删除 / 取消回归：文档入库处理中删除，完成后无残留 `kb_chunk` / Qdrant 点（M2-12 用例）
- [ ] 防呆回归（第十五轮复核）：KB 改配置 / 删库缺确认被拒；重置密码错误 `confirm_username` 被拒；占位密钥配置拒绝启动；分块并发编辑 409；被引用模型停用 / 改维度 409；客户端连点只发一次请求
- [ ] `git status` 干净，打 tag

- [ ] **Step 3: 运行全量验证并打 tag**

```bash
cargo check --workspace
cargo test --workspace
git status --short
git tag -a v1.4.0 -m "ai-knowledge v1.4.0"
```

Expected: 全部通过；无未提交改动。

- [ ] **Step 4: Commit**

```bash
git add CHANGELOG.md docs/release-checklist.md deploy README.md
git commit -m "chore(release): v1.4.0"
```

---

### Task M4-8: CI 流水线与质量门禁

**Files:**
- Create: `.github/workflows/ci.yml`
- `rustfmt.toml`：无需自定义，仓库已按 rustfmt 默认配置格式化（`cargo fmt --all -- --check` 通过）
- Create: `.dockerignore` 检查（M4-3 已加）

**Interfaces:**
- Consumes: 仓库全部代码与测试；测试环境变量约定（`BEE_ADMIN_DB_DSN`、`AK_TEST_REDIS_URL`、`AK_TEST_QDRANT_URL`）。
> 基线状态（2026-12-27）：工程基线清理已完成——`cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets -- -D warnings` 均已通过；`.github/workflows/ci.yml` 已先行创建（覆盖 rust / web / flutter / docker / audit）并完成首次远端运行验证：web 通过；flutter 失败因 stable 3.50.4 弃用 `package:flutter/material.dart`，已将 CI 固定回项目验证版本 3.47.6；rust Clippy 失败因 Rust 1.101 新 lint（`avatar/mod.rs` `map_or_else`），已修复。待修复提交后重新跑通全部 job，再开启 main branch protection 与 required checks 并勾选本任务。
- Produces: GitHub Actions 工作流，4 个 job：
  - `rust`：services `mysql:8.4`（`MYSQL_DATABASE=bee_admin_test`、test 账号）与 `redis:7`；步骤里 `docker run -d -p 6333:6333 qdrant/qdrant:<固定 tag>`（或 service container）；env `BEE_ADMIN_DB_DSN=mysql://root:root@127.0.0.1:3306/bee_admin_test`、`AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15`、`AK_TEST_QDRANT_URL=http://127.0.0.1:6333`；执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo audit`（安装 `cargo-audit` 或 `EmbarkStudios/cargo-deny-action`）。
  - `web`：`actions/setup-node` + `corepack enable` → `cd admin/web && pnpm install --frozen-lockfile && pnpm test && pnpm build`（仓库使用 pnpm 10，`pnpm-lock.yaml` 已入库）。
  - `flutter`：`subosito/flutter-action`（固定 `flutter-version: 3.47.6`，与本地验证版本一致，避免 stable 漂移引入新弃用告警）→ `cd app && flutter pub get && flutter analyze && flutter test`。
  - `docker`：`docker build -t ai-knowledge:ci .`（验证 Dockerfile 可构建；不 push）。
- 触发：`push` 到 main / dev 与 `pull_request`；设置 job 超时（rust 60m、web 20m、flutter 30m、docker 45m）与 Docker buildx GHA 缓存，避免慢构建挂死。`concurrency` 仅对 PR 启用 `cancel-in-progress`，main / dev 的 push 运行保留作为发布证据；发布冻结期间不推送非阻塞改动，过期的 queued / in-progress run 手动取消以释放 runner；记录首次全绿 main run 链接到发布清单。
- 完成后配置 main 分支保护（branch protection）与 required checks（`rust` / `web` / `flutter` / `docker`），禁止红灯合并；记录首次远端全绿运行链接。

- [ ] **Step 1: 写工作流与 rustfmt 配置**

```bash
# rustfmt 使用仓库默认配置；基线已通过 cargo fmt --all -- --check
```

`.github/workflows/ci.yml` 按上面的 job 编写（MySQL service 加 healthcheck 选项：`--health-cmd="mysqladmin ping" --health-interval=5s --health-retries=20`；Qdrant 用 `docker run` 后 `curl -sf localhost:6333/collections` 等就绪）。在仓库根 `Cargo.toml` 不改动。

- [ ] **Step 2: 本地验证 CI 会跑的每条命令**

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL='redis://127.0.0.1:6379/15' AK_TEST_QDRANT_URL='http://127.0.0.1:6333' cargo test --workspace
cd admin/web && pnpm install --frozen-lockfile && pnpm test && pnpm build
cd ../../app && flutter pub get && flutter analyze && flutter test
cd .. && docker build -t ai-knowledge:ci .
```

Expected: 全部成功。若 clippy 暴露既有 admin 代码告警，只修复被本次改动引入或影响编译的，其他按现状 `#![allow]` 不扩大改动面；在 PR 说明里记录。

- [ ] **Step 3: 校验 YAML 并提交**

Run: `python3 -c "import yaml,sys; yaml.safe_load(open('.github/workflows/ci.yml')); print('yaml ok')"`
Expected: `yaml ok`。

```bash
git add .github/workflows/ci.yml
git commit -m "ci: add github actions pipeline for rust, web, flutter and docker"
```

---

### Task M4-9: 定时任务分布式互斥（多副本只执行一次）

**Files:**
- Create: `admin/src/jobs/lock.rs`（Redis 互斥锁：`try_job_lock(state, code, ttl_secs) -> Result<Option<JobLock>, ApiError>`；`JobLock::release()` 用 Lua / WATCH 比较 token 后 DEL）
- Modify: `admin/src/jobs/mod.rs`（调度循环在触发每个 job 前拿锁；拿不到跳过；锁 TTL 取该 job 间隔或兜底 60s，任务结束提前释放）
- Modify: `admin/src/config.rs`、`admin/conf/app.conf.example`（新增 `[job] distributed_lock = true`；false 时保持原行为）
- Modify: `admin/src/state.rs`（如需要暴露锁 helper 所需 Redis）
- Create: `admin/tests/platform_job_lock_test.rs`

**Interfaces:**
- Consumes: `AppState::redis()`（M1-2）、既有 jobs 调度注册表与 `job_log`。
- Produces:
  - `jobs::lock::{JobLock, try_job_lock}`：键 `{prefix}lock:job:{code}`，`SET key token NX EX ttl`；成功返回带 token 的 `JobLock`（Drop 时尽力释放 / 显式 `release().await`）；失败返回 `Ok(None)`。
  - 调度循环（`jobs/mod.rs`）：`distributed_lock = true` 且 Redis 可用时 → 每个调度 tick 对每个到期 job 先 `try_job_lock`，拿到才执行并在结束时 `release`；拿不到锁 → 跳过该 job 本次（不写 `job_log`）。Redis 不可用（单机 / 未配置）→ `tracing::warn!` 并本地继续执行（保持现有单机行为与既有测试兼容）。
  - 手动触发 `POST /api/v1/jobs/{id}/run` **不**走该锁（保留既有「同 job 运行中拒绝」的保护）。

- [ ] **Step 1: 写失败的集成/单元测试 `platform_job_lock_test.rs`**

- 守卫：`AK_TEST_REDIS_URL` 未设置则跳过 Redis 相关用例。
- 用例：
  1. `try_job_lock(null_state, "log_retention", 60)` 第一次 `Some`，同 key 立即第二次 `None`；第一次 `release()` 后可再次 `Some`。
  2. 两个不同 code（`log_retention` 与 `db_backup`）互不阻塞。
  3. 用两个 `start_server` 进程共享同一 Redis 配置：手动把某内置任务间隔调为 1 秒、等两个调度周期，`job_log` 中该任务每个周期最多 1 条（若跨进程调度时序难稳定，可退化为对锁 helper 的并发 `tokio::join!` 测试 + 文档里的双进程手动验收步骤）。
  4. `distributed_lock = false`（`start_server_conf` patch）时行为与现状一致（既有 jobs 测试全绿）。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p bee_admin --test platform_job_lock_test`
Expected: 编译/断言失败。

- [ ] **Step 3: 实现 `jobs/lock.rs` 并接入调度循环**

- 锁 TTL：`job.interval_secs().max(60)`（或任务预计执行上限），任务结束无论成功失败都释放；进程崩溃时靠 TTL 过期恢复。
- 不改动既有 job 的注册方式与执行函数签名；只在调度触发处加锁。
- 在 `docs/deploy.md` 分布式章节注明：多副本下定时任务依赖 Redis 锁；Redis 不可用时 `distributed_lock=true` 的副本会降级本地执行（多副本可能重复），因此分布式部署必须保证 Redis 高可用。

- [ ] **Step 4: 跑测试确认通过 + 既有 jobs 测试回归**

Run: 同上 + `cargo test -p bee_admin --test api_job_gate_test` + `cargo test -p bee_admin`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/src/jobs admin/src/config.rs admin/conf/app.conf.example admin/tests/platform_job_lock_test.rs
git commit -m "feat: add distributed lock for scheduled jobs across replicas"
```

---

### Task M4-10: RAG 质量评测与回归基线

**Files:**
- Create: `scripts/rag-eval/README.md`、`scripts/rag-eval/eval.mjs`（或 `eval.py`，按本机可用运行时二选一）
- Create: `scripts/rag-eval/golden.sample.jsonl`（不含真实业务数据 / 密钥的示例集）
- Create: `docs/rag-eval.md`
- Modify: `docs/README.md`（文档索引登记）

**Interfaces:**
- Consumes: 运行中的单机环境（M4-3）与 M3-5/M3-7/M3-8 的检索、问答、总结接口；mock provider（V11-M-11 或测试内 mock）用于 CI 确定性回归；真实模型通过 env 传入（`BASE_URL`、`USERNAME`、`PASSWORD`、`KB_ID`、`CHAT_MODEL`）。
- Produces:
  - 评测集 JSONL 每行至少包含 `question`、`kb_ids`、`expected_doc_ids` / `expected_chunk_ids`（可空）、`reference_answer`（可空）、`must_refuse`（bool）、`tags`；支持按标签筛选子集。
  - 指标与报告：检索 Recall@k / MRR、引用命中率（回答 citations 是否落在期望文档 / 片段）、引用准确率（`[n]` 是否存在于本次 citations，复用 V11-F-15 规则）、无依据 / 应拒答时的拒答率、平均延迟（检索 / 首 token / 总耗时）、token 与估算成本；输出 JSON 报告 + 可读 Markdown 摘要到 `--out` 指定目录（默认临时目录）。
  - 阈值检查（初始默认值，可在 `docs/rag-eval.md` 按基线调整并记录）：`--fail-under-recall 0.85`（Recall@5）、`--fail-under-mrr 0.70`、`--fail-under-citation 0.98`（引用合法率）、`--fail-under-refusal 0.90`（`must_refuse` 集拒答率）；p95 检索耗时 ≤ 800ms（与 M4-6 对齐），问答延迟与 token 成本必须写入报告并与基线对比；阈值未达标非零退出；CI job 使用 mock provider + 固定示例集做确定性回归（不访问外网、不需要真实 key）。
  - 文档说明如何构建业务评测集、如何跑基线、结果如何归档与对比、禁止把真实密钥 / 敏感文档提交入库。

- [ ] **Step 1: 写评测脚本与示例集**

- 脚本读取 JSONL，调用既有接口（检索测试 / 问答非流式或 SSE 解析 / 总结），汇总指标并写报告；网络错误 / 超时记为失败样本且不丢弃其余结果。
- 示例集覆盖：可回答（命中指定文档）、无命中应拒答、跨文档多跳、带标签过滤（如启用）、引用校验边界；数据使用仓库内示例文档或 mock 响应，不包含真实客户数据。

- [ ] **Step 2: 本地跑通并记录基线**

```bash
# 使用已启动的单机环境与测试账号
node scripts/rag-eval/eval.mjs --base-url http://127.0.0.1:8081 --dataset scripts/rag-eval/golden.sample.jsonl --out /tmp/rag-eval
```

Expected: 生成 JSON + Markdown 报告；阈值未达标时进程退出码非零；记录命令与结果格式（数字须来自实际运行，不编造）。

- [ ] **Step 3: 接入 CI 与文档**

- 在 M4-8 的 CI `rust` 或独立 job 中增加 mock provider 模式评测（可先作为非阻断基线步骤，稳定后再开启 `--fail-under`）。
- `docs/rag-eval.md` 写明指标定义、评测集维护流程（badcase 回流）、基线对比方法与隐私要求。

- [ ] **Step 4: Commit**

```bash
git add scripts/rag-eval docs/rag-eval.md docs/README.md
git commit -m "test: add RAG quality evaluation and regression baseline"
```

---

### Task M4-11: 数据库连接池、查询超时与死锁重试

**Files:**
- Modify: `admin/src/config.rs`（`[db] acquire_timeout_ms` / `query_timeout_ms` / `deadlock_retry` 等可选配置；`max_connections` 已于 v1.3.2 落地）、`admin/src/main.rs`
- Create: `admin/src/db_ext.rs`（或扩展现有 relations 辅助）：`with_deadlock_retry`（MySQL 1213 / 1205 最多 2 次带抖动重试，仅用于幂等事务）、`map_pool_error`（池耗尽 / 连接超时 → 503 `common.dependency_unavailable`，不返回 SQL / 连接串）
- Modify: 事务热点入口（`admin/src/job_queue.rs`、`admin/src/retention.rs`、`admin/src/api/v1/app/` 下需要事务的写路径）改为使用重试/错误映射 helper
- Modify: `docs/operations.md`（配置与故障处理）；`admin/conf/app.conf.example`、`deploy/app.conf.template`
- Create/Modify: `admin/src/metrics.rs`（连接池上限 / 等待超时计数等基础指标，若依赖能力不支持则记录可观测替代）

**Interfaces:**
- Consumes: `bee_orm::pool::mysql::Pool`（M1-1；`Pool::connect(dsn, max_size)` / `GET_CONN_TIMEOUT` 30s）、`AppState`、现有错误信封。
- Produces:
  - `[db] max_connections`（已实现，默认 10，必须 > 0）、`acquire_timeout_ms`（默认 30000，通过封装 `Pool::get()` 的超时实现）、`query_timeout_ms`（默认 30000，作为会话 `max_execution_time` 或在受支持层设置；0 = 不限）、`deadlock_retry`（默认 true）；默认值写入配置示例与 `docs/operations.md`。
  - `with_deadlock_retry` 与 `map_pool_error`：死锁 / 锁等待超时重试不超过 2 次并带随机退避；事务必须可重入；池耗尽 / 获取超时返回 503 `common.dependency_unavailable`（不泄露连接串、SQL 或内部栈），并记录结构化日志但脱敏。
  - 关键写入路径（任务入队 / 重试、清理任务、分块 / 文档写入、用量记账）的错误映射与重试覆盖；连接池占用 / 超时指标或结构化日志可观测。

- [ ] **Step 1: 写失败测试**

1. 单测模拟 MySQL 1213 / 1205 错误两次后成功 → `with_deadlock_retry` 返回成功；三次均失败 → 返回原始错误且尝试次数正确。
2. 池耗尽 / 获取超时 → 返回 503 `common.dependency_unavailable` 且响应不含 DSN / SQL；服务继续可用。
3. 配置测试：`acquire_timeout_ms`、`query_timeout_ms`、`deadlock_retry` 默认值与非法值（负数 / 非数字）拒绝启动。
4. 并发回归：并发删除 / 重建 / 配额预占场景无连接泄漏，池归还正常。

- [ ] **Step 2: 实现配置、错误映射与重试 helper**

- 评估 `bee_orm::pool::mysql::Pool` 是否暴露超时 / 指标；不暴露时在 admin 层封装（`Pool::get()` 外层 timeout；会话超时可通过连接初始化设置，无法设置时文档明确并记录为限制），不修改第三方 crate 语义。
- 只在幂等 / 可重入事务上开启死锁重试；写 helper 注释说明边界。

- [ ] **Step 3: 回归与压测验收**

```bash
cargo test -p bee_admin --bin bee_admin
cargo test -p bee_admin --test api_operations_test
```

Expected: 单测与既有集成测试通过；并发压测下无未归还连接；日志与响应无敏感连接信息。

- [ ] **Step 4: Commit**

```bash
git add admin/src admin/conf deploy docs/operations.md
git commit -m "fix: harden database pool timeouts, deadlock retry and error mapping"
```

---

### Task M4-12: 端到端（E2E）关键路径回归

**Files:**
- Create: `e2e/admin/`（Playwright 配置与用例：`playwright.config.ts`、`tests/*.spec.ts`）
- Create: `app/integration_test/`（Flutter integration_test 关键路径）
- Modify: `admin/web/package.json`（加入 E2E 脚本与 devDependencies，后续任务才安装依赖）
- Modify: `.github/workflows/ci.yml`（M4-8 产出，加入 E2E job 或夜间 job）
- Create: `docs/e2e.md`（运行方式、环境准备、失败产物与维护约定）

**Interfaces:**
- Consumes: 单机 compose（M4-3）或测试环境；管理后台登录、模型管理、租户 / 平台用户、知识库 / 文档 / 分块、任务 / 用量 / 仪表盘页面（M3-10）；Flutter 注册 / 登录、组织、知识库、提交、检索测试、聊天 / 总结（M3-11）；mock 模型提供方（M3 测试 mock 或 V11-M-11）。
- Produces:
  - **管理后台 Playwright 回归**：登录 → 新建 / 测试供应商与模型（用测试 mock provider，不访问外网）→ 租户 / 平台用户列表与禁用 / 恢复 → 知识库 / 文档 / 分块查看 → 任务队列 / 用量 / 仪表盘页面；断言统一信封错误提示、权限码控制（无权限按钮/页面不可见）与关键响应不含明文密钥。
  - **Flutter integration_test**：注册 / 登录 → 建库 → 提交笔记 / QA / 小文件 → 等待 mock worker 完成 → 检索测试 → 聊天流式回答与引用展示 → 文档总结 → 会话历史与退出登录；使用 `integration_test` + `flutter test integration_test`（Linux/macOS runner 或 Android 模拟器按环境二选一，文档写明）。
  - CI：E2E 在独立 job 或 nightly 运行；失败保存截图 / 日志 / 请求记录（trace）并返回非零退出；对外部模型、SMTP、对象存储的依赖全部使用本地 mock / 临时目录，不读取真实密钥。
  - 发布门禁：`M4-7` 发布前必须通过管理后台关键链路 E2E；Flutter integration 至少通过注册 → 建库 → 入库 → 检索 → 问答主链（或记录环境不支持的原因为已知限制）。

- [ ] **Step 1: 准备测试环境与数据隔离**

- 提供 `e2e` 专用 compose profile 或测试脚本：使用独立数据库 / Redis db / Qdrant collection，启动前清空测试数据；mock provider 返回确定性向量与 SSE 回答；测试账号 fixture 幂等创建。

- [ ] **Step 2: 编写 Playwright 用例**

- 覆盖登录失败 / 锁定提示（验证码可配关闭）、模型管理 CRUD 与连通性测试（mock）、租户 / 平台用户列表与状态切换、知识库 / 文档 / 分块页面、任务队列与用量页；测试使用角色权限账号验证 403 页面与按钮隐藏。
- 选择器优先 `data-testid` 或可访问名称，避免依赖脆弱 CSS；截图与 trace 仅保存在 CI 临时产物，不入库。

- [ ] **Step 3: 编写 Flutter integration_test**

- 以 mock 模型与本地测试对象存储跑通主链；断言 SSE 引用卡片、停止生成、错误提示、统一 loading / 防重复提交与退出登录清理本地 token；不依赖外网。

- [ ] **Step 4: 接入 CI 并验证**

```bash
cd e2e/admin && pnpm install --frozen-lockfile && pnpm exec playwright install --with-deps chromium && pnpm test
cd app && flutter test integration_test
```

Expected: 关键用例通过；故意破坏一个断言时非零退出并保留失败产物；文档记录环境限制。

- [ ] **Step 5: Commit**

```bash
git add e2e app/integration_test admin/web/package.json docs/e2e.md .github/workflows/ci.yml
git commit -m "test: add admin and Flutter E2E regression suites"
```

---

### Task M4-13: 发布自动化流水线

**Files:**
- Create: `scripts/release.sh`（本地 / CI 共用的发布入口，默认干跑）
- Create/Modify: `.github/workflows/release.yml`（tag 触发或手动触发；构建镜像、生成校验和、创建/更新 GitHub Release）
- Modify: `admin/build.rs` / `Dockerfile` 版本注入保持 `APP_VERSION` / `BRA_VERSION` 一致
- Create: `CHANGELOG.md`（由发布脚本按约定生成或校正；已有模板则更新）
- Modify: `docs/release-checklist.md`（M4-7 产出）与 `deploy/README.md`

**Interfaces:**
- Consumes: `M4-7` 发布检查清单与 `M4-8` CI；镜像构建（`Dockerfile`、`admin/web/Dockerfile`）；版本号约定（v1.4.0 为 v1 GA，之后按 milestone / patch）。
- Produces:
  - `scripts/release.sh [--dry-run] [--version vX.Y.Z] [--skip-tests]`：
    - 校验工作区干净、分支与 tag 不存在、版本号格式合法、`APP_VERSION` 与 `admin/web/package.json` 等版本字段一致；
    - 默认先跑发布检查（或要求 CI 全绿信号）并在 `--dry-run` 下只输出将对 CHANGELOG / tag / release 做什么，不写文件、不推远端；
    - 正式执行时生成 / 更新 `CHANGELOG.md`、创建附注 tag、构建或触发镜像构建、生成 `sha256sum` 校验清单、调用 `gh release create`（支持 `--draft` / `--prerelease`），并打印可回滚步骤；
    - 不把任何 token / 密钥写入日志或产物。
  - GitHub Actions `release.yml`：支持 `workflow_dispatch`（version / draft）与 tag push；执行测试门禁、多架构或单架构镜像构建、校验和、GitHub Release 附件；使用最小权限 `contents: write` / packages 权限并固定 action 版本。
  - **发布内容物**：面向用户的发布说明（新增 / 升级 / 已知问题 / 破坏性变更）、快速开始与演示链接、站点 releases / 文档版本一致性检查、社区公告草稿；随发布流程产出并与 M4-5 文档同步。

- [ ] **Step 1: 实现 release.sh 与干跑验证**

- 以参数化 `--version v1.4.0` 运行 `--dry-run`，断言不修改工作区、不创建 tag；版本格式非法 / 工作区脏 / tag 已存在时非零退出并给出清晰错误。
- 用临时 git 仓库 fixture（或 shell 单测）验证 CHANGELOG 生成、校验和输出与回滚提示。

- [ ] **Step 2: 实现 release workflow 与权限收敛**

- workflow 中 `permissions` 仅保留 `contents: write`（如需推镜像则 `packages: write`）；所有 action 固定版本/commit；echo 与日志不打印 secrets；发布前跑 `M4-8` 的 CI 门禁。
- 在 README / docs 写明发布步骤、权限要求、私有仓库或自定义 registry 的配置方式。

- [ ] **Step 3: 验证**

```bash
bash -n scripts/release.sh
./scripts/release.sh --dry-run --version v1.4.0
python3 -c "import yaml; yaml.safe_load(open('.github/workflows/release.yml')); print('workflow yaml ok')"
```

Expected: 干跑输出完整发布计划且工作区无变化；YAML 合法；文档与 `docs/release-checklist.md` 一致。

- [ ] **Step 4: Commit**

```bash
git add scripts/release.sh .github/workflows/release.yml CHANGELOG.md docs/release-checklist.md deploy/README.md
git commit -m "chore: add automated release pipeline and verification"
```

---

### Task M4-14: 小范围 Beta 试点与反馈闭环

**Files:**
- Create: `docs/beta-program.md`（试点目标、招募标准、反馈渠道、隐私与数据处理约定、退出标准）
- Create: `docs/beta-feedback-template.md`（反馈记录与分级模板）
- Modify: `docs/README.md`、站点 `releases.html` / 文档索引（试点公告与已知问题链接）

**Interfaces:**
- Consumes: 可用的单机环境（M4-3）、RAG 评测基线（M4-10）、E2E 主链（M4-12）、管理后台与 Flutter 主要页面（M3-10 / M3-11）、产品漏斗埋点（V11-K-09，若已交付则用于统计，否则用人工汇总）与发布流程（M4-13）。
- Produces:
  - **试点范围**：招募 5～10 个设计伙伴 / 内部团队，覆盖个人知识库与企业知识库两类场景；明确 onboarding 流程、负责人、环境隔离（独立测试库 / 独立部署）、数据保密与退出数据删除方式。
  - **反馈闭环**：统一反馈入口（issue 模板 / 表单 / 邮件），按 P0（阻断）/ P1 / P2 分级，记录复现步骤与影响范围；每周 triage，P0 24 小时内响应、P1 3 个工作日内给出计划；反馈进入 `gap-review` 或任务跟踪，不直接口头承诺。
  - **成功与退出标准（建议，可按团队调整并写入 beta-program）**：≥5 个试点组织完成 onboarding；≥20 次真实文档入库并进入 ready；≥50 次问答且引用可核对；M4-10 基线达标；无未解决 P0；核心路径 E2E 通过；形成一份试点报告（问题分类、Top 反馈、修复计划、是否建议 GA）。
  - **隐私与安全**：试点数据不进入生产库，不收集用户原文用于训练；反馈附件脱敏；退出时按 V11-A-04 / V11-N-08 口径清理；发布报告不包含客户可识别信息。

- [ ] **Step 1: 编写 Beta 计划、反馈模板与招募名单**

- 试点招募在可用构建（M4-3）就绪后尽早启动，不等其余开发全部完成；明确试点时间窗、参与角色、环境准备、反馈渠道、退出标准与数据清理步骤；选择 5～10 个试点对象并记录同意范围。

- [ ] **Step 2: 执行试点与每周 Triage**

- 记录 onboarding 阻塞、入库失败、检索 / 回答质量、引用准确性、性能与费用问题；每个问题有分级、负责人、状态与去向（任务 ID 或明确不处理原因）。

- [ ] **Step 3: 输出试点报告与 GA 决策**

- 输出 `docs/beta-program.md` 要求的报告摘要：关键指标（结合 M4-10 / 漏斗）、Top 5 问题与修复状态、P0/P1 清零情况、是否进入 v1.4.0 GA 的建议；更新已知问题与发布说明。

- [ ] **Step 4: Commit**

```bash
git add docs/beta-program.md docs/beta-feedback-template.md docs/README.md
git commit -m "docs: add beta pilot program, feedback loop and GA decision record"
```
