# ai-knowledge 业务请求周期

> 日期：2026-12-21 · 更新：2026-12-28 · 状态：M1、M2 与模型管理已实现（当前版本 v1.3.6）；M3 剩余、M4 为规划
> 配套：[项目架构](architecture.md) · [技术架构](technical-architecture.md) · [功能说明](features.md)

本文档按「一次业务请求从客户端到落库返回」的顺序，说明平台的主要请求周期。每张图对应一条主链路，文字部分补充失败分支与边界。

| # | 请求周期 | 入口 | 图 |
|---|---|---|---|
| 1 | 注册 / 登录 / 鉴权 | Flutter / 管理后台 | [request-auth.svg](diagrams/request-auth.svg) |
| 2 | 组织与成员（邀请码） | Flutter | 见 §4（文字） |
| 3 | 知识提交与入库（异步） | Flutter / 管理后台 | [request-ingest.svg](diagrams/request-ingest.svg) |
| 4 | 检索测试 | Flutter / 管理后台 | [request-retrieval-test.svg](diagrams/request-retrieval-test.svg) |
| 5 | 问答（SSE 流式） | Flutter | [request-chat.svg](diagrams/request-chat.svg) |
| 6 | 总结（同步与异步） | Flutter | [request-summary.svg](diagrams/request-summary.svg) |
| 7 | 管理后台请求（RBAC） | React 管理后台 | [request-admin.svg](diagrams/request-admin.svg) |

## 1. 通用约定

- **响应信封**：所有 JSON 接口返回 `{code, msg, data}`；`code = 0` 成功，错误时 `code = HTTP 状态码`、`data = null`，并带稳定业务错误码 `err`（+ 参数 `args`），前端据 `err` 查文案。
- **对外 ID**：出入 JSON 的 id 一律是 hashids 短串（`hid.rs`），库内是 i64 雪花；非法 / 解不出 → 400。
- **认证**：`Authorization: Bearer <JWT>`；平台用户与管理后台管理员是两套身份、两套令牌，互不通用。
- **租户隔离**：所有知识相关查询强制 `org_id` 过滤；Qdrant 检索带 `org_id / kb_id / enabled` payload 过滤。
- **限流点**：验证码、注册、登录、上传、问答、总结、检索测试分别限流（security-rust Throttle，Redis 共享存储）；限流命中 → 429。
- **SSE**：问答与同步总结使用 `text/event-stream`；事件建议 `{type: delta | citation | done | error, ...}`；nginx 对流式响应关闭缓冲并设置长连接超时。

## 2. 注册 / 登录 / 鉴权

![注册登录鉴权请求周期](diagrams/request-auth.svg)

1. Flutter 请求图形验证码 → 服务端用 poster-rust 生成题目（点击 / 旋转 / 滑块随机切）与答案，答案存 Redis（TTL 300s），返回 `captcha_id` + 题目图；Flutter 按题目类型渲染滑块 / 旋转 / 点击交互；该接口本身限流。
2. Flutter 提交 `/api/v1/app/auth/register` 或 `/api/v1/app/auth/login`：用户名、密码、验证码答案。
3. 服务端：验证码校验（一次性）→ security-rust Throttle 限流 → 查 `erik_user_account`。
4. 注册：argon2id 哈希 + 插入用户 + 创建个人组织（事务）；登录：argon2id 校验，失败计数 / 锁定。
5. 签发 JWT（jwt-rust，含 uid + `token_version`，exp 7 天），返回 token 与用户信息；Flutter 存 flutter_secure_storage。
6. 后续请求：Auth 提取器校验签名 / `ver` / 账号状态（带缓存）→ 注入用户与组织上下文。

**失败分支**：验证码错误 / 过期 400；限流 429；密码错误按策略锁定；token 无效、过期或 `ver` 过期 401（重新登录）；改密、禁用、登出 → `token_version + 1`，旧令牌立即失效。

## 3. 组织与成员（邀请码）

1. 注册 → 自动获得个人组织（`kind = personal`，角色 owner）。
2. 创建企业组织：`POST /api/v1/app/orgs`（`kind = enterprise`）→ 创建者为 owner。
3. 生成邀请码：owner / admin → `POST /api/v1/app/orgs/{id}/invites`（角色、有效期）→ 返回邀请码；可撤销。
4. 加入：用户在 Flutter 输入邀请码 → `POST /api/v1/app/orgs/join` → 校验有效期与使用限制 → 创建 `erik_org_member`。
5. 组织切换：客户端携带所选 `org` 上下文（校验成员身份与角色）；所有知识查询按该 org 隔离。
6. 角色能力：owner / admin 可管理成员、邀请码、知识库，并可经组织 API 设置默认模型与检索参数（客户端 / 管理后台界面尚未提供）；member 可提交知识、问答、总结。

## 4. 知识提交与入库

![知识提交与入库请求周期](diagrams/request-ingest.svg)

**提交方式**：

- **文件上传**：aetherupload-rust 协议 2.0 —— 初始化 → 分片追加 → 完成；支持断线续传与 MD5 秒传（同内容跳过传输）、MIME 魔数校验、大小 / 扩展名白名单。Flutter 端实现 Dart 分片客户端；完成后由 server 登记文档并入队。
- **网页 URL**：server 抓取（SSRF 防护：封私网 / 链路本地地址、DNS 解析后复查并把连接固定到已校验 IP 以防 DNS 重绑定、不跟随重定向）→ 正文抽取 → 转 Markdown → 作为文档入队。
- **问答对**：问题（≤ 2000 字符）+ 答案（≤ 20000 字符）直接成为一个块（QA 模式），仍走统一状态机；超限返回 400。
- **笔记**：Markdown / 纯文本（≤ 100000 字符），按分块策略切块；超限返回 400。

**同步部分（server，M2 已实现）**：鉴权 + org 校验（读要求成员，写要求 owner / admin）→ 同一 KB 内按 content MD5 查重（重复 409 `kb.duplicate_document`）→ 写 `erik_kb_document(status=0)`、原件落对象存储（`{storage_dir}/kb/...`，MD5 命名）→ 写 `erik_kb_job(status=0)` 并 XADD 入队 Redis Streams（幂等键 = 文档版本）→ 返回 doc id。文件经由两条上传接口：`POST /api/v1/app/kb-upload/preprocess`（预检 / 秒传判断）与 `POST /api/v1/app/kb-upload/chunk`（1 MB 分片追加，每条都校验 `kb_id` 成员身份，单文件上限 50 MB、扩展名白名单）；上传只落盘不入库，再调 `POST /api/v1/app/kbs/{kb_id}/documents`（`source_type=file` + `saved_path`）登记并入队。URL 提交在同步阶段抓取（SSRF 防护，2 MB / 10 s 上限）并抽取 Markdown 写解析产物；QA / 笔记直接建文档。入队或入库失败时回滚文档状态并清理无引用对象（`content_md5` 全局引用计数）。

**异步部分（ai_worker，M2 已实现）**：

1. 消费任务 → 校验文档 `version` / 状态 → 查 `erik_parse_cache(org_id, content_md5)`：同组织同内容已解析过则复用解析产物；否则纯 Rust 解析器解析为规范化 Markdown / 结构块并写 `erik_parse_cache`。
2. 分块（结构感知 / QA；表格整表保留、超长按行重复表头）→ 校验文档上限（分块数 / 总 token）→ 写 MySQL `erik_kb_chunk`（真源）。
3. 批量 embedding（单批 32 条；`{prefix}emb:{model_id}:{context_length}:{content_hash}` Redis 缓存 TTL 7 天；成功提交后写 `erik_usage_daily` / `erik_usage_log`）→ 写 Qdrant（collection `emb_{model_id}`，dense + sparse + payload）。
4. 更新 `erik_kb_document`：`status=3`（ready）、`chunk_count`、`token_count`；`Fatal` 错误 → `status=4`（failed）+ 可读原因（重试耗尽的死信任务同样失败文档）。

**失败与边界**：扫描件 PDF 解析不到文本 → 失败原因「需要 OCR，v1 不支持」；`Retry` 错误按 `[queue] retry_backoff_secs`（5 / 30 / 120 秒）退避重投，超过 `max_retries` 进死信；锁被占用时排队的同名任务 5 秒后延迟重投；running 超时任务由回收扫描（`reclaim_idle_ms`）重置（v1.3.6 起回收不阻塞主循环，跳过仍在心跳窗口内 / 延迟重投中的任务；worker 启动校验 `heartbeat_secs > 0`、心跳毫秒数 < 600s 锁 TTL、`reclaim_idle_ms > heartbeat*1000`；收到 SIGTERM 优雅退出）。文档失败可重试（`POST /api/v1/app/documents/{doc_id}/retry`）或重建索引（`POST /api/v1/app/documents/{doc_id}/reindex`）；分块编辑（`PUT /api/v1/app/chunks/{chunk_id}`，带 `expected_content_hash` 并发保护）/ 新增（`POST /api/v1/app/documents/{doc_id}/chunks`）/ 启停（`PUT /api/v1/app/chunks/{chunk_id}/enabled`，Qdrant collection 不存在按成功处理）/ 删除（`DELETE /api/v1/app/chunks/{chunk_id}`）→ 单块重嵌入（重读分块并校验 `content_hash`）或清点；删除文档 → 删分块与向量，无其他引用时清解析产物与原件。

## 5. 检索测试

![检索测试请求周期](diagrams/request-retrieval-test.svg)

**M2 已实现** `POST /api/v1/app/kbs/{kb_id}/retrieve-test`：组织成员在知识库里输入 query → 鉴权 + org / KB 成员校验 → 组织默认检索配置叠加请求 `top_k`（≤100）/ `config_override` 并校验 → 按 KB 嵌入模型 embedding → Qdrant 混合检索（dense + sparse，filter org_id / kb_id / enabled）→ RRF 融合（`rrf_k` / 权重 / 阈值）→ 截断 top-k → MySQL 取启用片段正文与文档标题 → 返回片段、分数、来源文档（hashids id）与 embed / search / fetch / total 耗时。

**边界**：只读接口，不写 Qdrant / MySQL；不调用 chat 模型、不计 token 配额、不落会话记录；无命中时返回空列表；当前检索测试尚未接入查询改写与 rerank（随 M3 剩余里程碑），与正式问答共用 `ai_core` 的稀疏编码 / RRF / 检索配置。

## 6. 问答（SSE 流式，M3 规划）

![问答请求周期](diagrams/request-chat.svg)

1. Flutter 向 `/api/v1/app/chat/sessions/{id}/messages` 发起请求（`Accept: text/event-stream`）。
2. server：JWT + org 校验 → 配额 / 限流检查（org 月 token 上限；超额拒绝）。
3. （可选）查询改写 / 多查询（走 chat 模型，请求级开关）。
4. 按选中 KB 的嵌入模型分组，每组的模型各算一次查询向量（embedding）。
5. Qdrant 混合检索：dense + sparse 两路，带 filter（org_id / kb_id / enabled）→ 候选 `chunk_id` 与分数。
6. 按 `chunk_id` 批量回 MySQL 取 `erik_kb_chunk` 正文（只取 `enabled`）。
7. RRF 融合 →（若启用）rerank 模型 → top-k + 上下文 token 预算裁剪；无命中进入兜底。
8. 组装上下文（引用编号 [1][2] + 不可信内容隔离）→ 经 `ai_llm` 调 chat 模型流式生成。
9. `ai_llm` 转发上游流式（OpenAI 兼容 / Anthropic / Ollama），带超时与取消。
10. 通过 SSE 推送 `delta`（增量文本）→ `citation`（引用列表）→ `done`（结束）；用户可随时停止生成。
11. 落库 `chat_message`（content、citations、model、tokens、status）。
12. 用量计数 + 配额扣减 → 落 `erik_usage_daily`。

**失败分支**：上游失败 / 超时 / 用户取消 → SSE `error`（不记完成、不按失败调用计费）；配额不足 → 请求阶段直接拒绝；无命中 → 默认回答「知识库中没有找到相关内容」，或（知识库允许时）用通用模型回答并标注「非知识库内容」。

## 7. 总结（同步与异步，M3 规划）

![总结请求周期](diagrams/request-summary.svg)

1. Flutter 发起总结（选文档或知识库）→ 鉴权 / 配额检查 → 判断估计 token 能否放进上下文预算。
2. **同步路径（能放进上下文）**：单次生成，SSE 流式返回总结 + 引用；同时写 `summary_task(status=done, result_content, citations)` 以便「总结记录」回看；失败通过 SSE `error` 返回。
3. **异步路径（大文档 / 多文档 map-reduce）**：写 `summary_task(status=pending)` → 入队 Redis Streams → API 立即返回 `task_id`；Flutter 轮询 `GET /api/v1/app/summaries/{id}`。
4. `ai_worker`：map 阶段按分块并发总结（并发上限、逐次记 token 用量）→ reduce 阶段汇总为最终总结 + citations → 写 `summary_task(status=done, progress=100, result_content)`。
5. Flutter 轮询到 done 展示结果，并在「总结记录」可回看；failed → 看错误原因、可重试。

**边界**：两条路径都写 `summary_task`；异步结果由客户端轮询，不做跨实例推送（断线重连只需重新轮询）；主题总结走「检索 + 生成」，与问答同一链路（同步 SSE）。

## 8. 管理后台请求（RBAC）

![管理后台请求周期](diagrams/request-admin.svg)

React 管理后台 → nginx（`/api/` 反代、透传 `X-Real-IP`）→ bee_router → security_scan 中间件（URL 原文 + 解码、头、JSON ≤64KB；默认只报告并记审计，high / critical 且开启拦截时 403）→ Auth 提取器（校验 JWT、`token_version`、账号状态，查管理员 / 角色 / 权限码；无效 401）→ handler 先 `require(权限码)`（缺权限 403，不查库）→ `bee_orm` QuerySet + 数据权限条件 → MySQL → 统一信封返回 → 有副作用的操作写入操作日志（变更摘要）。

**说明**：管理后台跨租户查看与管理知识库、租户、模型、任务、用量（当前 Web 已提供系统管理页面与模型管理 `/kb/model`；租户 / 平台用户 / 知识库 / 用量运营页面尚未提供，租户与平台用户 API 已就绪）；平台用户 API（`/api/v1/app/...`）也走同一套 security_scan 与 Auth 基础能力，但身份与权限模型分开。模型 `api_key` 加密存储，管理端只回掩码。

**已实现的管理能力**：管理后台租户 / 平台用户 API（M1）；平台知识库 / 文档 / 分块 / 检索测试 API（`/api/v1/app/...`）；模型供应商 / 模型管理 API 与后台 `/kb/model` 页面（v1.3.0，权限码 `kb:model:list/add/edit/remove/test`）；内置任务 `kb_requeue_stuck`（把卡在 queued 的 `erik_kb_job` 重新入队，默认每 60 秒）。

### 8.1 模型管理请求周期（v1.3.0）

1. React 管理后台 `/kb/model`（「供应商配置」/「模型列表」页签）→ nginx → Auth 提取器 → `kb:model:*` 权限码校验。
2. 供应商：`GET /api/v1/llm-providers/presets` 拉取国内外主流供应商预设（OpenAI / Anthropic / Gemini / DeepSeek / 通义千问 / 智谱 GLM / Kimi / 豆包 / MiniMax / 百度千帆 / 腾讯混元 / 硅基流动 / Ollama / vLLM 等）；`POST/PUT /api/v1/llm-providers` 校验名称、类型（`openai_compatible` / `anthropic` / `ollama`）、http(s) 地址（v1.3.6 起拒绝链路本地 / 云元数据 / 未指定 / 组播目标，回环与私网地址保留用于 Ollama / 自建模型）、限流 RPS / 并发，API Key 缺省不改、空串清空、非空换新用 AES-256-GCM 落库，响应只回 `has_key` 与末四位掩码，审计只记 `api_key` 已变更；LLM 调用禁用重定向，错误信息不带上游响应正文摘要。
3. 模型：`POST/PUT /api/v1/llm-models` 校验供应商、模型名、类型（chat / embedding / rerank）、嵌入维度（1-8192）、上下文 / 输出上限，`is_default=1` 自动清除同类型其他默认；Anthropic 仅允许 chat；列表带知识库 / 组织引用计数。
4. 引用保护：被 `erik_knowledge_base.embedding_model_id` 或 `org.default_chat_model_id` 引用的模型，停用 / 删除 / 改供应商 / 改名 / 改类型 / 改维度返回 409 `llm.model_in_use`（带 `kb_count` / `org_count`）；供应商下仍有模型或引用时不可删除 / 停用（409 `llm.provider_in_use`）；未引用嵌入模型修改维度前检查旧 Qdrant 集合点数，非零返回 409 `llm.dimension_in_use`，零则删除旧集合。
5. 连通性测试：`POST /api/v1/llm-providers/{id}/test`（可选 `model_id`，缺省取该供应商首个启用模型）或 `POST /api/v1/llm-models/{id}/test` → 解密密钥组装 `ProviderConfig` → 15s 超时、0 重试网关 → chat 消费首个 SSE 事件 / embedding 探针 / rerank 探针 → 始终 200 返回 `{ok, latency_ms, message}` 并写审计。
6. 错误统一走 `{code, msg, data}` + 稳定 `err`（`llm.invalid_url`、`llm.invalid_kind`、`llm.invalid_dimension`、`llm.model_in_use` 等）；列表 / 详情绝不下发明文密钥。

### 8.2 备份、校验与保留任务（v1.3.1）

- 调度：server 内置定时任务循环按 `job.id ASC` 串行执行到期任务（`[job] enabled=true`），同一 code 使用 Redis 分布式互斥锁跨 server 实例互斥（多实例不重复执行；Redis 不可用时退回进程内互斥）；管理后台「定时任务」可手动触发（同样受该锁保护）、执行记录落 `job_log`。
- 备份：`db_backup` 跑 `mysqldump --single-transaction --no-tablespaces` 产出 `backup_<时间>.sql`（0600、`.part` 原子改名、空文件视为失败）并写 `.sha256`；`uploads_backup` 用 `tar --create --gzip` 打包 `upload_dir`（排除 `backups/`、`exports/`、`*.part`）写 `.sha256`；成功后按 `[backup] keep` 清理旧份，配置 `mirror_dir` 时复制并校验镜像副本。
- 校验：`backup_verify` 校验最新数据库/上传备份存在、非空、sha256 一致、年龄未超过 `verify_max_age_hours` 与镜像副本一致；失败写 `job_log` 并触发 Webhook 事件 `backup.failed`；Webhook 出站有意允许回环 / 私网目标（自托管 / 内网接收方），仅拦截链路本地 / 未指定地址，解析结果任一命中即拒绝；连接固定到已校验 IP，禁用重定向与环境变量代理，防 DNS 重绑定（网页 URL 抓取仍仅允许公网地址，测试 `[rag] allow_loopback_fetch` 除外）。
- 保留：`usage_log_clean` 按 `[usage] retain_days`（默认 180，0=永久）分批删 `erik_usage_log`；`kb_job_clean` 按 `[queue] job_retain_days`（默认 30）只删终态（2/3）`erik_kb_job`；`log_retention` 按 `[log] retain_days` 清日志。
- 表前缀：服务启动 `seed::migrate` 第一步执行 `rename_legacy_tables`，把旧无前缀表（36 张）RENAME 为 `erik_*` 后再建表/补列；新表与新 SQL 一律使用 `erik_` 前缀。

### 8.3 业务关停开关（v1.3.1 / v1.3.2）

- 入口门禁：`feature::gate_mw` 在 security_scan / 审计之前按路径与请求方法判定 `[features]`，命中即返回 503 `{err:"feature.disabled", args:{feature:"<开关名>"}}`；读接口与已存数据保留。
- 账号 / 登录 / 注册：`admin_login_enabled`（`POST /api/v1/auth/login`）、`platform_login_enabled`（`POST /api/v1/app/auth/login`）与 `platform_register_enabled`（`POST /api/v1/app/auth/register`，与 `registration_mode` 叠加）只拦新请求；`admin_non_super_enabled` 在 `Auth` 提取器校验，`platform_users_enabled` 在 `AppAuth` 提取器校验，已有 token 的后续请求立即 503；超级管理员不受 `admin_non_super_enabled` 影响。
- 单账号禁用仍走管理后台状态接口：`PUT /api/v1/admins/{id}/status`、`PUT /api/v1/app-users/{id}/status`。

## 9. 错误码与状态约定（概要）

| 场景 | HTTP / code | 说明 |
|---|---|---|
| 成功 | 200 / `{code:0}` | `data` 为业务数据 |
| 参数 / 无效 ID / 验证码错误 / 超长输入 | 400 | 带 `err` 业务错误码；问答对问题 > 2000 / 答案 > 20000、笔记 > 100000 字符 |
| 未登录 / 令牌失效 / `/metrics` 令牌错误 | 401 | 重新登录；配置 `/metrics` 令牌后抓取需带正确 `Authorization: Bearer` |
| 无权限 / 缺权限码 | 403 | 管理后台与平台接口各自校验 |
| 不存在 | 404 | |
| 限流 / 配额不足 | 429 | 验证码、登录、上传、问答等限流；org token 配额超额 |
| 上游模型失败 | 5xx 或 SSE `error` | 明确错误信息，不泄露内部细节，不计用量 |
| 文档处理失败 | 文档 `status=failed` | `error` 字段记录可读原因（如「需要 OCR」） |
