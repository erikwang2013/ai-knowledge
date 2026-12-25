# ai-knowledge 技术架构

> 日期：2026-12-21 · 状态：设计与规划阶段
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
| `server` | `bee_admin` 二进制，多副本、无状态 | 管理后台 API（`/api/v1/...`）+ 平台用户 API（账号组织、知识库、文档、问答 SSE、总结、检索测试、用量）；JWT 本地校验，无粘性会话 |
| `worker` | `ai_worker` 二进制，多副本 | 消费 Redis Streams：解析 → 分块 → 嵌入 → 索引；文档总结 map-reduce |
| 管理前端 | 静态资源（由 nginx 提供） | `admin/web`（React 19 + AntD 6，Vite 8） |
| Flutter 客户端 | Android / iOS 应用 | 直接访问 `/api`（经 nginx / LB） |
| 基础设施 | MySQL / Redis / Qdrant / 对象存储 | 单机由 compose 拉起；分布式外置集群 |

server 与 worker 使用**同一 Docker 镜像的两个入口**，共用 MySQL / Redis / Qdrant 与 `ai_*` 库 crate。

## 3. 模块与 crate 划分

| 模块 | 职责 | 依赖 |
|---|---|---|
| `admin/`（`bee_admin`） | bee-rust-admin 既有能力（RBAC、审计、配置、任务、附件、导出等）+ 新增平台 API；挂载平台用户路由与问答 SSE；编排 `ai_*` 库 | `ai_core` `ai_llm` `ai_index` `ai_store` `ai_worker`（队列） |
| `crates/ai_store` | 平台数据模型（bee_orm Model，admin 与 worker 共用）、新表建表 DDL、雪花发号 | 无内部依赖 |
| `crates/ai_core` | 纯领域库：解析器抽象、分块器、RRF 融合、上下文组装、提示词模板、引用类型；无 IO 逻辑尽量放这里以便单测 | 无内部依赖 |
| `crates/ai_llm` | 模型供应商网关：chat 流式、embedding 批量、rerank；协议适配（OpenAI 兼容 / Anthropic / Ollama）；超时、重试退避、并发信号量、取消、用量 | — |
| `crates/ai_index` | Qdrant 适配（collection 管理、dense + sparse 写入与查询、payload 过滤）+ 对象存储适配（本地磁盘 / S3） | — |
| `crates/ai_worker` | worker 二进制：Streams 消费者、任务幂等与重试、解析入库流水线、总结 map-reduce | `ai_core` `ai_llm` `ai_index` |

## 4. 数据层设计

### 4.1 MySQL（业务真源）

新增表，主键为 i64 雪花（snowflake-id-rust 代码发号），知识相关表均带 `org_id`：

| 表 | 关键字段 |
|---|---|
| `user_account` | 用户名（唯一）、密码哈希、昵称、状态、最近登录 |
| `org` | kind（personal / enterprise）、名称、owner_user_id、状态、月度 token 配额、default_chat_model_id、default_retrieval_config(JSON) |
| `org_member` | org_id + user_id + role，唯一键 (org_id, user_id) |
| `org_invite` | org_id、邀请码、角色、过期时间、使用记录 |
| `knowledge_base` | org_id、名称、描述、embedding_model_id、chunk_config(JSON)、状态 |
| `kb_document` | org_id、kb_id、标题、来源类型（file/url/qa/note）、对象存储 key / url、content_md5、mime、大小、状态、错误原因、chunk_count、token_count、创建人 |
| `kb_chunk` | org_id、kb_id、doc_id、ordinal、content、token_count、heading_path、enabled、content_hash —— **分块真源** |
| `parse_cache` | org_id、content_md5、parsed_object_key、状态、解析器版本；唯一键 (org_id, content_md5) |
| `chat_session` | org_id、user_id、标题、kb_ids(JSON)、时间 |
| `chat_message` | session_id、role、content、citations(JSON)、model_id、prompt_tokens、completion_tokens、status、时间 |
| `summary_task` | org_id、user_id、范围（doc_ids / kb_ids JSON）、模式、状态、进度、result_content、citations(JSON)、model_id、错误、时间 |
| `llm_provider` | 名称、类型（openai_compatible / anthropic / ollama）、base_url、api_key（加密）、启用、配置(JSON) |
| `llm_model` | provider_id、模型名、用途（chat / embedding / rerank）、维度、上下文长度、最大输出、启用、默认标记 |
| `usage_daily` | org_id、日期、model_id、用途、请求数、prompt_tokens、completion_tokens |
| `usage_log` | 逐次调用明细（可采样 / 滚动保留） |

迁移沿用 bee-rust-admin：boot 时 `migrate::sync` 只建表 / 加列，不删列改类型；唯一键与索引由 `seed/schema.rs` 裸 DDL 建。

### 4.2 Qdrant

- **每个嵌入模型一个 collection**（向量维度随模型固定）；collection 名由模型 id / 维度映射。
- 每个点 = 一个 chunk：dense 向量（embedding）+ sparse 向量（BM25，中文分词）+ payload：`org_id`、`kb_id`、`doc_id`、`chunk_id`、`enabled`。
- 检索始终带 filter（org_id、kb_id、enabled）；检索只返回 `chunk_id` 与分数，正文批量回 MySQL 取（`kb_chunk.content`）。
- 分块启停 → 更新 payload `enabled`（或删除点）；删除文档 → 按 `doc_id` 删除点；重建索引 → 按新配置重建该文档 / KB 的点。

### 4.3 Redis

| 用途 | 说明 |
|---|---|
| 任务队列 | Redis Streams（消费组、pending 重试、死信）；任务幂等键 = 文档版本 / summary_task id |
| 验证码 | poster-rust 答案存储（多实例必须用 Redis 存储，TTL 300s） |
| 限流 | security-rust Throttle 的 Redis 共享存储（注册 / 登录 / 验证码 / 上传 / 问答） |
| 上游令牌桶 | 按供应商的全局限流计数（多副本共享） |
| 缓存 | KB / 模型配置短缓存；embedding 内容哈希缓存（model_id + content_hash） |
| 用量计数 | 配额与用量按次累加，定期落库 `usage_daily` |

### 4.4 对象存储

- 原件：aetherupload 以 **内容 MD5** 命名落盘（同一内容不重复存）；本地磁盘卷为单机默认，分布式换 S3 驱动（自研 oss / 云对象存储；`ai_index` 的 S3Store 用 SigV4 + path-style 访问 oss）。
- 解析产物：`parse_cache` 指向的规范化 Markdown / 结构 JSON 对象。
- 清理：文档删除时删分块与向量；`parse_cache` 与原件在无其他 `kb_document` 引用（同 org、同 md5）时清理。

## 5. 异步任务与队列

- 入口：server 在事务提交后向 Redis Streams 投递任务；任务带幂等键（文档版本 / summary_task id），重复投递不重复执行。
- 消费：`ai_worker` 以消费组消费，多副本水平扩展；处理失败进 pending 重试，超过次数进死信；后台任务队列可查看与手动重试。
- 任务类型：`ingest`（解析 → 分块 → 嵌入 → 索引）、`reindex`（复用解析产物重切块 + 重嵌入）、`chunk_reembed`（单块编辑后重嵌入）、`summarize`（map-reduce 长文总结）。
- 幂等：以文档版本 / 任务 id 作为键；中途失败重试不会产生重复 chunk 或重复点（先清后写或按 version 切换）。

## 6. RAG 内核

### 6.1 入库流水线

```
上传完成 / 提交 → 解析（parse_cache 命中则跳过）
→ 分块（结构感知 / QA / 表格整表）→ 写 kb_chunk（MySQL 真源）
→ 批量 embedding → 写 Qdrant（dense + sparse + payload）
→ 更新 kb_document（ready / failed）
```

### 6.2 检索与生成

- **查询处理**：可选查询改写 / 多查询（请求级开关）。
- **多 KB 分组**：选中 KB 按 `embedding_model_id` 分组 → 每个模型各算一次查询向量 → 检索对应 collection → 候选汇总。
- **混合与融合**：dense 与 sparse（BM25）两路 → RRF 融合 → 可选 rerank → top-k 截断 + 上下文 token 预算裁剪。
- **上下文组装**：按引用编号拼接片段；检索正文作为不可信数据放进分隔符，不被当作指令；提示词要求仅依据给定资料回答并标 [n]。
- **流式返回**：经 `ai_llm` 转发上游流式（SSE），事件 `{type: delta | citation | done | error}`；结束后落 `chat_message`、记录 tokens。
- **无命中兜底**：按组织配置回答「未找到」或用通用模型回答并标注「非知识库内容」。
- **总结**：小范围同步流式；大文档 / 多文档 map-reduce（worker 分块并发总结 → reduce 汇总 → 写 `summary_task`），客户端轮询。

## 7. 模型网关（`ai_llm`）

- 协议适配：OpenAI 兼容（chat / embeddings / 常见 rerank 接口）、Anthropic、Ollama。
- 能力：chat 流式转发与取消、embedding 批量（带内容哈希缓存）、rerank。
- 保护：超时、重试退避、熔断、按供应商并发信号量 + Redis 令牌桶（跨副本）；失败明确报错且不计用量。
- 用量：每次调用返回实际 token 用量，写入 `chat_message` / `summary_task` 与 `usage_daily`。
- 配置全部来自数据库（管理后台维护），不进配置文件；api_key 加密落库。

## 8. 并发与扩展模型

- **server** 无状态多副本：JWT 本地校验；验证码 / 限流 / 缓存 / 队列全部在 Redis；无粘性会话要求。
- **SSE**：每个 server 副本直接持有上游流式连接并向客户端推送，不需要跨实例 pub/sub；nginx 关闭 `proxy_buffering` 并设长连接超时。
- **worker** 多副本同消费组；解析和嵌入是重活，按队列深度水平扩副本。
- **上游保护**：批量嵌入 + 内容哈希缓存；并发信号量 + 令牌桶；重试退避。
- **配额**：问答前检查组织月 token 配额；用量累加 Redis 并落 `usage_daily`。
- **扩展路径**：MySQL 索引与按 org 分片 / 读写分离就绪；Qdrant 分布式分片；文档与解析产物走对象存储；静态资源 CDN。
- **口径**：支撑千万级注册用户 / 亿级文档与分块存量、服务可水平扩展；不承诺同时千万对话连接。

## 9. 安全实现

- 认证：argon2id；jwt-rust + `token_version`；poster-rust 验证码；security-rust Throttle；登录记录。
- 租户隔离：org_id 全链路过滤 + Qdrant payload 过滤；跨租户负向测试必过。
- 输入：security-rust 扫描中间件（URL 原文 + 解码、头、JSON ≤64KB；multipart 不扫，避免毁掉分片上传）；文件白名单 + 魔数校验 + 大小限制；URL 抓取 SSRF 防护（封私网 / 链路本地、DNS 复查、不跟随跳转）。
- 密钥：encryptable-rust 加密 API Key 列，接口只回掩码，日志不输出。
- 输出：客户端 Markdown 安全渲染；不执行检索内容中的指令。

## 10. 配置、可观测与工程约定

- **配置**：`conf/app.conf`（INI，bee_config）+ 环境变量覆盖；新增 `[redis]`、`[qdrant]`、`[storage]`（local / s3）、`[queue]`、`[rag]` 默认值；复用 `[app]` 的 snowflake / hashids 配置。
- **日志**：bee_logs（tracing）；关键链路（入库、检索、模型调用）打结构化日志。
- **接口文档**：apidoc-rust 注解生成。
- **统一契约**：`{code, msg, data}` 信封；错误带稳定业务错误码 `err` + 参数 `args`；对外 ID 一律 hashids 短串（`hid.rs`）；非法 ID → 400。
- **测试**：`ai_core` 纯逻辑单测；跨租户负向测试；入库流水线集成测试；压测基线在 M4 给出。

## 11. 执行顺序与依赖

M1 先搭 workspace、compose 与账号组织；M2 实现 `ai_core` 解析分块 + `ai_index` + `ai_worker` 入库流水线；M3 实现 `ai_llm` 网关与检索问答、总结；M4 补齐安全、文档与分布式部署验证。详细任务拆分保存在开发分支 `dev` 的 `plan/`。
