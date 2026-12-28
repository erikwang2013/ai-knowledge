# ai-knowledge 技术架构

> 日期：2026-12-21 · 更新：2026-12-28 · 状态：M1、M2 与模型管理已实现；v1.3.3 增加一键安装脚本与精简静态站点；v1.3.4 修复 SSRF DNS 重绑定、检索长度、worker 配置与管理后台/站点交互问题；v1.3.5 补齐 Flutter 交互式验证码与 API 接口域名运行时配置、Webhook IP 钉定、Redis 分布式任务锁、异步本地存储与内容长度上限；v1.3.6 加固安全与运维（LLM 供应商接口地址校验与禁用重定向、`/metrics` 可选 Bearer 令牌、部署脚本与锁文件加固），修复队列心跳校验、解析并发上限、用量记账、回收 / 到期任务认领、SIGTERM 优雅退出与重嵌入哈希校验（当前版本 v1.3.6）；M3 剩余、M4 为规划
> 配套：[项目架构](architecture.md) · [使用的技术说明](technology.md) · [业务请求周期](request-flows.md) · [设计文档](superpowers/specs/2026-12-21-ai-knowledge-platform-design.md)

![技术架构图](diagrams/technical-architecture.svg)

## 1. 技术栈总览

| 层 | 技术 |
|---|---|
| 语言 / 运行时 | Rust edition 2024，tokio |
| Web 框架 | bee_rust 1.6.2（bee_router / axum 0.8）；统一信封、错误码、审计、权限码沿用 bee-rust-admin |
| 关系库 | MySQL 8.4 + bee_orm（连接池 / QuerySet / 启动自动同步表结构）；`seed/schema.rs` 裸 DDL 建唯一键与索引 |
| 缓存 / 队列 | Redis 7（bee_cache / bee_kv 连接）+ Redis Streams |
| 向量检索 | Qdrant（每个嵌入模型一个 collection；dense + sparse + payload 过滤） |
| 对象存储 | 本地磁盘卷（单机默认）/ 自研 oss（S3 兼容，分布式，替代 MinIO）/ 云 S3 |
| 模型接入 | OpenAI 兼容 API、Anthropic、Ollama；统一经 `ai_llm` 网关 |
| 客户端 | Flutter 3.x（Android / iOS）；React 19 + Ant Design 6 管理后台（bee-rust-admin） |
| 部署 | Docker 多阶段镜像（server + worker 两入口）；docker compose 单机 / 分布式；nginx |
| 可选规模组件（v1.1，默认关闭） | 全文检索 Elasticsearch / OpenSearch（优先 `bee_search` 驱动，`keyword_backend = es` 启用）；分析型存储 ClickHouse（`[analytics]` 启用）；事件总线 NATS JetStream（`async-nats`，`[mq] driver = nats` 启用，默认 Redis Streams）；compose profile `search / analytics / mq` |

## 2. 进程与部署单元

| 单元 | 形态 | 说明 |
|---|---|---|
| `server` | `bee_admin` 二进制，多副本、无状态 | 管理后台 API（`/api/v1/...`，含 `/api/v1/llm-providers`、`/api/v1/llm-models` 模型管理）+ 平台用户 API（`/api/v1/app/...`：账号组织、知识库、文档、分块、检索测试；问答 SSE / 总结随 M3）；JWT 本地校验，无粘性会话 |
| `worker` | `ai_worker` 二进制，多副本 | 消费 Redis Streams：解析 → 分块 → 嵌入 → 索引（M2 已实现）；文档总结 map-reduce 随 M3。配置由 `AK_CONF` 指定（默认 `conf/app.conf`） |
| 管理前端 | 静态资源（由 nginx 提供） | `admin/web`（React 19 + AntD 6，Vite 8） |
| Flutter 客户端 | Android / iOS 应用 | 直接访问 `/api`（经 nginx / LB）；可在运行时配置并持久化 API 接口域名（服务器地址）；Android 发布构建要求 HTTPS（仅 debug / profile 清单允许本地明文），iOS 仅通过 ATS `NSAllowsLocalNetworking` 放行本地网络、不开启任意明文；生产部署应使用 HTTPS |
| 基础设施 | MySQL / Redis / Qdrant / 对象存储 | 单机由 compose 拉起；分布式外置集群（M4） |

> 单机 compose 当前启动 `mysql` / `redis` / `qdrant` / `server` / `web`；`ai_worker` 随同一镜像构建，但常驻 worker 服务计划在 M4-3 接入，M2 需手动启动（见 `deploy/README.md`）。

server 与 worker 使用**同一 Docker 镜像的两个入口**，共用 MySQL / Redis / Qdrant 与 `ai_*` 库 crate。

## 3. 模块与 crate 划分

| 模块 | 职责 | 依赖 |
|---|---|---|
| `admin/`（`bee_admin`） | bee-rust-admin 既有能力（RBAC、审计、配置、任务、附件、导出等）+ 新增平台 API；挂载平台用户路由（`api/v1/app`）与问答 SSE；编排 `ai_*` 库 | `ai_core` `ai_llm` `ai_index` `ai_store` `ai_worker`（队列） |
| `crates/ai_store` | 平台数据模型（bee_orm Model，admin 与 worker 共用）、新表建表 DDL、雪花发号 | 无内部依赖 |
| `crates/ai_core` | 纯领域库：解析器（PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV）、分块器、稀疏编码、RRF 融合、检索配置（M2 已实现）；上下文组装、提示词模板、引用类型随 M3；无 IO 逻辑放这里以便单测 | 无内部依赖 |
| `crates/ai_llm` | 模型供应商网关：chat 流式 SSE、embedding 批量、rerank（已实现，OpenAI 兼容 / Ollama + Anthropic Messages）；重试退避、并发信号量、Redis RPS 限流、连通性测试；协议适配（OpenAI 兼容 / Anthropic / Ollama） | — |
| `crates/ai_index` | Qdrant 适配（collection 管理、dense + sparse 写入与查询、payload 过滤）+ 对象存储适配（本地卷已实现，异步非阻塞文件 I/O；S3 随 M4） | — |
| `crates/ai_worker` | worker 二进制：Streams 消费者、任务幂等与重试、解析入库流水线（M2 已实现）；总结 map-reduce 随 M3 | `ai_core` `ai_llm` `ai_index` `ai_store` |

## 4. 数据层设计

### 4.1 MySQL（业务真源）

新增表，主键为 i64 雪花（snowflake-id-rust 代码发号），知识相关表均带 `org_id`。**全部业务表统一使用 `erik_` 前缀**（管理后台表为 `erik_admin` / `erik_role` / `erik_menu` / `erik_dept` / `erik_job` / `erik_notice` / `erik_attachment` 等；启动迁移会自动把旧无前缀表 RENAME 为 `erik_*` 并保留数据）：

| 表 | 关键字段 |
|---|---|
| `erik_user_account` | 用户名（唯一）、密码哈希、昵称、状态、最近登录 |
| `erik_org` | kind（personal / enterprise）、名称、owner_user_id、状态、月度 token 配额、default_chat_model_id、default_retrieval_config(JSON) |
| `erik_org_member` | org_id + user_id + role，唯一键 (org_id, user_id) |
| `erik_org_invite` | org_id、邀请码、角色、过期时间、使用记录 |
| `erik_knowledge_base` | org_id、名称、描述、embedding_model_id、chunk_config(JSON)、状态 |
| `erik_kb_document` | org_id、kb_id、标题、来源类型（file/url/qa/note）、source_key / source_uri、content_md5、mime、大小、status、error、chunk_count、token_count、version、创建人 |
| `erik_kb_chunk` | org_id、kb_id、doc_id、ordinal、content（MEDIUMTEXT）、token_count、heading_path、enabled、content_hash —— **分块真源** |
| `erik_parse_cache` | org_id、content_md5、parsed_object_key、状态、解析器版本；唯一键 (org_id, content_md5) |
| `erik_kb_job` | org_id、kind（ingest / reindex / chunk_reembed）、ref_id、status、attempts、error、payload、idempotency_key、next_attempt_at、stream_entry_id —— 队列任务台账（M2 已建） |
| `erik_llm_provider` | 名称、类型（openai_compatible / anthropic / ollama）、base_url、api_key_enc（加密）、启用、配置(JSON) |
| `erik_llm_model` | provider_id、模型名、用途（chat / embedding / rerank）、维度、上下文长度、最大输出、启用、默认标记 |
| `erik_usage_daily` | org_id、日期、model_id、用途、请求数、prompt_tokens、completion_tokens |
| `erik_usage_log` | 逐次调用明细（org / user / model / 用途 / tokens / ref_id） |
| `chat_session`（M3） | org_id、user_id、标题、kb_ids(JSON)、时间 |
| `chat_message`（M3） | session_id、role、content、citations(JSON)、model_id、prompt_tokens、completion_tokens、status、时间 |
| `summary_task`（M3） | org_id、user_id、范围（doc_ids / kb_ids JSON）、模式、状态、进度、result_content、citations(JSON)、model_id、错误、时间 |

迁移沿用 bee-rust-admin：boot 时 `migrate::sync` 只建表 / 加列，不删列改类型；唯一键与索引由 `seed/schema.rs` 裸 DDL 建。

### 4.2 Qdrant

- **每个嵌入模型一个 collection**（向量维度随模型固定），collection 名为 `emb_{model_id}`；首次写入时按模型维度创建，维度不一致报错。
- 每个点 = 一个 chunk：dense 向量（embedding）+ sparse 向量（jieba 分词 + xxh3 词哈希 + `1 + ln(tf)`）+ payload：`org_id`、`kb_id`、`doc_id`、`chunk_id`、`enabled`；collection 建时创建这 5 个 payload 索引。
- 检索始终带 filter（org_id、kb_id、enabled）；检索只返回 `chunk_id` 与分数，正文批量回 MySQL 取（`erik_kb_chunk.content`）。
- 分块启停 → 更新 payload `enabled`；删除文档 → 按 `doc_id` 删除点；重建索引 → 按新配置重建该文档 / KB 的点；`delete_points` 拒绝 `kb_ids` 为空且无 `doc_id` / `chunk_id` 的过滤条件，避免误清整组织数据。

### 4.3 Redis

| 用途 | 说明 |
|---|---|
| 任务队列 | Redis Streams（流 `[queue] stream` 默认 `kb:jobs`，消费组 `kb-workers`；消费组以 `0` 起始消费，pending + XAUTOCLAIM 回收、延迟重投、死信）；任务幂等键 = 文档版本 / chunk id |
| 文档 / 分块锁 | `{prefix}lock:{doc|chunk}:{id}`（TTL 600s，60s 心跳续期），同一文档 / 分块同时只执行一个任务 |
| 验证码 | poster-rust 答案存储（多实例必须用 Redis 存储，TTL 300s） |
| 限流 | security-rust Throttle 的 Redis 共享存储（注册 / 登录 / 验证码 / 上传 / 问答） |
| 缓存 | KB / 模型配置短缓存；embedding 内容哈希缓存 `{prefix}emb:{model_id}:{context_length}:{content_hash}`（JSON 向量，TTL 7 天 ±10% 抖动）；单飞锁 `{prefix}lock:emb:{model_id}:{context_length}:{content_hash}`（90s，防止缓存击穿与并发重复嵌入）；坏值读取即删自愈 |
| 嵌入用量 | 每次 embedding 记 `erik_usage_daily` / `erik_usage_log`（M2，Rust worker 使用 `ai_store::usage::record_usage`，仅在成功提交后记账） |

### 4.4 对象存储

- 原件：aetherupload 以 **内容 MD5** 命名落盘（同一内容不重复存）；本地磁盘卷为单机默认（本地存储驱动使用异步非阻塞文件 I/O，不阻塞异步运行时），分布式换 S3 驱动（自研 oss / 云对象存储；`ai_index` 的 S3Store 用 SigV4 + path-style 访问 oss）。
- 解析产物：`erik_parse_cache` 指向的规范化 Markdown / 结构 JSON 对象。
- 清理：文档删除时删分块与向量；`erik_parse_cache` 与原件在无其他 `erik_kb_document` 引用（同 org、同 md5）时清理。

## 5. 异步任务与队列（M2 已实现）

- 入口：server 在事务内写业务对象与 `erik_kb_job(status=0)`，事务提交后向 Redis Streams 投递任务（XADD 成功后回写 `stream_entry_id`；XADD 失败把 `erik_kb_job` 置为失败并做业务补偿）。
- 消费：`ai_worker` 以消费组（`XGROUP CREATE <stream> <group> 0 MKSTREAM`）消费，多副本水平扩展；每进程 `worker_concurrency`（默认 2）并发。
- 锁与心跳：按文档 / 分块加 Redis 租约锁（TTL 600s，`heartbeat_secs` 续锁并更新 `erik_kb_job.updated_at`）；worker 启动校验 `heartbeat_secs > 0`、`heartbeat_secs * 1000 < 600000`、`reclaim_idle_ms > heartbeat_secs * 1000`，非法拒绝启动；锁被占用时：运行中任务保留 pending 不 ACK，已排队任务安排 5 秒后延迟重投；启动与周期扫描回收超时 running 任务（`reclaim_idle_ms`，默认 900000ms，v1.3.6 起回收不阻塞主循环并跳过仍在心跳窗口内 / 延迟重投中的 running 任务），消费组 pending 用 XAUTOCLAIM 回收；进程收到 SIGTERM 后停止拉取新消息、等待在途任务完成并释放锁后退出。
- 重试与死信：任务失败按 `[queue] retry_backoff_secs`（默认 5,30,120 秒）写入 `erik_kb_job.next_attempt_at`（数据库时钟），到期扫描 `enqueue_due_delayed` 重投（v1.3.6 起使用原子条件认领并逐行处理错误，避免重复投递与单行失败中断整批）；超过 `max_retries` 进死信并终态标记文档失败；任务级 panic 捕获后按重试处理。
- 任务类型：`ingest`（解析 → 分块 → 嵌入 → 索引）、`reindex`（复用解析产物重切块 + 重嵌入）、`chunk_reembed`（单块编辑后重嵌入）；`summarize`（map-reduce 长文总结）随 M3。
- 幂等与守卫：终态任务（2 完成 / 3 失败）重投直接 ACK 不重跑；阶段 1 / 5 / 9 等校验文档 `version` 未变、条件回写 `WHERE id=? AND version=?`；失败只清理本次插入的 chunk / 点；中途失败重试不会产生重复 chunk 或重复点；v1.3.6 起 `chunk_reembed` 重读分块后校验 `content_hash`（内容已变则跳过陈旧任务），分块启停遇到不存在的 Qdrant collection 按成功处理，解析超时并发由进程级信号量限制。
- 补偿：内置任务 `kb_requeue_stuck` 定期把 `erik_kb_job.status=0` 且未在队列中的任务重新入队；队列定期安全裁剪（`stream_trim_secs`，默认 24h，仅裁剪非 pending 条目）。
- 访问保护：平台业务接口按 `[app_auth] rate_*` 使用 Redis 分钟窗限流（注册 / 上传 / 写入 / 加入 / 建组织 / 检索测试，超限 429 `auth.throttled`）；管理员登录失败锁定默认 Redis 共享（`[auth] throttle_store=redis`，可切 memory）；nginx `/api/` 另有 `limit_req` / `limit_conn` 边缘限流。
- 定时任务互斥：server 内置调度与手动触发按任务 code 使用 Redis 分布式互斥锁（多 server 实例不重复执行；Redis 不可用时退回进程内互斥），执行记录落 `erik_job_log`。

## 6. RAG 内核

### 6.1 入库流水线（M2 已实现）

```
上传完成 / 提交 → 解析（erik_parse_cache 命中则跳过；纯 Rust 解析器 + 2000 页 PDF 上限）
→ 分块（结构感知 / QA；表格整表保留或按行重复表头）→ 写 erik_kb_chunk（MySQL 真源）
→ 校验文档上限（分块数 ≤ max_chunks_per_doc、总 token ≤ max_doc_tokens，可配）
→ 批量 embedding（单批 32 条；Redis 内容哈希缓存，键含模型与 context_length；成功提交后记 erik_usage_daily / erik_usage_log）
→ 写 Qdrant（emb_{model_id}，dense + sparse + payload）
→ 更新 erik_kb_document（ready / failed）
```

- 解析失败 / 超限等 `Fatal` 错误把文档置 `failed` 并写可读原因（扫描件 PDF 为「需要 OCR」）；`Retry` 错误按队列退避重试；重试耗尽时同样把文档置 `failed`。
- 重嵌入 / 重建索引复用同一流水线：`reindex` 复用 `erik_parse_cache` 重新分块 + 重嵌入，`chunk_reembed` 只重算单个 chunk 的点（重读 chunk 后校验 `content_hash`，内容已变则跳过）。

### 6.2 检索与生成

- **M2 已实现（检索测试）**：`POST /api/v1/app/kbs/{kb_id}/retrieve-test` 对单 KB 执行 查询 embedding → Qdrant dense + sparse 两路召回（filter org_id / kb_id / enabled）→ RRF（`rrf_k`、`vector_weight` / `sparse_weight`、`score_threshold`）→ top-k → MySQL 回表取启用 chunk 正文与文档标题，返回片段、分数与 embed / search / fetch / total 耗时；配置为组织默认 `default_retrieval_config` + 请求 `top_k` / `config_override`。
- **M3 规划（完整问答 / 总结）**：
  - **查询处理**：可选查询改写 / 多查询（请求级开关）。
  - **多 KB 分组**：选中 KB 按 `embedding_model_id` 分组 → 每个模型各算一次查询向量 → 检索对应 collection → 候选汇总。
  - **混合与融合**：dense 与 sparse 两路 → RRF 融合 → 可选 rerank → top-k 截断 + 上下文 token 预算裁剪。
  - **上下文组装**：按引用编号拼接片段；检索正文作为不可信数据放进分隔符，不被当作指令；提示词要求仅依据给定资料回答并标 [n]。
  - **流式返回**：经 `ai_llm` 转发上游流式（SSE），事件 `{type: delta | citation | done | error}`；结束后落 `chat_message`、记录 tokens。
  - **无命中兜底**：按组织配置回答「未找到」或用通用模型回答并标注「非知识库内容」。
  - **总结**：小范围同步流式；大文档 / 多文档 map-reduce（worker 分块并发总结 → reduce 汇总 → 写 `summary_task`），客户端轮询。

## 7. 模型网关（`ai_llm`）

- **已实现（v1.3.0）**：
  - **embedding 批量**：OpenAI 兼容 / Ollama，单批 32 条；Anthropic 不支持 embedding 返回配置错误；worker 侧带 Redis 内容哈希缓存（键含 `model_id` 与 `context_length`，TTL 7 天 ±10% 抖动、单飞锁）与 `erik_usage_daily` / `erik_usage_log` 记账（仅在成功提交后记录）。
  - **chat 流式**：OpenAI 兼容 `/chat/completions`（`stream=true` + `stream_options.include_usage`）与 Anthropic `/messages` 事件流（`message_start` / `content_block_delta` / `message_delta` / `message_stop` / `error`）；字节缓冲 SSE 解码器，安全处理跨 chunk 的 UTF-8 与事件边界；正常 EOF 前提前断流报错；流式请求持有并发许可直到流结束。
  - **rerank**：OpenAI 兼容 `/rerank`（按 `index` 对齐分数；Anthropic 不支持返回配置错误）。
  - **可靠性**：单次请求超时 60s、瞬时错误重试退避（默认 2 次）、按供应商进程内并发信号量与 Redis 每秒限流（`{prefix}rl:{provider_id}:{秒}`）；测试网关短超时（15s）且不重试；v1.3.6 起供应商 `base_url` 校验拒绝链路本地 / 云元数据 / 未指定 / 组播目标（回环与私网地址保留用于 Ollama / 自建模型），LLM HTTP 客户端禁用重定向，上游错误信息不再包含响应正文摘要。
  - **连通性测试**：chat 消费首个流事件、embedding 跑探针向量、rerank 跑探针重排；管理后台始终 200 返回 `{ok, latency_ms, message}`。
  - **管理配置**：配置全部来自数据库 `erik_llm_provider` / `erik_llm_model`（不再需要写表），`config` JSON 配 `rate_limit_rps` / `max_concurrency`；管理后台 `/kb/model` 与 `/api/v1/llm-providers`、`/api/v1/llm-models` 提供供应商 / 模型 CRUD、主流国内外供应商预设、密钥 AES-256-GCM 加密落库（只回末四位掩码）、模型引用保护（知识库 / 组织引用时禁止停用 / 删除 / 改关键字段；改嵌入维度前检查旧 Qdrant 集合点数）、引用计数与默认唯一。
  - **待办**：问答链路中的查询改写 / rerank 接入、SSE 取消、熔断器（随 M3 剩余 / M4）。

## 8. 并发与扩展模型

- **server** 无状态多副本：JWT 本地校验；验证码 / 限流 / 缓存 / 队列全部在 Redis；无粘性会话要求。
- **SSE**：每个 server 副本直接持有上游流式连接并向客户端推送，不需要跨实例 pub/sub；nginx 关闭 `proxy_buffering` 并设长连接超时。
- **worker** 多副本同消费组；解析和嵌入是重活，按队列深度水平扩副本。
- **上游保护**：批量嵌入 + 内容哈希缓存；并发信号量 + 令牌桶；重试退避。
- **配额**：问答前检查组织月 token 配额；用量累加 Redis 并落 `erik_usage_daily`。
- **扩展路径**：MySQL 索引与按 org 分片 / 读写分离就绪；Qdrant 分布式分片；文档与解析产物走对象存储；静态资源 CDN。
- **口径**：支撑千万级注册用户 / 亿级文档与分块存量、服务可水平扩展；不承诺同时千万对话连接。

## 9. 安全实现

- 认证：argon2id；jwt-rust + `token_version`；poster-rust 验证码；security-rust Throttle（管理员登录失败锁定默认 Redis 共享存储，可配 memory）；登录记录。
- 限流：平台业务接口按 `[app_auth] rate_*`（注册 / 上传 / 写入 / 加入 / 建组织 / 检索测试）Redis 固定窗口限流，超限 429 `auth.throttled`；nginx `/api/` 另有 `limit_req` / `limit_conn` 边缘限流。
- 租户隔离：org_id 全链路过滤 + Qdrant payload 过滤；跨租户负向测试必过。
- 输入：security-rust 扫描中间件（URL 原文 + 解码、头、JSON ≤64KB；multipart 不扫，避免毁掉分片上传）；文件白名单 + 魔数校验 + 大小限制；问答对问题 ≤ 2000 字符 / 答案 ≤ 20000 字符、笔记 ≤ 100000 字符，超限返回 400；URL 抓取 SSRF 防护（默认仅允许公网地址，测试可配 `[rag] allow_loopback_fetch` 放行回环；封私网 / 链路本地、DNS 复查、连接钉到已校验 IP、不跟随跳转）；Webhook 出站有意允许回环 / 私网目标（自托管 / 内网接收方），仅拦截链路本地 / 未指定地址，解析结果任一命中即拒绝，连接固定到已校验 IP、禁用重定向与环境变量代理，防 DNS 重绑定；v1.3.6 起 LLM 供应商 `base_url` 校验拒绝链路本地 / 云元数据 / 未指定 / 组播目标（回环与私网地址保留用于 Ollama / 自建模型），LLM HTTP 客户端禁用重定向，上游响应正文摘要不再进入错误信息。
- 客户端：Flutter 交互式图形验证码（滑块 / 旋转 / 点击）；运行时配置并持久化 API 接口域名（服务器地址）；Android 发布构建要求 HTTPS（仅 debug / profile 清单允许本地 HTTP 明文），iOS 通过 ATS `NSAllowsLocalNetworking` 仅放行本地网络、不开启 `NSAllowsArbitraryLoads`；生产 / 发布部署应使用 HTTPS；Android 发布签名通过不提交仓库的 `key.properties` 或环境变量配置，不使用 debug 密钥。
- 密钥：encryptable-rust 加密 API Key 列，接口只回掩码，日志不输出。
- 运维接口：`/metrics` 支持可选 Bearer 令牌（`[metrics] token` / `BEE_ADMIN_METRICS_TOKEN`，环境变量优先；留空保持旧的不鉴权行为），非空时未带正确 `Authorization: Bearer` 返回 401。
- 输出：客户端 Markdown 安全渲染；不执行检索内容中的指令。

## 10. 配置、可观测与工程约定

- **配置**：`conf/app.conf`（INI，bee_config）+ 环境变量覆盖；新增 `[db]`（dsn / max_connections）、`[redis]`、`[qdrant]`、`[storage]`（M2 仅 local；s3 随 M4）、`[queue]`（stream / group / max_retries / worker_concurrency / heartbeat_secs / reclaim_idle_ms / max_inflight_per_org / retry_backoff_secs / stream_trim_secs / job_retain_days）、`[rag]`（检索 / 分块 / 解析默认值与上限：`parse_timeout_secs`、`pdf_max_pages`、`max_chunks_per_doc`、`max_doc_tokens`、`qdrant_timeout_ms` 等）、`[backup]`（dir / keep / mirror_dir / uploads / verify / verify_max_age_hours）、`[usage]`（retain_days）、`[log]`（retain_days）、`[metrics]`（可选 `token`，环境变量 `BEE_ADMIN_METRICS_TOKEN` 优先）、`[features]`（管理后台登录 / 非超管关停 / 平台用户关停 / 平台登录 / 平台注册、平台 API 总开关与各业务关停子开关）、`[app_auth] registration_mode`（open / invite_only / closed）、`[queue] worker_enabled`；复用 `[app]` 的 snowflake / hashids / encrypt_key 配置。server 用 `BEE_ADMIN_CONF`，worker 用 `AK_CONF` 指向同一份 INI；完整键见 `admin/conf/app.conf.example` 与 `deploy/app.conf.template`。`deploy/compose-up.sh` 将 `deploy/conf` 目录设为 0700（`app.conf` 与 `redis.conf` 为 0644 供容器读取），按数据逐行解析 `.env`（不执行文件内容），对 MySQL 密码做 DSN 百分号编码，Redis 密码写入只读挂载的 `conf/redis.conf`，生成 `METRICS_TOKEN` 注入 server，`APP_VERSION` 未设置时由精确 git 标签推导；`Cargo.lock` 与 `app/pubspec.lock` 已提交跟踪，Docker / CI 使用 `--locked`。
- **日志**：bee_logs（tracing）；关键链路（入库、检索、模型调用）打结构化日志。
- **指标**：`/metrics` 输出进程内 HTTP 指标与数据库表占用（`db_table_size_bytes` / `db_table_rows_est`，`information_schema.tables`，60s 缓存）；v1.3.6 起支持可选 Bearer 令牌（`[metrics] token` / `BEE_ADMIN_METRICS_TOKEN`，空值不鉴权）。
- **接口文档**：apidoc-rust 注解生成（随 M4 补全）。
- **统一契约**：`{code, msg, data}` 信封；错误带稳定业务错误码 `err` + 参数 `args`；对外 ID 一律 hashids 短串（`hid.rs`）；非法 ID → 400。
- **测试**：`ai_core` 纯逻辑单测；跨租户负向测试；入库流水线集成测试（M2：`cargo test -p ai_core -p ai_index -p ai_worker` 与 `bee_admin` 平台集成测试）；压测基线在 M4 给出。

## 11. 执行顺序与依赖

M1 先搭 workspace、compose 与账号组织；M2 实现 `ai_core` 解析分块 / 稀疏与 RRF + `ai_index` + `ai_llm` embedding + `ai_store` 知识模型 + `ai_worker` 入库流水线与知识库 / 文档 / 分块 / 检索测试 API（已完成，v1.2.0）；v1.3.0 完成 `ai_llm` chat / rerank / Anthropic 流式、模型管理 API 与后台页面、连通性测试、供应商预设与安全可靠性加固；v1.3.1 完成运维与数据治理加固，v1.3.2 补齐登录注册与账号关停开关，v1.3.3 增加一键安装脚本 `scripts/install.sh` 与安装教程并精简静态站点（仅保留产品、安装、使用与已发布版本记录）；v1.3.4 修复 SSRF DNS 重绑定、检索长度上限、worker 连接池与雪花节点号覆盖、管理后台交互与静态站点问题；v1.3.5 补齐 Flutter 交互式验证码与 API 接口域名运行时配置、Android 发布签名与移动端网络策略、Webhook IP 钉定、Redis 分布式任务锁、异步本地存储与 QA / 笔记长度上限；v1.3.6 加固 LLM 供应商地址校验 / 禁用重定向 / 错误信息、`/metrics` 可选 Bearer 令牌、部署与安装脚本安全、锁文件跟踪与 `--locked`，修复队列心跳校验、解析并发上限、提交后记账、回收与到期任务认领、SIGTERM 优雅退出、重嵌入哈希校验及客户端 / 站点交互；M3 剩余实现检索问答、总结与 Flutter 聊天 / 总结；M4 补齐安全、文档与分布式部署验证。详细任务拆分保存在开发分支 `dev` 的 `plan/`。

## 12. 备份、保留与数据治理（v1.3.1 / v1.3.2 加固）

- **表前缀**：全部 36 张业务/管理表统一 `erik_` 前缀；`seed/schema.rs` 启动时先执行 `rename_legacy_tables`，旧无前缀表存在且新表不存在时 `RENAME TABLE old TO erik_old` 保留数据/索引，再建新表与补列；两者并存只告警不合并。
- **数据库备份**：`db_backup`（`mysqldump --single-transaction --no-tablespaces` → `backup_<时间>.sql` + `.sha256`，0600，`.part` 原子改名）；`uploads_backup`（`tar --create --gzip` 打包上传目录，排除 `backups/`、`exports/`、`*.part` → `uploads_<时间>.tar.gz` + `.sha256`）；`[backup] keep` 清理 `.sql` / `.tar.gz` 与 `.sha256`。
- **镜像与校验**：`[backup] mirror_dir` 每次成功后复制与源同摘要的副本（`.part` → 校验 → 改名 + `.sha256`）并按 `keep` 清理；`backup_verify` 校验最新备份存在、非空、sha256、年龄（`verify_max_age_hours` 默认 30）与镜像一致，失败写 `job_log` 并触发 Webhook 事件 `backup.failed`（需 Webhook 配置）。compose 默认 `backups-data` / `backups-mirror-data` 两个独立卷，生产可将镜像卷绑定到独立磁盘/异地存储。
- **PITR**：compose 的 MySQL 开启 `--log-bin=mysql-bin --binlog-format=ROW --binlog_expire_logs_seconds=604800`；恢复流程与 binlog 回放见 `docs/operations.md`。
- **保留与增长治理**：`usage_log_clean` 按 `[usage] retain_days`（默认 180，0=永久）清 `erik_usage_log`（`erik_usage_daily` 长期保留）；`kb_job_clean` 按 `[queue] job_retain_days`（默认 30）清终态（2/3）旧任务；`log_retention`（`[log] retain_days` 默认 90）清登录/操作/任务日志；孤儿对象/附件/头像按保护期清理；`parse_cache` 随文档/知识库删除按引用清理。
- **监控与扩容**：`/metrics` 暴露 `db_table_size_bytes` / `db_table_rows_est`；表增长治理按「保留/归档/汇总 → 冷热分离与时间分区 → 垂直拆库/读写分离 → 按 `org_id` 水平分片」演进，详见 `docs/operations.md`。
- **业务关停开关**：`[features]` 全部默认 `true`，关停返回 503 `feature.disabled`（`args.feature` 指明开关）：平台 API 总开关、管理后台登录 / 非超管关停 / 平台用户关停 / 平台登录 / 平台注册、组织创建/加入/管理、KB 写、文档提交、文件上传、URL、QA/笔记、检索测试、模型管理、模型连通性测试；`admin_non_super_enabled` / `platform_users_enabled` 同时拦截已有 token，其余登录 / 注册开关只拦新请求；`[app_auth] registration_mode`（open / invite_only / closed）与 `[queue] worker_enabled` 协同生效；单账号禁用走管理员 / 平台用户状态接口。
