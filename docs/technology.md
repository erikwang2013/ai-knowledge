# ai-knowledge 使用的技术

> 日期：2026-12-21 · 更新：2026-12-28 · 状态：M1、M2 与模型管理已实现（当前版本 v1.3.6）；M3 剩余、M4 为规划
> 配套：[技术架构](technical-architecture.md) · [项目架构](architecture.md) · [设计文档](superpowers/specs/2026-12-21-ai-knowledge-platform-design.md)

![技术栈总览](diagrams/technology.svg)

## 1. 选型原则

1. **复用用户自己的 crate**：crates.io 上优先使用 erikwang2013 发布的 crate（bee-rust 全家桶、snowflake-id-rust、hashids-rust、aetherupload-rust、poster-rust、security-rust、jwt-rust、encryptable-rust、apidoc-rust 等），按版本依赖，不用 path 依赖。
2. **Rust 模块化单体**：server + worker 两个二进制的模块化单体，不拆微服务；重活异步化。
3. **纯 Rust、少依赖**：解析、分块、分词等优先纯 Rust、无系统库依赖；一个能力只引一个直接依赖。
4. **开源可自部署**：docker compose 单机一键起；同一镜像分布式横向扩；Apache-2.0。
5. **不引入 Python 进主链路**：OCR / 复杂版面解析放 v2 可选解析服务。

## 2. 后端与框架

| 技术 | 用途 | 说明 |
|---|---|---|
| Rust（edition 2024）+ tokio | 服务端语言与异步运行时 | 与 bee-rust / bee-rust-admin 一致 |
| bee_rust 1.6.2（bee_router / axum 0.8） | Web 路由与中间件 | 沿用 bee-rust-admin 的统一信封、错误码、审计、权限码、数据权限约定 |
| bee_orm | MySQL 连接池 / QuerySet / 模型 / 启动同步表结构 | 启动只建表 / 加列，不删列改类型；唯一键与索引用 `seed/schema.rs` 裸 DDL 建 |
| bee_config | INI 配置（`conf/app.conf`） | 环境变量可覆盖 |
| bee_logs | tracing 日志 | 结构化日志 |
| bee_cache / bee_kv | Redis 连接封装 | 缓存、验证码 / 限流存储、队列等 |
| jwt-rust | 用户 JWT 签发与校验 | 带 `token_version` 失效机制 |
| argon2 | 密码哈希（argon2id） | 与 bee-rust-admin 登录一致 |
| reqwest 0.12（rustls-tls） | HTTP 客户端 | Qdrant REST、模型供应商 API（embedding / chat）、URL 抓取（M2 已用于 Qdrant / embedding / URL 抓取） |
| redis 0.27 | Redis 客户端 | `ai_worker` / admin 直接使用：Streams 队列、ConnectionManager、锁与嵌入缓存 |
| 纯 Rust 解析与分块依赖 | 文档解析 / 分词 / 稀疏编码 | `pdf-extract`（PDF 文本层）、`calamine`（XLSX）、`quick-xml` + `zip`（DOCX / PPTX，含 XML 安全限制）、`scraper` + `html2text`（HTML）、`csv` + `encoding_rs`（CSV / 编码）、`jieba-rs`（中文分词）、`xxhash-rust`（稀疏词哈希）、`md-5`（内容哈希） |

## 3. 数据与检索

| 技术 | 用途 | 说明 |
|---|---|---|
| MySQL 8.4 | 业务数据真源 | `erik_kb_chunk` 是分块真源；分块检索命中后按 chunk_id 回表取正文；用量、审计、会话都在这里 |
| Redis 7 | 缓存、任务队列、验证码、限流、令牌桶、用量计数 | 队列使用 **Redis Streams**（消费组 / pending 重试 / 死信）；多副本共享状态全部在 Redis |
| Qdrant | 向量与混合检索 | 每个嵌入模型一个 collection，命名 `emb_{model_id}`（维度随模型固定）；dense 向量 + sparse 向量（jieba 分词 + xxh3 词哈希 + `1 + ln(tf)`）+ payload（org_id / kb_id / doc_id / chunk_id / enabled，5 个 payload 索引）；REST 由 `ai_index` 适配，默认超时 30s、可按 `[rag] qdrant_timeout_ms` 配置 |
| 对象存储 | 原件与解析产物 | 单机 = 本地磁盘卷（本地驱动使用异步非阻塞文件 I/O；aetherupload 以内容 MD5 命名）；分布式 = 自研 oss（S3 兼容，见下）；aetherupload S3 驱动 |
| 自研 oss（[erikwang2013/oss](https://github.com/erikwang2013/oss)） | 分布式对象存储服务（S3 兼容，替代 MinIO） | Rust 自研分布式对象存储：S3 API、纠删码 8+4、版本控制、生命周期、SSE、对象锁、STS、桶策略等；Docker 镜像部署（固定 tag `v1.33.0`）；**未发布 crates.io**，作为部署组件通过 S3 协议接入（`ai_index::storage_s3::S3Store` 走 SigV4 + path-style，不依赖其内部 crate） |
| 可选：Elasticsearch / OpenSearch（v1.1） | 可选全文检索后端（全局文档搜索 / 会话搜索 / 命中高亮 / 混合检索关键词通道） | `RetrievalConfig.keyword_backend = qdrant_sparse`（默认）或 `es`；中文分词 ik / smartcn；优先复用 `bee_search` 的 elasticsearch / opensearch 驱动；不启用时回退 Qdrant sparse + MySQL 关键词 |
| 可选：ClickHouse（v1.1） | 可选分析型存储（`usage_events` / `qa_events` 明细、看板、计费、成本中心） | MergeTree 按天分区 + TTL；HTTP `INSERT … FORMAT JSONEachRow` 批量写；优先复用 `bee_search` 的 clickhouse 驱动；`[analytics]` 启用；配额检查仍读 MySQL `erik_usage_daily` |
| 可选：NATS JetStream（v1.1） | 可选事件总线（领域事件扇出、回放、DLQ） | `async-nats` 官方纯 Rust 客户端；`[mq] driver = redis / nats`，默认 Redis Streams；compose profile `mq`；Kafka 仅作文档替代选项 |
| erik_parse_cache 表 | 同组织同内容解析去重 | 按 (org_id, content_md5) 唯一；分块与向量按 KB 独立 |
| 备份与恢复工具 | 数据丢失防护 / PITR | `mysqldump --single-transaction` + `sha2` 生成 `.sha256`；`tar --gzip` 打包上传目录；Webhook 失败告警（出站有意允许回环 / 私网目标，仅拦截链路本地 / 未指定地址，任一解析结果命中即拒绝；连接固定到已校验 IP、禁用重定向与环境变量代理，防 DNS 重绑定）；compose MySQL 开启 ROW binlog（7 天）；备份目录与镜像目录独立卷；全部表统一 `erik_` 前缀并启动自动 RENAME 迁移 |

检索链路：dense + sparse（jieba 中文分词 + xxh3 词哈希 + log TF）→ RRF 融合（`rrf_k` 默认 60，权重来自 `[rag]`）→ 可选 rerank → top-k + 上下文 token 预算裁剪。M2 已实现前两段（检索测试的 dense / sparse 召回 + RRF + 回表）；多 KB 分组、查询改写、rerank 接入问答与问答 / 总结随 M3 剩余里程碑（rerank 网关能力已在 v1.3.0 就绪）。

## 4. AI 与模型网关

| 技术 | 用途 | 说明 |
|---|---|---|
| `ai_llm`（自研 crate） | 模型供应商统一网关 | 已实现 embedding 批量（OpenAI 兼容 / Ollama，单批 32 条）、chat 流式 SSE（OpenAI 兼容 + Anthropic Messages）、rerank、重试退避、并发信号量、Redis RPS 限流与连通性测试 |
| OpenAI 兼容协议 | 主力协议 | 覆盖国内外主流模型与 Ollama 的 `/v1/chat/completions`、`/v1/embeddings` 及常见 rerank 接口 |
| Anthropic | 单独适配 | 消息与流式事件格式单独处理 |
| Ollama | 本地模型接入 | 可通过 OpenAI 兼容接口或原生接口 |
| 查询改写 / 多查询 | 检索增强（请求级开关） | 走 chat 模型 |
| rerank 模型 | 精排（可选开关） | 组织默认 + 请求覆盖 |
| SSE | 流式问答与同步总结 | 事件建议 `{type: delta | citation | done | error}`；nginx 关闭 `proxy_buffering` |
| 纯 Rust 解析器 / 分块 | 文档解析与分块 | PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV（解析依赖见 §2）；结构感知、QA 分块、表格整表 / 按行带表头；PDF 默认上限 2000 页；OCR 放 v2 可选服务 |

模型网关的可靠性设计：超时、重试退避、熔断、按供应商并发信号量 + Redis 令牌桶（跨副本）、取消、用量记账。v1.3.6 起供应商 `base_url` 校验拒绝链路本地 / 云元数据 / 未指定 / 组播目标（回环与私网地址保留用于 Ollama / 自建模型），LLM HTTP 客户端禁用重定向且错误信息不再包含上游响应正文摘要。

## 5. 复用的 erikwang2013 crate（crates.io）

| crate | 在平台里的位置 | 备注 |
|---|---|---|
| `bee_rust`、`bee_router`、`bee_orm`、`bee_config`、`bee_logs`、`bee_cache`、`bee_kv` | 服务端骨架 | 按 crates.io 版本依赖 |
| `snowflake-id-rust` | 新表主键（i64 雪花，代码发号） | 每个副本配置独立的 worker / datacenter 号 |
| `hashids-rust` | 对外短 ID | 复用 `admin/src/hid.rs` 单连接方案（雪花 ID 全局唯一，不按实体拆盐）；只编码不加密，不作 token |
| `aetherupload-rust` | 文档分片上传 | 分片 / 断线续传 / MD5 秒传 / 魔数校验；本地与 S3 驱动；与 admin 头像上传用点对齐同一版本 |
| `poster-rust` | 注册 / 登录图形验证码 | 点击 / 旋转 / 滑块；多实例用 Redis 存储（单机可用内存） |
| `security-rust` | 请求安全扫描 + Throttle 限流 + SessionGuard | 沿用 admin `security_scan.rs` 的「默认报告、高危拦截」策略；多实例用 Redis 共享存储实现 ThrottleStore |
| `jwt-rust` | 用户 JWT | 与 admin 相同的 `token_version` 失效机制 |
| `encryptable-rust` / `encryption-rust` | 敏感列加密（模型 api_key 等） | 接口只回掩码，日志不输出 |
| `apidoc-rust` | 接口文档 | 注解生成 |
| `bee_search`（elasticsearch / opensearch / clickhouse feature） | 可选全文检索与分析后端驱动（v1.1 V11-E-05 / V11-I-04） | `SearchEngine` trait；`SearchQuery` 接受原生 DSL / SQL；按需启用对应 feature，默认不编译 |
| `rust-scout` | 全文本搜索抽象（可选） | 需要统一搜索抽象时再评估采用 |

> 版本对齐提示：bee_router 的 security 特性与 admin 用的 security-rust 为 4.x（crates.io 最新已到 5.x），v1 统一对齐 4.x，升级时连同既有登录、扫描用点一并验证；aetherupload-rust / poster-rust / hashids-rust 在 admin 中已有用点（3.0 / 2.0 / 2.0），平台与 admin 需对齐到同一版本，升级时回归既有功能。

## 6. 客户端与管理后台

| 技术 | 用途 | 说明 |
|---|---|---|
| Flutter 3.x | 最终用户客户端（Android / iOS 为主） | 个人与企业用户、组织管理员；支持运行时配置并持久化 API 接口域名（服务器地址）（Android 发布构建要求 HTTPS，`http://` 会给出明确的仅 HTTPS 提示，仅 debug / profile 清单允许本地 HTTP 明文；iOS 仅通过 ATS `NSAllowsLocalNetworking` 放行本地网络、不开启任意明文；生产部署应使用 HTTPS）；交互式图形验证码（滑块 / 旋转 / 点击，支持键盘与语义无障碍）；文档详情处理中约每 3 秒自动轮询并支持下拉刷新，知识库详情支持加载更多分页；开源主流知识库多为 Web，移动端是差异点 |
| Riverpod · go_router · dio | 状态管理 / 路由 / 网络 | 已采用（`flutter_riverpod`、`go_router`、`dio`） |
| flutter_secure_storage | JWT 存储 | |
| flutter_markdown | 回答渲染 | 做安全渲染（不执行不可信内容）；随 M3 聊天页使用 |
| file_picker · crypto · Dart 分片客户端 | 文件上传 | 按 aetherupload 协议 2.0 实现分片 / 续传 / 秒传；M2 已实现（预检扩展名 / 大小、MD5 计算与分片上传） |
| SSE 客户端 | 流式问答 / 总结 | 解析 `delta / citation / done / error` 事件；随 M3 |
| React 19 + TypeScript + Ant Design 6 + Vite 8 | 管理后台 | 沿用 bee-rust-admin 前端，提供系统管理页面（管理员 / 角色 / 菜单 / 部门 / 日志 / 字典 / 任务 / 公告 / 配置 / 导出 / 通知 / 附件等）、个人中心与模型管理 `/kb/model`；租户 / 平台用户 / 知识库 / 任务 / 用量运营页面随后续里程碑提供；中英双语 |

## 7. 部署与工程

| 技术 | 用途 | 说明 |
|---|---|---|
| Docker 多阶段构建 | 同一镜像产出 server + worker 两个二进制 + admin web 静态资源 | 两个入口使用同一镜像（当前 compose 只启动 server / web）；`Cargo.lock` 与 `app/pubspec.lock` 已提交跟踪，Docker 构建与 CI 使用 `--locked` |
| docker compose（单机） | 一键起 mysql、redis、qdrant、server、web（nginx） | 对象存储默认本地卷；启动自动建表 / 种子 / 超管；`ai_worker` 随镜像交付，当前需手动启动（`docker compose run --rm -e AK_SNOWFLAKE_WORKER=2 --entrypoint /app/ai_worker server`），常驻 worker 服务计划 M4-3 接入 |
| docker compose（分布式） | server / worker 多副本 + LB；MySQL / Redis / Qdrant 外置集群；自研 oss（S3 兼容） | 规划中（M4）；无粘性会话；每副本独立 snowflake worker 号；oss 单桶最小权限 AK |
| nginx | 静态站点、`/api` 反向代理、SSE 优化、TLS | 当前 compose 中由 `web` 容器提供 |
| INI 配置 + 环境变量 | 配置管理 | 新增 `[redis]` `[qdrant]` `[storage]` `[queue]` `[rag]` `[metrics]`；server 读 `BEE_ADMIN_CONF`、worker 读 `AK_CONF`（默认同一份 `conf/app.conf`）；LLM 供应商与模型在数据库里维护；`compose-up.sh` 按数据解析 `.env`、Redis 密码写入只读配置文件、`METRICS_TOKEN` 经环境变量注入，`install.sh` 固定 Docker 安装脚本 SHA-256 且默认克隆 v1.3.6 标签 |
| Apache-2.0 | 开源许可 | 视觉资产（bee-rust-admin 宠物 / 图片）不在开源许可内，沿用需保留声明或移除 |

## 8. M2 已定型的选型（原「实现时再定型」）

- **解析 / 分块 / 分词**：`pdf-extract` / `calamine` / `quick-xml` + `zip` / `scraper` + `html2text` / `csv` / `encoding_rs` / `jieba-rs` / `xxhash-rust`。token 估算口径：CJK 字符按 1 token、其余按 4 字符 ≈ 1 token（`ai_core::chunk::estimate_tokens`）。
- **Qdrant**：collection 名 `emb_{model_id}`，payload 索引 5 个（org_id / kb_id / doc_id / chunk_id / enabled）；稀疏向量 = jieba 分词 + xxh3 低 31 位词哈希，值 `1 + ln(tf)`；RRF 默认 `rrf_k = 60`、`vector_weight = sparse_weight = 1.0`、`top_k = 6`（均在 `[rag]` 可配）。
- **通用依赖**：HTTP `reqwest 0.12`（rustls）、JSON `serde` / `serde_json`、Redis `redis 0.27`（Streams + ConnectionManager）、哈希 `md-5` / `xxhash-rust`、错误 `thiserror 2`。
- **Flutter**：`flutter_riverpod` + `go_router` + `dio` + `flutter_secure_storage` + `file_picker` + `crypto`（M2 已用）；`flutter_markdown` 随 M3 聊天页使用。
- **留给 M3 / M4**：SSE 编码与流式转发细节、随机数 / 时间依赖（已有 `chrono` / `rand_core`）、chat / rerank 协议适配细节与限流参数、React 管理后台页面选型（沿用 bee-rust-admin 既有栈）。

## 9. 明确不选

| 未选 | 原因 |
|---|---|
| Python / FastAPI / LangChain 主链路 | 保持单栈 Rust、单镜像部署；OCR / 版面解析留作 v2 可选外部服务 |
| Elasticsearch / OpenSearch（v1 默认不选） | v1 用 Qdrant sparse + MySQL 关键词即可，部署更轻；v1.1 作为**可选**全文检索后端（`keyword_backend=es`）引入，不默认启用（见开发分支 `dev` 的 `plan/scale-infrastructure.md`） |
| ClickHouse（v1 默认不选） | v1 用量走 MySQL `erik_usage_daily` / `erik_usage_log`；v1.1 作为**可选**分析存储 profile 引入（看板 / 计费 / 成本中心） |
| Kafka / RabbitMQ | 事件总线选 NATS JetStream（纯 Rust 客户端、单二进制轻量）；Kafka 仅作文档替代选项，不自研适配 |
| Milvus / Weaviate | 向量检索继续只用 Qdrant，不做多向量库适配 |
| MongoDB / PostgreSQL | 已有 MySQL（bee_orm）与关系模型；避免多数据库 |
| e-cat 微服务框架 | 未发布到 crates.io，且模块化单体 + worker 足够 |
| 本地模型推理引擎 | v1 只调外部 API（含本地 Ollama） |
